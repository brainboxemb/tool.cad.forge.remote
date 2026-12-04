//! Headless opt-in authenticated loopback JSON-RPC transport. The owner supplies a wake callback.
use crate::commands::Command;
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

pub fn start(wake: impl Fn() + Send + 'static) -> Result<Option<Receiver<Request>>, String> {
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
            if serve(stream, &token, &tx, &wake).is_err() {
                // Transport failures are not retried and credentials are never logged.
            }
        }
    });
    Ok(Some(rx))
}

fn serve(mut stream: TcpStream, token: &str, tx: &SyncSender<Request>, wake: &impl Fn()) -> Result<(), String> {
    stream.set_read_timeout(Some(TIMEOUT)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(TIMEOUT)).map_err(|e| e.to_string())?;
    let mut line = Vec::new();
    BufReader::new((&stream).take(MAX_REQUEST + 1)).read_until(b'\n', &mut line).map_err(|e| e.to_string())?;
    let response = if line.len() as u64 > MAX_REQUEST || line.last() != Some(&b'\n') {
        error(Value::Null, -32600, "Invalid request size or framing")
    } else {
        match serde_json::from_slice::<Value>(&line) {
            Ok(value) => dispatch(&value, token, tx, wake),
            Err(_) => error(Value::Null, -32700, "Invalid JSON"),
        }
    };
    writeln!(stream, "{response}").map_err(|e| e.to_string())
}

fn dispatch(value: &Value, token: &str, tx: &SyncSender<Request>, wake: &impl Fn()) -> Value {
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
    wake();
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
        let wake = || panic!("rejected request must not wake owner");
        for (method, supplied, code) in [("build.start","wrong",-32001),("unknown","secret",-32601),("connection.configure","secret",-32002)] {
            let reply = dispatch(&json!({"jsonrpc":"2.0","id":1,"method":method,"token":supplied}), "secret", &tx, &wake);
            assert_eq!(reply["error"]["code"], code);
        }
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn valid_request_dispatches_to_headless_owner_once() {
        let (tx, rx) = mpsc::sync_channel(1);
        let owner = std::thread::spawn(move || {
            let request: Request = rx.recv_timeout(Duration::from_secs(2)).unwrap();
            assert_eq!(request.command, Command::SetSource);
            assert_eq!(request.params["expected_revision"], 7);
            assert_eq!(request.params["source"], "from forge import Box");
            assert!(request.deadline > Instant::now());
            request.reply.send(Ok(json!({"revision":8}))).unwrap();
        });
        let wakes = std::cell::Cell::new(0);
        let response = dispatch(&json!({"jsonrpc":"2.0","id":"edit-1",
            "method":"editor.set_source","token":"secret",
            "params":{"source":"from forge import Box","expected_revision":7,"replace_dirty":true}}),
            "secret", &tx, &|| wakes.set(wakes.get()+1));
        owner.join().unwrap();
        assert_eq!(wakes.get(), 1);
        assert_eq!(response, json!({"jsonrpc":"2.0","id":"edit-1","result":{"revision":8}}));
    }

    #[test]
    fn schema_failure_and_unavailable_queue_do_not_wake_owner() {
        let (tx, rx) = mpsc::sync_channel(1);
        let wake = || panic!("rejected request must not wake owner");
        let bad = dispatch(&json!({"jsonrpc":"2.0","id":1,"method":"editor.set_source",
            "token":"secret","params":{"source":"x"}}), "secret", &tx, &wake);
        assert_eq!(bad["error"]["code"], -32602);
        assert!(rx.try_recv().is_err());
        let invalid = dispatch(&json!({"jsonrpc":"2.0","method":"editor.source","token":"secret"}),
            "secret",&tx,&wake);
        assert_eq!(invalid["error"]["code"],-32600);
        let (reply,_result) = mpsc::sync_channel(1);
        tx.try_send(Request{command:Command::Source,params:json!({}),
            deadline:Instant::now()+TIMEOUT,reply}).unwrap_or_else(|_|panic!("fill queue"));
        let read = json!({"jsonrpc":"2.0","id":2,"method":Command::Source.id(),"token":"secret"});
        let full = dispatch(&read,"secret",&tx,&wake);
        assert_eq!(full["error"]["code"],-32003);
        assert_eq!(rx.try_recv().unwrap().command,Command::Source);
        drop(rx);
        let disconnected = dispatch(&read,"secret",&tx,&wake);
        assert_eq!(disconnected["error"]["code"],-32003);
    }

    #[test]
    fn owner_error_is_not_a_successful_transport_result() {
        let (tx, rx) = mpsc::sync_channel(1);
        let owner = std::thread::spawn(move || {
            let request:Request=rx.recv_timeout(Duration::from_secs(2)).unwrap();
            request.reply.send(Err("source revision changed".into())).unwrap();
        });
        let response=dispatch(&json!({"jsonrpc":"2.0","id":3,
            "method":Command::Source.id(),"token":"secret"}),"secret",&tx,&||{});
        owner.join().unwrap();
        assert_eq!(response["error"]["code"],-32000);
        assert_eq!(response["error"]["message"],"source revision changed");
        assert!(response.get("result").is_none());
    }
}
