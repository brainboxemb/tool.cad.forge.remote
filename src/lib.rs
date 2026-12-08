//! Shared application core; no GUI or embedded interpreter is needed for core tests.
pub mod assistant;
pub mod commands;
pub mod communication;
pub mod control_transport;
pub mod document;
pub mod diagnostic_navigation;
pub mod document_commands;
pub mod editor_comments;
pub mod editor_regions;
pub mod document_io;
pub mod execution;
pub mod execution_job;
pub mod explorer;
pub mod project;
// The current native route owns publication; compile and test the common seam
// independently of the interpreter. Future WASM authorization is separate.
#[cfg(any(test,feature="native-runtime",all(any(target_os="linux",windows),feature="wasm-staging")))]
mod cad_publication;
pub mod file_worker;
pub mod forge_model;
pub mod forge_run;
pub mod run_history;
pub mod mcp;
pub mod mcp_server;
pub mod mcp_bridge;
mod model_access;
mod forge_reference;
pub mod reference_catalog;
pub mod mcp_proposal;
pub mod mcp_http_policy;
pub mod parameters;
pub mod parameter_state;
pub mod process;
#[cfg(any(test,all(any(target_os="linux",windows),feature="wasm-staging"),all(any(target_os="linux",windows),feature="incoming-mcp")))]
mod process_transport;
#[cfg(all(any(target_os="linux",windows),feature="wasm-staging"))]
pub mod wasm_stage {
    //! Narrow experimental adapter for the shared Wasmtime host.
    pub use crate::process_transport::solidcraft_stage::{BoxInput,BoxStage,NamedStage,VerifiedNamedStage,StageFailure};
}

#[cfg(all(any(target_os="linux",windows),feature="wasm-staging"))]
pub mod wasm_contract;
#[cfg(all(any(target_os="linux",windows),feature="wasm-execution"))]
pub mod wasm_execution;
#[cfg(all(any(target_os="linux",windows),feature="wasm-run-preview"))]
pub mod wasm_preview;
#[cfg(all(not(any(target_os="linux",windows)),feature="wasm-run-preview"))]
compile_error!("The experimental WASM Run preview requires Linux or Windows");

#[cfg(feature = "native-runtime")]
mod cad_parameter_edit;
#[cfg(feature = "native-runtime")]
pub mod native;

#[cfg(not(feature = "native-runtime"))]
pub mod native {
    //! A development build without the runtime never pretends to execute models.
    use crate::mcp::Token;
    use crate::execution::BuildOutput;
    use crate::parameters::Draft;

    pub fn connect(_: &str, _: u16) -> Result<Token, String> {
        Err("Native runtime is not included in this development build".into())
    }
    pub fn build(_: &str, _: u16, _: &str, _: &Token) -> Result<BuildOutput, String> {
        Err("Native runtime is not included in this development build".into())
    }
    pub fn refresh_parameters(_: &str,_:u16,_:&Token)->Result<crate::execution::ParameterRefresh,String>{
        Err("Native runtime is not included in this development build".into())
    }
    pub fn edit_parameters(_: &str, _: u16, _: &Token, _: &[u8], _: &Draft) -> Result<BuildOutput, String> {
        Err("Native runtime is not included in this development build".into())
    }
    pub fn worker_main() {
        println!("{{\"ok\":false,\"error\":\"Native runtime is not included\"}}");
    }
}

pub mod validation;
#[cfg(all(any(target_os="linux",windows),feature="incoming-mcp"))]
pub mod validation_worker;
pub mod workspace;
