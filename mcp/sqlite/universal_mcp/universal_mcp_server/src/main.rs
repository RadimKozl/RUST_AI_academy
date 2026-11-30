use std::path::PathBuf;

use anyhow::Result;
use universal_mcp_server::{run_server, ServerConfig, UniversalSqliteMcpStore};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("config.json"));

    let mut config = ServerConfig::load_or_default(&config_path)?;

    if std::env::args().any(|a| a == "--allow-write") {
        config.allow_write = true;
    }

    let store = UniversalSqliteMcpStore::from_config(config)?;
    run_server(store).await
}