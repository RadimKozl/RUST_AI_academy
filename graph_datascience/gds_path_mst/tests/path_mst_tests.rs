use gds_path_mst::{
    PathMstError, PathWeightBy, ShortestPathConfig, TrafficRow, build_traffic_graph,
    compute_minimum_spanning_tree, compute_shortest_path,
};

fn sample_rows() -> Vec<TrafficRow> {
    vec![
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
            fwd_bytes: Some(10.0),
            bwd_bytes: Some(10.0),
            label: "Normal".into(),
        },
    ]
}

#[test]
fn finds_shortest_path_and_total_cost() {
    let g = build_traffic_graph(&sample_rows());
    let rep = compute_shortest_path(
        &g,
        &ShortestPathConfig {
            source: "A".into(),
            target: "C".into(),
            weight_by: PathWeightBy::Uniform,
            undirected: false,
        },
    )
    .expect("shortest path");

    assert!(rep.reachable);
    assert_eq!(rep.hops.len(), 1);
    assert!((rep.total_cost.unwrap() - 1.0).abs() < 1e-9);
}

#[test]
fn computes_mst_with_n_minus_1_edges() {
    let g = build_traffic_graph(&sample_rows());
    let mst = compute_minimum_spanning_tree(&g, PathWeightBy::Uniform).expect("mst");
    assert_eq!(mst.edge_count, g.node_count() - 1);
}

#[test]
fn returns_error_when_node_missing() {
    let g = build_traffic_graph(&sample_rows());
    let err = compute_shortest_path(
        &g,
        &ShortestPathConfig {
            source: "Missing".into(),
            target: "C".into(),
            weight_by: PathWeightBy::Uniform,
            undirected: false,
        },
    )
    .unwrap_err();
    assert!(matches!(err, PathMstError::NodeNotFound(_)));
}