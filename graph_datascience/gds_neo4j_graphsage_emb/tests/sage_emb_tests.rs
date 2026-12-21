use gds_neo4j_graphsage_emb::{
    compute_metrics, l2_normalize, resolve_default_sage_mlir_path, run_trained_sage, LoadedGraph,
    Matrix, SageWeights, FEATURE_DIM, HIDDEN_DIM,
};

#[test]
fn sage_mlir_parses_and_embeds_with_unit_norm() {
    let mlir_path = resolve_default_sage_mlir_path();
    assert!(mlir_path.exists(), "missing {}", mlir_path.display());

    let weights = SageWeights::from_mlir_file(&mlir_path).expect("parse trained_sage_model.mlir");
    let graph = LoadedGraph {
        host_names: vec!["A".into(), "B".into(), "C".into()],
        features: Matrix::new(
            3,
            FEATURE_DIM,
            vec![
                2.0, 2.0, 2.0, 2.0, 0.9,
                0.1, 0.1, 0.1, 0.1, 0.2,
                -1.0, -1.0, -1.0, -1.0, 0.0,
            ],
        )
        .expect("features"),
        labels: vec![1, 0, 0],
        edges: vec![("A".into(), "B".into())],
    };

    let out = run_trained_sage(&graph, &weights).expect("run_trained_sage");
    assert_eq!(out.embeddings.len(), 3);
    for emb in &out.embeddings {
        assert_eq!(emb.len(), HIDDEN_DIM);
        let norm: f64 = emb.iter().map(|x| x * x).sum::<f64>().sqrt();
        assert!((norm - 1.0).abs() < 1e-6);
    }

    let mut v = vec![3.0, 4.0];
    l2_normalize(&mut v);
    assert!((v[0] - 0.6).abs() < 1e-9);
    let m = compute_metrics(&graph.labels, &out.probs, 0.5);
    assert_eq!(m.tp + m.fp + m.fn_count + m.tn, 3);
}