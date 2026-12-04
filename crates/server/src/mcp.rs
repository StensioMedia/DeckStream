mod bridge;
mod tools;
use crate::{Backend, Endpoint, HookSource};
use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
pub use bridge::stdio_bridge;
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::*,
    service::RequestContext,
    transport::{
        StreamableHttpService,
        streamable_http_server::{StreamableHttpServerConfig, session::local::LocalSessionManager},
    },
};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Clone)]
struct DeckMcp {
    backend: Arc<dyn Backend>,
    tools: Arc<Vec<Tool>>,
}

#[derive(Clone)]
struct Access {
    backend: Arc<dyn Backend>,
    port: u16,
    token: String,
}

pub fn router(backend: Arc<dyn Backend>, port: u16, token: String) -> Router {
    let tools = Arc::new(tools::definitions());
    let access = Access {
        backend: backend.clone(),
        port,
        token,
    };
    let service = StreamableHttpService::new(
        move || {
            Ok(DeckMcp {
                backend: backend.clone(),
                tools: tools.clone(),
            })
        },
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default()
            .with_json_response(true)
            .with_max_request_body_bytes(2 * 1024 * 1024),
    );
    Router::new()
        .route_service("/mcp", service)
        .route_layer(middleware::from_fn_with_state(access, authorize))
}

async fn authorize(State(access): State<Access>, request: Request, next: Next) -> Response {
    use crate::auth::{local, same, value};
    let headers = request.headers();
    if !local(headers, access.port) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !value(headers, "authorization")
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|v| same(v, &access.token))
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let enabled = access
        .backend
        .call(
            Endpoint::Mcp,
            "_enabled".into(),
            json!({}),
            HookSource::default(),
        )
        .await;
    if enabled != Ok(Value::Bool(true)) {
        return StatusCode::NOT_FOUND.into_response();
    }
    next.run(request).await
}

impl ServerHandler for DeckMcp {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("DeckStream", env!("CARGO_PKG_VERSION")));
        info.instructions = Some("Manage DeckStream's status and layout. Permission decisions and executable configuration are available only in the local editor.".into());
        info
    }
    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.tools.iter().find(|t| t.name == name).cloned()
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.as_ref().clone()))
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if self.get_tool(&request.name).is_none() {
            return Err(ErrorData::invalid_params("Unknown DeckStream tool", None));
        }
        let input = Value::Object(request.arguments.unwrap_or_default());
        let result = self
            .backend
            .call(
                Endpoint::Mcp,
                request.name.into_owned(),
                input,
                HookSource::default(),
            )
            .await;
        Ok(match result {
            Ok(value) => CallToolResult::success(vec![ContentBlock::text(value.to_string())]),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(error)]),
        }
        .into())
    }
}
