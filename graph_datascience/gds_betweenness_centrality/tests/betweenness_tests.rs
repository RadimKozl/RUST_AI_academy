use gds_betweenness_centrality::{
    BetweennessConfig, BetweennessWeightBy, TrafficRow, build_traffic_graph, compute_betweenness,
};

fn bridge_rows() -> Vec<TrafficRow> {
    vec![
        TrafficRow {
            src_node: "Client_A".into(),
            dst_node: "Gateway".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "Gateway".into(),
            dst_node: "Core_DB".into(),
            fwd_bytes: Some(200.0),
            bwd_bytes: Some(200.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "Client_B".into(),
            dst_node: "Gateway".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "Gateway".into(),
            dst_node: "SIEM".into(),
            fwd_bytes: Some(150.0),
            bwd_bytes: Some(150.0),
            label: "Normal".into(),
        },
    ]
}

#[test]
fn gateway_ranks_highest_on_bridge_topology() {
    let g = build_traffic_graph(&bridge_rows());
    let report = compute_betweenness(
        &g,
        &BetweennessConfig {
            weight_by: BetweennessWeightBy::Uniform,
            normalize: false,
            undirected: true,
        },
    )
    .expect("betweenness");

    assert_eq!(report.rankings[0].node, "Gateway");
    assert!(report.rankings[0].raw_score > 0.0);
}

#[test]
fn leaf_nodes_have_zero_betweenness() {
    let g = build_traffic_graph(&bridge_rows());
    let report = compute_betweenness(&g, &BetweennessConfig::default()).expect("betweenness");

    let client_a = report
        .rankings
        .iter()
        .find(|r| r.node == "Client_A")
        .expect("Client_A");
    assert!((client_a.score - 0.0).abs() < 1e-9);
}