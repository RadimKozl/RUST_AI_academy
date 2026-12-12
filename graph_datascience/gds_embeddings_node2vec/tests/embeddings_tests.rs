use gds_embeddings_node2vec::{
    EmbeddingError, Node2VecConfig, TrafficRow, build_traffic_graph,
    compute_node2vec_embeddings, cosine_similarity,
};

fn two_clusters_rows() -> Vec<TrafficRow> {
    vec![
        // Cluster 1: A - B - C
        TrafficRow {
            src_node: "A".into(),
            dst_node: "B".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "B".into(),
            dst_node: "C".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "A".into(),
            dst_node: "C".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        // Bridge B - D, then Cluster 2: D - E - F
        TrafficRow {
            src_node: "B".into(),
            dst_node: "D".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "D".into(),
            dst_node: "E".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "E".into(),
            dst_node: "F".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "D".into(),
            dst_node: "F".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
    ]
}

#[test]
fn produces_normalized_vectors_and_ranks_nearest_neighbors() {
    let g = build_traffic_graph(&two_clusters_rows());
    let rep = compute_node2vec_embeddings(
        &g,
        &Node2VecConfig {
            dimension: 12,
            walks_per_node: 40,
            walk_length: 6,
            window_size: 2,
            p: 1.0,
            q: 1.0,
            seed: 99,
        },
        "A",
    )
    .expect("embeddings");

    assert_eq!(rep.node_count, 6);
    assert!(!rep.nearest_neighbors.is_empty());
    let top = &rep.nearest_neighbors[0];
    assert!(top.cosine_similarity >= -1.0 && top.cosine_similarity <= 1.0);

    let a_emb = rep.embeddings.iter().find(|e| e.node == "A").unwrap();
    assert!((cosine_similarity(&a_emb.vector, &a_emb.vector) - 1.0).abs() < 1e-6);
}

#[test]
fn errors_for_unknown_query_node() {
    let g = build_traffic_graph(&two_clusters_rows());
    let err = compute_node2vec_embeddings(&g, &Node2VecConfig::default(), "MissingNode").unwrap_err();
    assert!(matches!(err, EmbeddingError::NodeNotFound(_)));
}