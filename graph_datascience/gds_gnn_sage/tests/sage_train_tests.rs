use gds_gnn_sage::{
    SageTrainConfig, TrafficRow, build_traffic_graph, evaluate_on_test_data, prepare_dataset,
    train_sage_model,
};

fn sample_rows() -> Vec<TrafficRow> {
    vec![
        TrafficRow {
            src_node: "Attacker".into(),
            dst_node: "Web".into(),
            fwd_bytes: Some(900.0),
            bwd_bytes: Some(100.0),
            fwd_packets: Some(20.0),
            bwd_packets: Some(2.0),
            flag_syn_count: Some(18.0),
            label: "Attack".into(),
        },
        TrafficRow {
            src_node: "Web".into(),
            dst_node: "DB".into(),
            fwd_bytes: Some(2000.0),
            bwd_bytes: Some(1500.0),
            fwd_packets: Some(40.0),
            bwd_packets: Some(35.0),
            flag_syn_count: Some(2.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "Staff1".into(),
            dst_node: "DB".into(),
            fwd_bytes: Some(400.0),
            bwd_bytes: Some(400.0),
            fwd_packets: Some(8.0),
            bwd_packets: Some(8.0),
            flag_syn_count: Some(1.0),
            label: "Normal".into(),
        },
    ]
}

#[test]
fn sage_weighted_training_exports_mlir_and_evaluates_test_set() {
    let rows = sample_rows();
    let g = build_traffic_graph(&rows);
    let (x, y) = prepare_dataset(&g, &rows);
    let cfg = SageTrainConfig {
        hidden_dim: 4,
        normalize_l2: true,
        epochs: 12,
        lr: 0.05,
        val_ratio: 0.25,
        pos_weight: Some(4.0),
        seed: 7,
    };

    let rep = train_sage_model(&g, &x, &y, &cfg).expect("train sage");
    assert_eq!(rep.history.len(), 12);
    assert!(rep.final_train_loss.is_finite());
    assert!(rep.final_val_loss.is_finite());
    assert!((0.10..=0.90).contains(&rep.best_threshold));

    let mlir = rep.model.to_mlir();
    assert!(mlir.contains("module @trained_sage_module"));
    assert!(mlir.contains("func.func @sage_node_logits"));

    let eval = evaluate_on_test_data(&rep.model, &g, &x, &y).expect("eval test set");
    assert_eq!(eval.node_count, 4);
    assert!((0.0..=1.0).contains(&eval.f1));
}