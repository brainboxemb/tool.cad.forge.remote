//! Narrow session-bound credential; no Debug, serde or arbitrary URL input.
use serde_json::{Value,json};
pub struct McpGrant{port:u16,token:String,models:bool}
impl McpGrant{
    pub fn new(port:u16,token:String)->Option<Self>{
        (port!=0&&token.len()==64&&token.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)))
            .then_some(Self{port,token,models:false})
    }
    pub fn with_model_authoring(mut self)->Self{self.models=true;self}
    pub(super) fn system_note(&self)->&'static str{
        if self.models{
            "You are the integrated Forge CAD Remote Assistant. Design models using ForgeScript (Python with the CBPF modeling API, using imports such as from cbpf import Box). The forge_remote MCP server is your modeling workspace. Before authoring or changing source, call api_index with category=index, then api_lookup for the exact operations you need. Use the documented signatures and examples, including operators and model-root conventions. Never invent CAD names from other libraries. If the reference is unavailable or ambiguous, report that or consult exact operation IDs before creating source. The upstream modeling reference does not establish this application's execution support. Use model_list to discover accessible models, model_read to read their source and revision, model_create to create a new unsaved in-memory model (supply a unique request_id), and model_update to replace source at its expected revision. After creating or updating source, call model_validate with that model_id and returned revision. Poll the same revision while pending or checking. Fix invalid diagnostics using the documented API, update at the latest revision, and validate again. A valid syntax result is not a valid model result. If validation is unavailable, state that explicitly; do not claim validation succeeded. Validation does not execute CAD. Use run_list, run_read, run_parameters and run_measure for retained previous runs. You have no model execution tool. If the installed integrated preview offers local isolated WASM Run for the reviewed single-source model, explain that the user can select WASM, connect and click Run themselves. Never ask them to remove provenance or use trusted Native execution for Assistant-authored code. Do not use shell commands, scan directories or write files to create or change models. No filesystem project is needed. If the MCP tools are missing, report that connection problem instead of guessing or using the filesystem. Use the actual tool results; never claim an unperformed model change. Keep answers concise."
        }else{
            "You are the integrated Forge CAD Remote Assistant in a read-only session. Use forge_remote MCP tools editor_tabs and editor_read for the explicitly shared source revision. Do not edit or execute models or search the filesystem as a fallback. Report missing tools."
        }
    }
    pub(super) fn server(&self)->Value{
        json!({"type":"http","name":"forge_remote","url":format!("http://127.0.0.1:{}/mcp",self.port),
            "headers":[{"name":"Authorization","value":format!("Bearer {}",self.token)}]})
    }
    pub(super) fn echoed(&self,message:&Value)->bool{
        // Decoded JSON catches escaped hex characters too. Do not retain the frame.
        self.echoed_text(&message.to_string())
    }
    pub(super) fn echoed_text(&self,text:&str)->bool{text.contains(&self.token)}
}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::assistant::{Session,Error};
    #[test]
    fn exact_http_grant_requires_agent_capability(){
        let token="ab".repeat(32);
        let grant=McpGrant::new(12345,token.clone()).unwrap();
        assert!(McpGrant::new(0,token.clone()).is_none());
        assert!(McpGrant::new(1,"secret".into()).is_none());
        for supported in [false,true]{
            let mut s=Session::default();let init=s.initialize("test").unwrap();
            s.receive(&json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1,
                "agentCapabilities":{"mcpCapabilities":{"http":supported}}}})).unwrap();
            let request=s.new_session_with_mcp("/workspace",Some(&grant));
            if supported{
                assert_eq!(request.unwrap()["params"]["mcpServers"],json!([{"type":"http","name":"forge_remote",
                    "url":"http://127.0.0.1:12345/mcp","headers":[{"name":"Authorization","value":format!("Bearer {token}")}]}]));
            }else{
                assert_eq!(request,Err(Error::Unsupported));
                assert_eq!(s.new_session("/workspace").unwrap()["params"]["mcpServers"],json!([]));
            }
        }
        assert!(grant.echoed(&json!({"nested":{"text":token}})));
        assert!(!grant.echoed(&json!({"text":"ordinary"})));
    }
}
