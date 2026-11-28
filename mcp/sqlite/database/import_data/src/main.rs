use std::path::PathBuf;

use anyhow::Result;
use import_data::run_import;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let csv_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../data"));
    let db_path = std::env::args()
        .nth(2)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../data/formula1_worl_ championship.sqlite"));

    let summary = run_import(&csv_dir, &db_path)?;
    println!("Imported F1 CSVs into {}", db_path.display());
    for (table, count) in &summary.table_counts {
        println!("  {table:24} {count}");
    }

    Ok(())
}