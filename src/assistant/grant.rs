//! Narrow session-bound credential; no Debug, serde or arbitrary URL input.
use serde_json::{Value,json};
pub struct McpGrant{port:u16,token:String}
impl McpGrant{
    pub fn new(port:u16,token:String)->Option<Self>{
        (port!=0&&token.len()==64&&token.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)))
            .then_some(Self{port,token})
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
