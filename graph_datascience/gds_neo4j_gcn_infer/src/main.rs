use anyhow::{Context, Result};
use gds_neo4j_gcn_infer::{
    compute_metrics, connect_neo4j, load_host_flow_graph, run_trained_gcn_forward,
    write_gcn_predictions_to_neo4j, GcnWeights, Neo4jEnvConfig,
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
    let cfg = Neo4jEnvConfig::from_env();
    let split_filter = arg_value("--split");
    let weights_path = arg_value("--weights").or_else(|| env::var("GCN_WEIGHTS_PATH").ok());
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

    let (weights, source_desc) = if let Some(path) = weights_path {
        (
            GcnWeights::from_json_file(&path)
                .with_context(|| format!("failed to load JSON weights from {path}"))?,
            format!("json:{path}"),
        )
    } else if mlir_path.exists() {
        (
            GcnWeights::from_mlir_file(&mlir_path)
                .with_context(|| format!("failed to parse MLIR model {}", mlir_path.display()))?,
            format!("mlir:{}", mlir_path.display()),
        )
    } else {
        (
            GcnWeights::trained_from_mlir()?,
            "builtin:trained_from_mlir".to_string(),
        )
    };

    let probs = run_trained_gcn_forward(&graph, &weights)?;
    let metrics = compute_metrics(&graph.labels, &probs, cfg.threshold);

    let flagged_count = write_gcn_predictions_to_neo4j(
        &neo,
        &graph.host_names,
        &probs,
        cfg.threshold,
        cfg.batch_size,
    )
    .await?;

    println!(
        "Trained GCN inference ({source_desc}) on db '{}' (hosts={}, edges={}, threshold={:.2}): flagged={}, TP={}, FP={}, FN={}, TN={}, Precision={:.4}, Recall={:.4}, F1={:.4}",
        cfg.database,
        graph.host_names.len(),
        graph.edges.len(),
        cfg.threshold,
        flagged_count,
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