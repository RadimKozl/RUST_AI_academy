use anyhow::{Context, Result};
use gds_gnn_sage::{
    SageTrainConfig, build_traffic_graph, evaluate_on_test_data, load_traffic_rows,
    prepare_dataset, render_sage_report, render_test_eval_report, train_sage_model,
};
use std::path::Path;

fn resolve_test_csv() -> &'static str {
    let candidates = [
        "enterprise_network_traffic_test.csv",
        "./data/enterprise_network_traffic_test.csv",
        "../data/enterprise_network_traffic_test.csv",
        "../gds_gnn_gat/enterprise_network_traffic_test.csv",
        "../gds_gnn_gcn/enterprise_network_traffic_test.csv",
        "../gds_community_detection/data/enterprise_network_traffic_test.csv",
    ];
    candidates
        .iter()
        .copied()
        .find(|p| Path::new(p).exists())
        .unwrap_or("enterprise_network_traffic_test.csv")
}

fn main() -> Result<()> {
    let train_csv = "./data/enterprise_network_traffic_train.csv";
    let train_rows = load_traffic_rows(train_csv)
        .with_context(|| format!("failed to load '{train_csv}'"))?;
    let train_graph = build_traffic_graph(&train_rows);
    let (train_x, train_y) = prepare_dataset(&train_graph, &train_rows);

    let cfg = SageTrainConfig {
        hidden_dim: 10,
        normalize_l2: true,
        epochs: 180,
        lr: 0.05,
        val_ratio: 0.30,
        pos_weight: None,
        seed: 42,
    };

    let report = train_sage_model(&train_graph, &train_x, &train_y, &cfg)?;
    println!("{}", render_sage_report(&report));

    let mlir_path = "trained_sage_model.mlir";
    report
        .model
        .save_mlir(mlir_path)
        .with_context(|| format!("failed to save MLIR model to '{mlir_path}'"))?;
    println!("Saved MLIR model to '{mlir_path}'.");

    let test_csv = resolve_test_csv();
    let test_rows = load_traffic_rows(test_csv)
        .with_context(|| format!("failed to load '{test_csv}'"))?;
    let test_graph = build_traffic_graph(&test_rows);
    let (test_x, test_y) = prepare_dataset(&test_graph, &test_rows);

    let test_eval = evaluate_on_test_data(&report.model, &test_graph, &test_x, &test_y)?;
    println!("{}", render_test_eval_report(&test_eval));

    Ok(())
}