use anyhow::{Context, Result};
use gds_gnn_gat::{
    GatTrainConfig, build_traffic_graph, evaluate_on_test_data, load_traffic_rows,
    prepare_dataset, render_gat_report, render_test_eval_report, train_gat_model,
};

fn main() -> Result<()> {
    let train_csv = "./data/enterprise_network_traffic_train.csv";
    let train_rows = load_traffic_rows(train_csv)
        .with_context(|| format!("failed to load '{train_csv}'"))?;
    let train_graph = build_traffic_graph(&train_rows);
    let (train_x, train_y) = prepare_dataset(&train_graph, &train_rows);

    let cfg = GatTrainConfig {
        hidden_dim: 10,
        negative_slope: 0.2,
        epochs: 180,
        lr: 0.05,
        val_ratio: 0.30,
        pos_weight: None,
        seed: 42,
    };

    let report = train_gat_model(&train_graph, &train_x, &train_y, &cfg)?;
    println!("{}", render_gat_report(&report));

    let mlir_path = "trained_gat_model.mlir";
    report
        .model
        .save_mlir(mlir_path)
        .with_context(|| format!("failed to save MLIR model to '{mlir_path}'"))?;
    println!("Saved MLIR model to '{mlir_path}'.");

    let test_csv = "./data/enterprise_network_traffic_test.csv";
    let test_rows = load_traffic_rows(test_csv)
        .with_context(|| format!("failed to load '{test_csv}'"))?;
    let test_graph = build_traffic_graph(&test_rows);
    let (test_x, test_y) = prepare_dataset(&test_graph, &test_rows);

    let test_eval = evaluate_on_test_data(&report.model, &test_graph, &test_x, &test_y)?;
    println!("{}", render_test_eval_report(&test_eval));

    Ok(())
}