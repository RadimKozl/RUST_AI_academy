use gds_kcore::{KCoreConfig, KCoreWeightBy, TrafficRow, build_traffic_graph, compute_kcore};

fn triangle_plus_tail_rows() -> Vec<TrafficRow> {
    vec![
        // Triangle A - B - C -> 2-core
        TrafficRow {
            src_node: "A".into(),
            dst_node: "B".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: Some(50.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "B".into(),
            dst_node: "C".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: Some(50.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "C".into(),
            dst_node: "A".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: Some(50.0),
            label: "Normal".into(),
        },
        // Tail node D attached only to C -> coreness 1
        TrafficRow {
            src_node: "C".into(),
            dst_node: "D".into(),
            fwd_bytes: Some(10.0),
            bwd_bytes: Some(10.0),
            label: "Normal".into(),
        },
    ]
}

#[test]
fn separates_2core_triangle_from_1core_leaf() {
    let g = build_traffic_graph(&triangle_plus_tail_rows());
    let rep = compute_kcore(&g, &KCoreConfig::default());

    assert_eq!(rep.max_coreness, 2);
    assert_eq!(rep.innermost_core_size, 3);
    let d_entry = rep.rankings.iter().find(|r| r.node == "D").unwrap();
    assert_eq!(d_entry.coreness, 1);
}

#[test]
fn respects_min_weight_filter() {
    let mut rows = triangle_plus_tail_rows();
    // Make A-B heavy (300 flows), others light (1 flow)
    for _ in 0..299 {
        rows.push(TrafficRow {
            src_node: "A".into(),
            dst_node: "B".into(),
            fwd_bytes: Some(10.0),
            bwd_bytes: Some(10.0),
            label: "Normal".into(),
        });
    }
    let g = build_traffic_graph(&rows);
    let rep = compute_kcore(
        &g,
        &KCoreConfig {
            weight_by: KCoreWeightBy::FlowCount,
            min_weight: 200.0,
        },
    );
    assert_eq!(rep.max_coreness, 1);
}