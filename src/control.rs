//! Opt-in, authenticated, loopback-only JSON-RPC transport. No app logic lives here.
use forge_cad_remote::commands::Command;
use eframe::egui;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::{Duration, Instant};

const MAX_REQUEST: u64 = 512 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

pub struct Request {
    pub command: Command,
    pub params: Value,
    pub deadline: Instant,
    pub reply: SyncSender<Result<Value, String>>,
}

pub fn start(ctx: egui::Context) -> Result<Option<Receiver<Request>>, String> {
    let token = match std::env::var("FORGE_REMOTE_CONTROL_TOKEN") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => return Ok(None),
        Err(_) => return Err("Invalid control token".into()),
    };
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Control token must contain 64 random hex characters".into());
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    // Only the port is emitted. The launcher supplies and keeps the token.
    println!("FORGE_REMOTE_CONTROL_PORT={port}");
    let (tx, rx) = mpsc::sync_channel(8);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { break };
            if serve(stream, &token, &tx, &ctx).is_err() {
                // Transport failures are not retried and credentials are never logged.
            }
        }
    });
    Ok(Some(rx))
}

fn serve(mut stream: TcpStream, token: &str, tx: &SyncSender<Request>, ctx: &egui::Context) -> Result<(), String> {
    stream.set_read_timeout(Some(TIMEOUT)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(TIMEOUT)).map_err(|e| e.to_string())?;
    let mut line = Vec::new();
    BufReader::new((&stream).take(MAX_REQUEST + 1)).read_until(b'\n', &mut line).map_err(|e| e.to_string())?;
    let response = if line.len() as u64 > MAX_REQUEST || line.last() != Some(&b'\n') {
        error(Value::Null, -32600, "Invalid request size or framing")
    } else {
        match serde_json::from_slice::<Value>(&line) {
            Ok(value) => dispatch(&value, token, tx, ctx),
            Err(_) => error(Value::Null, -32700, "Invalid JSON"),
        }
    };
    writeln!(stream, "{response}").map_err(|e| e.to_string())
}

fn dispatch(value: &Value, token: &str, tx: &SyncSender<Request>, ctx: &egui::Context) -> Value {
    let id = value["id"].clone();
    if value["jsonrpc"] != "2.0" || !(id.is_string() || id.is_number()) {
        return error(Value::Null, -32600, "Invalid request");
    }
    let supplied = value["token"].as_str().unwrap_or("");
    if !token_matches(supplied, token) {
        return error(id, -32001, "Unauthorized");
    }
    let Some(command) = value["method"].as_str().and_then(Command::parse) else {
        return error(id, -32601, "Unknown method");
    };
    if !command.remote() {
        return error(id, -32002, "Command is currently local-only");
    }
    let params = value.get("params").cloned().unwrap_or_else(|| json!({}));
    if let Err(message) = command.validate(&params) {
        return error(id, -32602, &message);
    }
    let (reply, result) = mpsc::sync_channel(1);
    let deadline = Instant::now() + TIMEOUT;
    if tx.try_send(Request { command, params, deadline, reply }).is_err() {
        return error(id, -32003, "Control queue unavailable");
    }
    ctx.request_repaint();
    match result.recv_timeout(TIMEOUT) {
        Ok(Ok(value)) => json!({"jsonrpc":"2.0","id":id,"result":value}),
        Ok(Err(message)) => error(id, -32000, &message),
        Err(_) => error(id, -32004, "No reply; outcome unknown, do not retry automatically"),
    }
}

fn token_matches(a: &str, b: &str) -> bool {
    if a.len() != b.len() { return false; }
    a.bytes().zip(b.bytes()).fold(0u8, |diff, (a,b)| diff | (a ^ b)) == 0
}

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_unauthorized_unknown_and_local_methods_before_queue() {
        let (tx, rx) = mpsc::sync_channel(1);
        let ctx = egui::Context::default();
        for (method, supplied, code) in [("build.start","wrong",-32001),("unknown","secret",-32601),("connection.configure","secret",-32002)] {
            let reply = dispatch(&json!({"jsonrpc":"2.0","id":1,"method":method,"token":supplied}), "secret", &tx, &ctx);
            assert_eq!(reply["error"]["code"], code);
        }
        assert!(rx.try_recv().is_err());
    }
}
