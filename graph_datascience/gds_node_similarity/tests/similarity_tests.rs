use gds_node_similarity::{
    NeighborDirection, NodeSimilarityConfig, SimilarityError, SimilarityMetric,
    SimilarityWeightBy, TrafficRow, build_traffic_graph, compute_node_similarity,
};

fn sample_rows() -> Vec<TrafficRow> {
    vec![
        TrafficRow {
            src_node: "Host_A".into(),
            dst_node: "AD_Server".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Attack".into(),
        },
        TrafficRow {
            src_node: "Host_A".into(),
            dst_node: "DB_Server".into(),
            fwd_bytes: Some(200.0),
            bwd_bytes: Some(200.0),
            label: "Attack".into(),
        },
        TrafficRow {
            src_node: "Host_B".into(),
            dst_node: "AD_Server".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "Host_B".into(),
            dst_node: "DB_Server".into(),
            fwd_bytes: Some(200.0),
            bwd_bytes: Some(200.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "Ext_Attacker".into(),
            dst_node: "AD_Server".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: None,
            label: "Attack".into(),
        },
        TrafficRow {
            src_node: "Ext_Attacker".into(),
            dst_node: "DB_Server".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: None,
            label: "Attack".into(),
        },
        TrafficRow {
            src_node: "Ext_Attacker".into(),
            dst_node: "SIEM_Log".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: None,
            label: "Normal".into(),
        },
    ]
}

#[test]
fn identical_outgoing_targets_give_jaccard_one() {
    let g = build_traffic_graph(&sample_rows());
    let report = compute_node_similarity(
        &g,
        &NodeSimilarityConfig {
            metric: SimilarityMetric::Jaccard,
            direction: NeighborDirection::Outgoing,
            weight_by: SimilarityWeightBy::FlowCount,
            min_similarity: 0.9,
            top_k: 10,
            focus_nodes: Vec::new(),
        },
    )
    .expect("jaccard");

    assert_eq!(report.pairs.len(), 1);
    assert_eq!(report.pairs[0].node_a, "Host_A");
    assert_eq!(report.pairs[0].node_b, "Host_B");
    assert!((report.pairs[0].similarity - 1.0).abs() < 1e-9);
}

#[test]
fn cosine_similarity_ranks_matching_incoming_attack_profiles() {
    let g = build_traffic_graph(&sample_rows());
    let report = compute_node_similarity(
        &g,
        &NodeSimilarityConfig {
            metric: SimilarityMetric::Cosine,
            direction: NeighborDirection::Incoming,
            weight_by: SimilarityWeightBy::AttackCount,
            min_similarity: 0.9,
            top_k: 10,
            focus_nodes: Vec::new(),
        },
    )
    .expect("cosine");

    assert_eq!(report.pairs.len(), 1);
    assert_eq!(report.pairs[0].node_a, "AD_Server");
    assert_eq!(report.pairs[0].node_b, "DB_Server");
    assert!((report.pairs[0].similarity - 1.0).abs() < 1e-9);
}

#[test]
fn rejects_out_of_range_min_similarity() {
    let g = build_traffic_graph(&sample_rows());
    let err = compute_node_similarity(
        &g,
        &NodeSimilarityConfig {
            min_similarity: 1.5,
            ..NodeSimilarityConfig::default()
        },
    )
    .unwrap_err();

    assert!(matches!(err, SimilarityError::InvalidConfig(_)));
}