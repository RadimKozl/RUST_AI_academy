use gds_neo4j_gcn_infer::{
    compute_metrics, gcn_propagate, resolve_default_mlir_path, run_trained_gcn_forward, sigmoid,
    ClassificationMetrics, GcnWeights, LoadedNeo4jGraph, Matrix, FEATURE_DIM, HIDDEN_DIM,
};

#[test]
fn mlir_model_file_parses_and_matches_builtin_weights() {
    let mlir_path = resolve_default_mlir_path();
    assert!(
        mlir_path.exists(),
        "expected MLIR file at {}",
        mlir_path.display()
    );

    let parsed = GcnWeights::from_mlir_file(&mlir_path).expect("parse model/trained_gcn_model.mlir");
    let builtin = GcnWeights::trained_from_mlir().expect("builtin weights");

    assert_eq!(parsed.w1.rows, FEATURE_DIM);
    assert_eq!(parsed.w1.cols, HIDDEN_DIM);
    assert_eq!(parsed.w2.rows, HIDDEN_DIM);
    assert_eq!(parsed.w2.cols, 1);
    assert!((parsed.b2 - builtin.b2).abs() < 1e-6);

    for (a, b) in parsed.w1.data.iter().zip(builtin.w1.data.iter()) {
        assert!((a - b).abs() < 1e-6);
    }
    for (a, b) in parsed.w2.data.iter().zip(builtin.w2.data.iter()) {
        assert!((a - b).abs() < 1e-6);
    }
}

#[test]
fn gcn_propagate_preserves_shape_and_handles_empty_graph() {
    let empty_features = Matrix::zeros(0, FEATURE_DIM);
    let empty_out = gcn_propagate(&[], &[], &empty_features);
    assert_eq!(empty_out.rows, 0);
    assert_eq!(empty_out.cols, FEATURE_DIM);

    let hosts = vec!["HostA".to_string(), "HostB".to_string(), "HostC".to_string()];
    let edges = vec![
        ("HostA".to_string(), "HostB".to_string()),
        ("HostB".to_string(), "HostC".to_string()),
    ];
    let features = Matrix::new(
        3,
        FEATURE_DIM,
        vec![
            1.0, 0.5, 2.0, 1.0, 0.8,
            0.2, 0.1, 0.4, 0.2, 0.1,
            0.0, 0.0, 0.0, 0.0, 0.0,
        ],
    )
    .expect("valid feature matrix");

    let prop = gcn_propagate(&hosts, &edges, &features);
    assert_eq!(prop.rows, 3);
    assert_eq!(prop.cols, FEATURE_DIM);
    for &v in &prop.data {
        assert!(v.is_finite());
    }
}

#[test]
fn trained_gcn_forward_produces_valid_probabilities_and_metrics() {
    let graph = LoadedNeo4jGraph {
        host_names: vec![
            "Ext_Attacker".to_string(),
            "Web_Server".to_string(),
            "DB_Server".to_string(),
            "Workstation_1".to_string(),
        ],
        features: Matrix::new(
            4,
            FEATURE_DIM,
            vec![
                3.5, 4.0, 5.0, 4.2, 0.95,
                2.0, 2.5, 3.0, 2.4, 0.60,
                -1.0, -0.8, -1.2, -0.9, 0.05,
                -1.5, -1.2, -1.4, -1.1, 0.02,
            ],
        )
        .expect("valid matrix"),
        labels: vec![1, 1, 0, 0],
        edges: vec![
            ("Ext_Attacker".to_string(), "Web_Server".to_string()),
            ("Web_Server".to_string(), "DB_Server".to_string()),
        ],
    };

    let weights = GcnWeights::trained_from_mlir().expect("valid weights");
    let probs = run_trained_gcn_forward(&graph, &weights).expect("gcn forward should succeed");

    assert_eq!(probs.len(), graph.host_names.len());
    for &p in &probs {
        assert!(p.is_finite());
        assert!((0.0..=1.0).contains(&p), "probability out of range: {p}");
    }

    let metrics: ClassificationMetrics = compute_metrics(&graph.labels, &probs, 0.5);
    assert_eq!(
        metrics.tp + metrics.fp + metrics.fn_count + metrics.tn,
        graph.labels.len()
    );
    assert!((sigmoid(0.0) - 0.5).abs() < 1e-9);
}