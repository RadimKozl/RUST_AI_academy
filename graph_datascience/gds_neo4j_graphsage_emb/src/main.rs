use anyhow::{Context, Result};
use gds_neo4j_graphsage_emb::{
    compute_metrics, connect_neo4j, load_host_flow_graph, run_trained_sage,
    write_sage_embeddings_to_neo4j, SageEnvConfig, SageWeights,
};
use neo4rs::query;
use std::env;
use std::path::PathBuf;

fn arg_value(flag: &str) -> Option<String> {
    let args: Vec<String> = env::args().collect();
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cfg = SageEnvConfig::from_env();
    let split_filter = arg_value("--split");
    let mlir_path = arg_value("--mlir")
        .map(PathBuf::from)
        .unwrap_or_else(|| cfg.mlir_path.clone());

    let neo = connect_neo4j(&cfg)
        .await
        .with_context(|| format!("failed to connect to Neo4j at {}", cfg.uri))?;

    neo.run(query("RETURN 1"))
        .await
        .context("Neo4j connectivity check failed")?;

    let graph = load_host_flow_graph(&neo, split_filter.as_deref()).await?;
    let (weights, src) = if mlir_path.exists() {
        (
            SageWeights::from_mlir_file(&mlir_path)
                .with_context(|| format!("failed to parse {}", mlir_path.display()))?,
            format!("mlir:{}", mlir_path.display()),
        )
    } else {
        (
            SageWeights::trained_from_mlir_fallback()?,
            "builtin:trained_sage".to_string(),
        )
    };

    let output = run_trained_sage(&graph, &weights)?;
    let metrics = compute_metrics(&graph.labels, &output.probs, cfg.threshold);
    let written = write_sage_embeddings_to_neo4j(
        &neo,
        &graph.host_names,
        &output,
        cfg.threshold,
        cfg.batch_size,
    )
    .await?;

    println!(
        "GraphSAGE ({src}) on db '{}' (hosts={}, edges={}, emb_dim=10, written={}, threshold={:.2}): TP={}, FP={}, FN={}, TN={}, Precision={:.4}, Recall={:.4}, F1={:.4}",
        cfg.database,
        graph.host_names.len(),
        graph.edges.len(),
        written,
        cfg.threshold,
        metrics.tp,
        metrics.fp,
        metrics.fn_count,
        metrics.tn,
        metrics.precision,
        metrics.recall,
        metrics.f1
    );

    Ok(())
}