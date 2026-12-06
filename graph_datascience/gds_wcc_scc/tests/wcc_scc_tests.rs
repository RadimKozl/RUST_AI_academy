use gds_wcc_scc::{
    TrafficRow, build_traffic_graph, compute_scc, compute_wcc,
};

fn mixed_rows() -> Vec<TrafficRow> {
    vec![
        // Cycle between A and B -> SCC of size 2
        TrafficRow {
            src_node: "A".into(),
            dst_node: "B".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: Some(50.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "B".into(),
            dst_node: "A".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: Some(50.0),
            label: "Normal".into(),
        },
        // One-way edge B -> C -> C has no return path
        TrafficRow {
            src_node: "B".into(),
            dst_node: "C".into(),
            fwd_bytes: Some(20.0),
            bwd_bytes: Some(0.0),
            label: "Attack".into(),
        },
        // Disconnected component D -> E
        TrafficRow {
            src_node: "D".into(),
            dst_node: "E".into(),
            fwd_bytes: Some(10.0),
            bwd_bytes: Some(10.0),
            label: "Normal".into(),
        },
    ]
}

#[test]
fn detects_weakly_connected_components() {
    let g = build_traffic_graph(&mixed_rows());
    let wcc = compute_wcc(&g);
    assert_eq!(wcc.node_count, 5);
    assert_eq!(wcc.component_count, 2);
    assert_eq!(wcc.largest_component_size, 3);
}

#[test]
fn detects_strongly_connected_components_and_singletons() {
    let g = build_traffic_graph(&mixed_rows());
    let scc = compute_scc(&g);
    assert_eq!(scc.node_count, 5);
    assert_eq!(scc.component_count, 4);
    assert_eq!(scc.largest_component_size, 2);
    assert_eq!(scc.singleton_count, 3);
}