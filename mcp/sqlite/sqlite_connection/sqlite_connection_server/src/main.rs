use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Result;
use sqlite_connection_server::{run_server, SqliteStore};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let default_db = PathBuf::from(r".\source\formula1_worl_championship.sqlite");
    let db_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or(default_db);

    let read_only = std::env::args()
        .nth(2)
        .map(|v| v != "rw")
        .unwrap_or(true);

    let addr: SocketAddr = std::env::args()
        .nth(3)
        .unwrap_or_else(|| "127.0.0.1:3001".to_string())
        .parse()?;

    let store = SqliteStore::new(&db_path, read_only)?;
    run_server(store, addr).await
}