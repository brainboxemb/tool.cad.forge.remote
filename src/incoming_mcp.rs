//! Opt-in local read-only MCP. The network thread has no workspace or CAD access.
use axum::{Router, body::{Body,to_bytes}, extract::{ConnectInfo,State,Request},
    http::{StatusCode,header}, middleware::{self,Next}, response::{IntoResponse,Response}};
use eframe::egui;
use forge_cad_remote::{mcp_bridge::{ReadClient,PendingRead},mcp_http_policy as policy};
use hyper::{server::conn::http1,service::service_fn};
use hyper_util::rt::{TokioIo,TokioTimer};
use rmcp::{ErrorData,ServerHandler,RoleServer,
    model::{CallToolRequestParams,CallToolResponse,CallToolResult,ContentBlock,
        ListToolsResult,PaginatedRequestParams,ProtocolVersion,ServerCapabilities,ServerConfig,Tool},
    service::RequestContext,
    transport::streamable_http_server::{StreamableHttpServerConfig,StreamableHttpService,
        session::local::LocalSessionManager}};
use serde_json::{Value,json};
use std::{borrow::Cow,net::{Ipv4Addr,SocketAddr,TcpListener},sync::{Arc,mpsc},thread,time::Duration};
use tokio::{sync::{oneshot,Semaphore},task::JoinSet};
use tower::ServiceExt;

const WAIT:Duration=Duration::from_secs(4);
const CONNECTION_LIMIT:usize=4;
const CONNECTION_TIMEOUT:Duration=Duration::from_secs(10);

/// UI handle: startup and teardown are worker-owned. Dropping signals stop only.
pub struct Server {
    ready:Option<mpsc::Receiver<Result<Arc<policy::LocalEndpoint>,String>>>,
    endpoint:Option<Arc<policy::LocalEndpoint>>,
    stop:Option<oneshot::Sender<()>>,
    worker:thread::JoinHandle<()>,
}

impl Server {
    pub fn start(client:ReadClient,catalogue:Value,ctx:egui::Context)->Result<Self,String>{
        let wake=ctx.clone();
        Self::spawn(move|ready,shutdown|{
            let startup=(||{
                let tools:ListToolsResult=serde_json::from_value(catalogue).map_err(|_|"Invalid tool catalogue")?;
                let listener=TcpListener::bind((Ipv4Addr::LOCALHOST,0)).map_err(|_|"Could not bind local MCP")?;
                listener.set_nonblocking(true).map_err(|_|"Could not configure local MCP")?;
                let address=listener.local_addr().map_err(|_|"Could not resolve MCP address")?;
                let mut random=[0;32];
                getrandom::fill(&mut random).map_err(|_|"Could not generate MCP credential")?;
                let endpoint=Arc::new(policy::LocalEndpoint::new(address,random).map_err(|_|"Invalid local endpoint")?);
                let runtime=tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_|"Could not start MCP runtime")?;
                Ok::<_,&str>((runtime,listener,endpoint,tools))
            })();
            let (runtime,listener,endpoint,tools)=match startup{
                Ok(value)=>value,
                Err(error)=>{let _=ready.send(Err(error.into()));wake.request_repaint();return;}
            };
            let handler=Handler{client,tools:tools.tools.into(),ctx};
            runtime.block_on(async move{
                let Ok(listener)=tokio::net::TcpListener::from_std(listener) else{
                    let _=ready.send(Err("Could not register MCP listener".into()));wake.request_repaint();return;
                };
                let router=router(handler,endpoint.clone());
                if ready.send(Ok(endpoint)).is_err(){return;}
                wake.request_repaint();
                serve(listener,router,shutdown).await;
            });
        })
    }

    fn spawn(run:impl FnOnce(mpsc::SyncSender<Result<Arc<policy::LocalEndpoint>,String>>,oneshot::Receiver<()>)+Send+'static)->Result<Self,String>{
        let (stop,shutdown)=oneshot::channel();
        let (ready,started)=mpsc::sync_channel(1);
        let worker=thread::Builder::new().name("incoming-mcp".into())
            .spawn(move||run(ready,shutdown)).map_err(|_|"Could not start MCP worker")?;
        Ok(Self{ready:Some(started),endpoint:None,stop:Some(stop),worker})
    }

    /// Consume a startup result without waiting. A stopped handle cannot become ready.
    pub fn poll(&mut self)->Result<(),String>{
        if self.stopping(){return Ok(());}
        if let Some(rx)=&self.ready{
            match rx.try_recv(){
                Ok(result)=>{self.ready=None;self.endpoint=Some(result?);}
                Err(mpsc::TryRecvError::Empty)=>{}
                Err(mpsc::TryRecvError::Disconnected)=>return Err("MCP listener failed to start".into()),
            }
        }
        Ok(())
    }
    pub fn ready(&self)->bool{self.endpoint.is_some()&&!self.stopping()&&!self.finished()}
    pub fn stopping(&self)->bool{self.stop.is_none()}
    pub fn finished(&self)->bool{self.worker.is_finished()}
    pub fn running(&self)->bool{!self.finished()}
    fn endpoint(&self)->&policy::LocalEndpoint{self.endpoint.as_deref().expect("ready endpoint")}
    pub fn url(&self)->String{format!("http://{}/mcp",self.endpoint().address())}

    #[cfg(any(target_os="linux",windows))]
    pub fn assistant_grant(&self,models:bool)->Option<forge_cad_remote::assistant::grant::McpGrant>{
        forge_cad_remote::assistant::grant::McpGrant::new(self.endpoint().address().port(),self.endpoint().bearer_token().to_string())
            .map(|grant|if models{grant.with_model_authoring()}else{grant})
    }

    /// Deliberate UI clipboard action only. Never include in logs or control state.
    pub fn connection_details(&self)->String{
        json!({"url":self.url(),"headers":{"Authorization":format!("Bearer {}",self.endpoint().bearer_token())}}).to_string()
    }

    /// Configuration templates never contain the credential itself.
    pub fn codex_config(&self)->String{
        format!("[mcp_servers.forge_remote]\nurl = \"{}\"\nbearer_token_env_var = \"FORGE_REMOTE_MCP_TOKEN\"\n",self.url())
    }

    pub fn claude_config(&self)->String{
        json!({"mcpServers":{"forge_remote":{"type":"http","url":self.url(),
            "headers":{"Authorization":"Bearer ${FORGE_REMOTE_MCP_TOKEN}"}}}}).to_string()
    }

    /// Explicit local clipboard action only, never persisted or logged.
    pub fn copy_token(&self)->String{self.endpoint().bearer_token().to_string()}

    pub fn shutdown(&mut self){
        if let Some(stop)=self.stop.take(){let _=stop.send(());}
        self.ready=None;
        self.endpoint=None;
    }
}
impl Drop for Server{fn drop(&mut self){self.shutdown();}}

#[derive(Clone)]
struct Handler{
    client:ReadClient,
    tools:Arc<[Tool]>,
    ctx:egui::Context,
}

impl ServerHandler for Handler{
    fn get_info(&self)->ServerConfig{
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
    fn supported_protocol_versions(&self)->Cow<'static,[ProtocolVersion]>{
        Cow::Borrowed(&[ProtocolVersion::V_2026_07_28,ProtocolVersion::V_2025_11_25])
    }
    fn get_tool(&self,name:&str)->Option<Tool>{
        self.tools.iter().find(|t|t.name==name).cloned()
    }
    async fn list_tools(&self,_:Option<PaginatedRequestParams>,_:RequestContext<RoleServer>)->Result<ListToolsResult,ErrorData>{
        let pending=self.client.catalogue(WAIT).map_err(|_|unavailable())?;
        let value=self.receive(pending).await?;
        serde_json::from_value(value).map_err(|_|unavailable())
    }
    async fn call_tool(&self,request:CallToolRequestParams,_:RequestContext<RoleServer>)->Result<CallToolResponse,ErrorData>{
        let arguments=Value::Object(request.arguments.unwrap_or_default());
        let pending=self.client.call(&request.name,arguments,WAIT).map_err(|_|unavailable())?;
        let value=self.receive(pending).await?;
        Ok(CallToolResult::success(vec![ContentBlock::text(value.to_string())]).into())
    }
}
impl Handler{
    async fn receive(&self,pending:PendingRead)->Result<Value,ErrorData>{
        self.ctx.request_repaint();
        loop{
            if let Some(result)=pending.try_wait(){return result.map_err(|_|unavailable());}
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}
fn unavailable()->ErrorData{ErrorData::invalid_params("Read unavailable or not granted",None)}

fn router(handler:Handler,endpoint:Arc<policy::LocalEndpoint>)->Router{
    let service:StreamableHttpService<Handler,LocalSessionManager>=StreamableHttpService::new(
        move||Ok(handler.clone()),Default::default(),StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false).with_json_response(true).with_sse_keep_alive(None));
    Router::new().route_service("/mcp",service).layer(middleware::from_fn_with_state(endpoint,admit))
}

async fn serve(listener:tokio::net::TcpListener,router:Router,mut shutdown:oneshot::Receiver<()>){
    let capacity=Arc::new(Semaphore::new(CONNECTION_LIMIT));
    let mut connections=JoinSet::new();
    loop{
        tokio::select!{
            biased;
            _=&mut shutdown=>break,
            _=connections.join_next(),if !connections.is_empty()=>{},
            accepted=listener.accept()=>{
                let Ok((stream,peer))=accepted else{break};
                let Ok(permit)=capacity.clone().try_acquire_owned() else{continue};
                let router=router.clone();
                connections.spawn(async move{
                    let _permit=permit;
                    let service=service_fn(move|request:hyper::Request<hyper::body::Incoming>|{
                        let mut request=request.map(Body::new);
                        request.extensions_mut().insert(ConnectInfo(peer));
                        router.clone().oneshot(request)
                    });
                    let mut builder=http1::Builder::new();
                    builder.keep_alive(false).max_headers(policy::MAX_HEADERS)
                        .max_buf_size(8192).timer(TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(3));
                    let _=tokio::time::timeout(CONNECTION_TIMEOUT,
                        builder.serve_connection(TokioIo::new(stream),service)).await;
                });
            }
        }
    }
    connections.abort_all();
    while connections.join_next().await.is_some(){}
}

async fn admit(State(endpoint):State<Arc<policy::LocalEndpoint>>,req:Request,next:Next)->Response{
    let Some(ConnectInfo(peer))=req.extensions().get::<ConnectInfo<SocketAddr>>() else{
        return StatusCode::FORBIDDEN.into_response();
    };
    let headers:Vec<_>=req.headers().iter().map(|(k,v)|(k.as_str(),v.as_bytes())).collect();
    let mut budget=match endpoint.admit(*peer,req.method().as_str(),
        req.uri().path_and_query().map(|p|p.as_str()).unwrap_or(""),&headers){
        Ok(budget)=>budget,
        Err(policy::Denial::Unauthorized)=>return (StatusCode::UNAUTHORIZED,[(header::WWW_AUTHENTICATE,"Bearer")]).into_response(),
        Err(policy::Denial::Body)=>return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Err(policy::Denial::Peer|policy::Denial::Host|policy::Denial::Origin)=>return StatusCode::FORBIDDEN.into_response(),
        Err(_)=>return StatusCode::BAD_REQUEST.into_response(),
    };
    let (parts,body)=req.into_parts();
    let bytes=match tokio::time::timeout(Duration::from_secs(3),to_bytes(body,policy::MAX_BODY)).await{
        Ok(Ok(bytes))=>bytes,
        Ok(Err(_))=>return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Err(_)=>return StatusCode::REQUEST_TIMEOUT.into_response(),
    };
    if budget.consume(bytes.len()).is_err()||budget.finish().is_err(){return StatusCode::BAD_REQUEST.into_response();}
    match tokio::time::timeout(Duration::from_secs(5),next.run(Request::from_parts(parts,Body::from(bytes)))).await{
        Ok(response)=>response,
        Err(_)=>StatusCode::GATEWAY_TIMEOUT.into_response(),
    }
}

#[cfg(test)]
mod lifecycle_tests{
    use super::*;
    #[test]
    fn delayed_start_and_stop_do_not_wait_or_accept_late_ready(){
        let (release_start,wait_start)=mpsc::channel();
        let (release_exit,wait_exit)=mpsc::channel();
        let (entered,wait_entered)=mpsc::channel();
        let mut server=Server::spawn(move|ready,mut shutdown|{
            wait_start.recv_timeout(Duration::from_secs(5)).unwrap();
            let endpoint=Arc::new(policy::LocalEndpoint::new("127.0.0.1:12345".parse().unwrap(),[1;32]).unwrap());
            let _=ready.send(Ok(endpoint));
            entered.send(shutdown.try_recv().is_ok()).unwrap();
            wait_exit.recv_timeout(Duration::from_secs(5)).unwrap();
        }).unwrap();
        server.poll().unwrap();
        assert!(!server.ready()&&!server.finished());
        // The worker is deliberately blocked, so shutdown must return without join.
        server.shutdown();
        assert!(server.stopping()&&!server.finished());
        release_start.send(()).unwrap();
        assert!(wait_entered.recv_timeout(Duration::from_secs(2)).unwrap());
        server.poll().unwrap();
        assert!(!server.ready()&&!server.finished());
        release_exit.send(()).unwrap();
        let deadline=std::time::Instant::now()+Duration::from_secs(2);
        while !server.finished(){
            assert!(std::time::Instant::now()<deadline);
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn ready_is_published_only_after_worker_startup_result(){
        let (release,wait)=mpsc::channel();
        let mut server=Server::spawn(move|ready,shutdown|{
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            let endpoint=Arc::new(policy::LocalEndpoint::new("127.0.0.1:12345".parse().unwrap(),[1;32]).unwrap());
            ready.send(Ok(endpoint)).unwrap();
            let _=shutdown.blocking_recv();
        }).unwrap();
        server.poll().unwrap();
        assert!(!server.ready());
        release.send(()).unwrap();
        let deadline=std::time::Instant::now()+Duration::from_secs(2);
        while !server.ready(){
            server.poll().unwrap();
            assert!(std::time::Instant::now()<deadline);
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(server.url(),"http://127.0.0.1:12345/mcp");
        server.shutdown();
        assert!(!server.ready());
    }
}
