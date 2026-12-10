use gds_closeness_harmonic::{
    ProximityConfig, ProximityWeightBy, TrafficRow, build_traffic_graph,
    compute_closeness_harmonic,
};

fn star_rows() -> Vec<TrafficRow> {
    vec![
        TrafficRow {
            src_node: "Hub".into(),
            dst_node: "N1".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "Hub".into(),
            dst_node: "N2".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "Hub".into(),
            dst_node: "N3".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(100.0),
            label: "Normal".into(),
        },
    ]
}

#[test]
fn ranks_hub_highest_in_star_topology() {
    let g = build_traffic_graph(&star_rows());
    let rep = compute_closeness_harmonic(
        &g,
        &ProximityConfig {
            weight_by: ProximityWeightBy::Uniform,
            undirected: true,
        },
    );

    assert_eq!(rep.rankings[0].node, "Hub");
    assert!((rep.rankings[0].closeness - 1.0).abs() < 1e-9);
    assert!((rep.rankings[0].harmonic - 1.0).abs() < 1e-9);
}

#[test]
fn handles_unreachable_nodes_in_directed_mode() {
    let g = build_traffic_graph(&star_rows());
    let rep = compute_closeness_harmonic(
        &g,
        &ProximityConfig {
            weight_by: ProximityWeightBy::Uniform,
            undirected: false,
        },
    );

    let leaf = rep.rankings.iter().find(|r| r.node == "N1").unwrap();
    assert_eq!(leaf.reachable_nodes, 0);
    assert_eq!(leaf.closeness, 0.0);
    assert_eq!(leaf.harmonic, 0.0);
}