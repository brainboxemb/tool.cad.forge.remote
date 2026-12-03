//! Test-only authenticated SDK probe. No actual application or workspace data.
#[path = "../../../src/mcp_http_policy.rs"]
mod policy;
use axum::{Router, body::{Body, to_bytes}, extract::{ConnectInfo, State, Request},
    http::{StatusCode, header}, middleware::{self, Next}, response::{IntoResponse, Response}};
use rmcp::{ErrorData, ServerHandler, RoleServer,
    model::{CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock,
        ListToolsResult, PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig, Tool},
    service::RequestContext,
    transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService,
        session::local::LocalSessionManager}};
use serde_json::json;
use std::{borrow::Cow, io::{Read, Write}, net::SocketAddr, sync::Arc, time::Duration};
use tokio::sync::Semaphore;

#[derive(Clone, Default)]
struct Probe;

fn tool() -> Tool {
    serde_json::from_value(json!({"name":"probe_info","description":"Synthetic read-only probe",
        "inputSchema":{"type":"object","properties":{},"additionalProperties":false}})).unwrap()
}

impl ServerHandler for Probe {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&[ProtocolVersion::V_2026_07_28, ProtocolVersion::V_2025_11_25])
    }
    fn get_tool(&self, name: &str) -> Option<Tool> {
        (name == "probe_info").then(tool)
    }
    async fn list_tools(&self, _: Option<PaginatedRequestParams>, _: RequestContext<RoleServer>)
        -> Result<ListToolsResult, ErrorData> {
        Ok(serde_json::from_value(json!({"tools":[tool()]})).unwrap())
    }
    async fn call_tool(&self, request: CallToolRequestParams, _: RequestContext<RoleServer>)
        -> Result<CallToolResponse, ErrorData> {
        if request.name != "probe_info" || request.arguments.as_ref().is_some_and(|a| !a.is_empty()) {
            return Err(ErrorData::invalid_params("Unknown tool or invalid arguments", None));
        }
        Ok(CallToolResult::success(vec![ContentBlock::text("fixed-read-only-probe")]).into())
    }
}

#[derive(Clone)]
struct Gate {
    policy: Arc<policy::LocalEndpoint>,
    requests: Arc<Semaphore>,
}

async fn admit(State(gate): State<Gate>, req: Request, next: Next) -> Response {
    let Ok(_permit) = gate.requests.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(ConnectInfo(peer)) = req.extensions().get::<ConnectInfo<SocketAddr>>() else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let headers: Vec<_> = req.headers().iter().map(|(k,v)| (k.as_str(),v.as_bytes())).collect();
    let mut budget = match gate.policy.admit(*peer, req.method().as_str(),
        req.uri().path_and_query().map(|p| p.as_str()).unwrap_or(""), &headers) {
        Ok(budget) => budget,
        Err(policy::Denial::Unauthorized) =>
            return (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE,"Bearer")]).into_response(),
        Err(policy::Denial::Body) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Err(policy::Denial::Peer | policy::Denial::Host | policy::Denial::Origin) =>
            return StatusCode::FORBIDDEN.into_response(),
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let (parts, body) = req.into_parts();
    let bytes = match tokio::time::timeout(Duration::from_secs(3), to_bytes(body, policy::MAX_BODY)).await {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(_)) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Err(_) => return StatusCode::REQUEST_TIMEOUT.into_response(),
    };
    if budget.consume(bytes.len()).is_err() || budget.finish().is_err() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match tokio::time::timeout(Duration::from_secs(5), next.run(Request::from_parts(parts, Body::from(bytes)))).await {
        Ok(response) => response,
        Err(_) => StatusCode::GATEWAY_TIMEOUT.into_response(),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    // The test harness owns OS entropy and conveys exactly 32 random bytes over
    // the private inherited pipe. Never print the credential.
    let mut random = [0; 32];
    std::io::stdin().read_exact(&mut random).expect("private harness seed");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let policy = policy::LocalEndpoint::new(addr, random).unwrap();
    let gate = Gate { policy: Arc::new(policy), requests: Arc::new(Semaphore::new(4)) };
    let service: StreamableHttpService<Probe, LocalSessionManager> =
        StreamableHttpService::new(|| Ok(Probe), Default::default(),
            StreamableHttpServerConfig::default().with_legacy_session_mode(false)
                .with_json_response(true).with_sse_keep_alive(None));
    let router = Router::new().route_service("/mcp", service)
        .layer(middleware::from_fn_with_state(gate, admit));
    println!("port={}", addr.port());
    std::io::stdout().flush().unwrap();
    axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
}
