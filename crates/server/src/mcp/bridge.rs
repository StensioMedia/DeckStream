use rmcp::{
    ErrorData, RoleClient, RoleServer, ServerHandler, ServiceExt,
    model::*,
    service::{Peer, RequestContext},
    transport::{
        StreamableHttpClientTransport, stdio,
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use std::{io, time::Duration};

#[derive(Clone)]
struct Bridge {
    peer: Peer<RoleClient>,
}

pub async fn stdio_bridge(port: u16, token: String) -> io::Result<()> {
    let config =
        StreamableHttpClientTransportConfig::with_uri(format!("http://127.0.0.1:{port}/mcp"))
            .auth_header(token);
    let transport = StreamableHttpClientTransport::from_config(config);
    let client = tokio::time::timeout(Duration::from_secs(10), ().serve(transport))
        .await
        .map_err(|_| io::Error::other("DeckStreams MCP-anslutning fick timeout."))?
        .map_err(|_| {
            io::Error::other(
                "MCP är inte tillgängligt. Starta DeckStream och aktivera MCP i Inställningar.",
            )
        })?;
    let bridge = Bridge {
        peer: client.peer().clone(),
    };
    let server = bridge.serve(stdio()).await.map_err(io::Error::other)?;
    let result = server.waiting().await.map_err(io::Error::other);
    let _ = client.cancel().await;
    result.map(|_| ())
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("DeckStream", env!("CARGO_PKG_VERSION")))
    }
    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        self.peer
            .list_tools(request)
            .await
            .map_err(|_| ErrorData::internal_error("DeckStream disconnected", None))
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        self.peer
            .call_tool(request)
            .await
            .map(Into::into)
            .map_err(|_| ErrorData::internal_error("DeckStream disconnected", None))
    }
}
