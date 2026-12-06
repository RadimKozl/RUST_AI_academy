use gds_louvain_communities::{
    LouvainConfig, LouvainError, LouvainWeightBy, TrafficRow, build_traffic_graph, compute_louvain,
};

fn two_cluster_rows() -> Vec<TrafficRow> {
    vec![
        TrafficRow {
            src_node: "A1".into(),
            dst_node: "A2".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "A2".into(),
            dst_node: "A3".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "A3".into(),
            dst_node: "A1".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "B1".into(),
            dst_node: "B2".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Attack".into(),
        },
        TrafficRow {
            src_node: "B2".into(),
            dst_node: "B3".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Attack".into(),
        },
        TrafficRow {
            src_node: "B3".into(),
            dst_node: "B1".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Attack".into(),
        },
        TrafficRow {
            src_node: "A1".into(),
            dst_node: "B1".into(),
            fwd_bytes: Some(5.0),
            bwd_bytes: Some(5.0),
            label: "Normal".into(),
        },
    ]
}

#[test]
fn separates_densely_connected_clusters_with_positive_modularity() {
    let g = build_traffic_graph(&two_cluster_rows());
    let report = compute_louvain(
        &g,
        &LouvainConfig {
            weight_by: LouvainWeightBy::FlowCount,
            ..LouvainConfig::default()
        },
    )
    .expect("louvain");

    assert_eq!(report.community_count, 2);
    assert!(report.modularity > 0.25);
    assert_eq!(report.communities[0].size, 3);
    assert_eq!(report.communities[1].size, 3);
}

#[test]
fn rejects_non_positive_resolution() {
    let g = build_traffic_graph(&two_cluster_rows());
    let err = compute_louvain(
        &g,
        &LouvainConfig {
            resolution: 0.0,
            ..LouvainConfig::default()
        },
    )
    .unwrap_err();

    assert!(matches!(err, LouvainError::InvalidConfig(_)));
}