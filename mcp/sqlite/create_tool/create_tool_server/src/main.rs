use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Result;
use create_tool_server::{run_server, SqliteToolStore};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let default_db = PathBuf::from(r".\source\formula1_worl_championship.sqlite");
    let mut db_path = default_db;
    let mut addr: SocketAddr = "127.0.0.1:3004".parse()?;
    let mut allow_write = std::env::var("ALLOW_WRITE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let mut positional = Vec::new();
    for arg in std::env::args().skip(1) {
        if arg == "--allow-write" {
            allow_write = true;
        } else {
            positional.push(arg);
        }
    }

    if let Some(p) = positional.first() {
        db_path = PathBuf::from(p);
    }
    if let Some(a) = positional.get(1) {
        addr = a.parse()?;
    }

    let store = SqliteToolStore::new(&db_path, allow_write)?;
    run_server(store, addr).await
}