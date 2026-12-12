use gds_link_prediction::{
    LinkPredError, LinkPredictionConfig, TrafficRow, build_traffic_graph,
    compute_link_predictions,
};

fn wedge_rows() -> Vec<TrafficRow> {
    vec![
        TrafficRow {
            src_node: "A".into(),
            dst_node: "Bridge".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: Some(50.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "Bridge".into(),
            dst_node: "B".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: Some(50.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "Bridge".into(),
            dst_node: "C".into(),
            fwd_bytes: Some(50.0),
            bwd_bytes: Some(50.0),
            label: "Normal".into(),
        },
    ]
}

#[test]
fn scores_common_neighbors_and_adamic_adar_for_unconnected_pair() {
    let g = build_traffic_graph(&wedge_rows());
    let rep = compute_link_predictions(
        &g,
        &LinkPredictionConfig {
            source_node: "A".into(),
            walks_per_node: 200,
            max_steps: 2,
            seed: 7,
        },
    )
    .expect("predictions");

    let b_pred = rep.predictions.iter().find(|p| p.target == "B").unwrap();
    assert_eq!(b_pred.common_neighbors, 1);
    let expected_aa = 1.0 / (3.0_f64).ln();
    assert!((b_pred.adamic_adar - expected_aa).abs() < 1e-9);
    assert!(!rep.rw_predictions.is_empty());
}

#[test]
fn errors_when_source_node_missing() {
    let g = build_traffic_graph(&wedge_rows());
    let err = compute_link_predictions(
        &g,
        &LinkPredictionConfig {
            source_node: "Ghost".into(),
            walks_per_node: 50,
            max_steps: 2,
            seed: 1,
        },
    )
    .unwrap_err();
    assert!(matches!(err, LinkPredError::SourceNotFound(_)));
}