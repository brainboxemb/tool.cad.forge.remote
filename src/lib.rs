//! Shared application core; no GUI or embedded interpreter is needed for core tests.
pub mod commands;
pub mod communication;
pub mod document;
pub mod document_io;
pub mod execution;
pub mod mcp;
pub mod parameters;
pub mod process;

#[cfg(feature = "native-runtime")]
pub mod native;

#[cfg(not(feature = "native-runtime"))]
pub mod native {
    //! A development build without the runtime never pretends to execute models.
    use crate::mcp::Token;
    use serde_json::Value;

    pub fn connect(_: &str, _: u16) -> Result<Token, String> {
        Err("Native runtime is not included in this development build".into())
    }
    pub fn build(_: &str, _: u16, _: &str, _: &Token) -> Result<Value, String> {
        Err("Native runtime is not included in this development build".into())
    }
    pub fn worker_main() {
        println!("{{\"ok\":false,\"error\":\"Native runtime is not included\"}}");
    }
}

pub mod workspace;
