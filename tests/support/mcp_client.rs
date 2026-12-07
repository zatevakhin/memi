#![allow(dead_code)] // Integration test crates use different parts of the harness.

//! A minimal MCP client over the test server's Unix socket.

use std::time::Duration;

use rmcp::{
    RoleClient, ServiceExt, model::*, service::RunningService,
    transport::StreamableHttpClientTransport,
};
use serde_json::Value;
use tokio::time::timeout;

use crate::support::server::TestHome;

const BOUND: Duration = Duration::from_secs(8);
pub type Client = RunningService<RoleClient, ()>;

/// Connects to `path` (`/mcp`, `/mcp/admin`, ...) of the server in `home`, started with `--mcp`.
pub async fn connect(home: &TestHome, path: &str) -> Client {
    let transport = StreamableHttpClientTransport::from_unix_socket(
        home.socket().with_file_name("mcp.sock").to_str().unwrap(),
        format!("http://localhost{path}"),
    );
    timeout(BOUND, ().serve(transport)).await.unwrap().unwrap()
}

pub async fn tools(client: &Client) -> Vec<Tool> {
    timeout(BOUND, client.list_all_tools())
        .await
        .unwrap()
        .unwrap()
}

pub async fn call(client: &Client, name: &str, args: Value) -> CallToolResult {
    let params = CallToolRequestParams::new(name.to_owned())
        .with_arguments(args.as_object().unwrap().clone());
    timeout(BOUND, client.call_tool(params))
        .await
        .unwrap()
        .unwrap()
}

pub async fn cancel(client: Client) {
    timeout(BOUND, client.cancel()).await.unwrap().unwrap();
}
