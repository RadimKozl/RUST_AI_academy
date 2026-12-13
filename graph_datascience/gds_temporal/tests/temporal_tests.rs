use gds_temporal::{
    TemporalConfig, TemporalError, TrafficRow, active_edges_after_event, analyze_temporal_stream,
    build_temporal_graph,
};

fn sample_stream() -> Vec<TrafficRow> {
    vec![
        TrafficRow {
            src_node: "H1".into(),
            dst_node: "S1".into(),
            fwd_bytes: Some(100.0),
            bwd_bytes: Some(50.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "H2".into(),
            dst_node: "S1".into(),
            fwd_bytes: Some(200.0),
            bwd_bytes: Some(100.0),
            label: "Attack".into(),
        },
        TrafficRow {
            src_node: "H1".into(),
            dst_node: "S1".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: Some(50.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "H3".into(),
            dst_node: "S2".into(),
            fwd_bytes: Some(300.0),
            bwd_bytes: Some(150.0),
            label: "Normal".into(),
        },
    ]
}

#[test]
fn builds_snapshots_and_detects_attack_bucket() {
    let rep = analyze_temporal_stream(
        &sample_stream(),
        &TemporalConfig {
            sliding_window_events: 2,
            bucket_size: 2,
        },
    )
    .expect("temporal report");

    assert_eq!(rep.total_events, 4);
    assert_eq!(rep.snapshots.len(), 2);
    assert_eq!(rep.peak_attack_bucket, Some(0));
    assert_eq!(rep.snapshots[0].attack_events, 1);
    assert_eq!(rep.snapshots[0].new_edges_in_bucket, 2);
}

#[test]
fn filters_graph_edges_by_event_index() {
    let g = build_temporal_graph(&sample_stream());
    assert!(active_edges_after_event(&g, 1) <= active_edges_after_event(&g, 3));
}

#[test]
fn rejects_zero_window_or_bucket_size() {
    let err = analyze_temporal_stream(
        &sample_stream(),
        &TemporalConfig {
            sliding_window_events: 0,
            bucket_size: 2,
        },
    )
    .unwrap_err();
    assert!(matches!(err, TemporalError::InvalidConfig(_)));
}