use gds_whatif_segmentation_simulation::{
    EdgeRankBy, SubgraphConfig, SvgLayoutConfig, TrafficGraphError, TrafficRow,
    analyze_traffic_graph, build_traffic_graph, extract_subgraph, render_segmentation_report,
    simulate_segmentation, write_analysis_report_svg, write_attacks_by_dst_chart,
    write_segmentation_report_svg, write_subgraph_svg,
};
use tempfile::tempdir;

fn sample_rows() -> Vec<TrafficRow> {
    vec![
        TrafficRow {
            timestamp: "2026-01-15 00:00:01".into(),
            src_node: "Ext_Attacker".into(),
            dst_node: "SIEM_Log".into(),
            src_ip: "1.2.3.4".into(),
            dst_ip: "10.0.20.102".into(),
            src_port: Some(50000),
            dst_port: Some(443),
            protocol: "TCP".into(),
            fwd_bytes: Some(200.0),
            bwd_bytes: None,
            label: "Attack".into(),
        },
        TrafficRow {
            timestamp: "2026-01-15 00:00:02".into(),
            src_node: "Ext_Attacker".into(),
            dst_node: "DB_Server".into(),
            src_ip: "1.2.3.4".into(),
            dst_ip: "10.0.20.103".into(),
            src_port: Some(50001),
            dst_port: Some(5432),
            protocol: "TCP".into(),
            fwd_bytes: Some(400.0),
            bwd_bytes: Some(100.0),
            label: "Attack".into(),
        },
        TrafficRow {
            timestamp: "2026-01-15 00:00:03".into(),
            src_node: "WAF".into(),
            dst_node: "AD_Server".into(),
            src_ip: "10.0.1.5".into(),
            dst_ip: "10.0.20.101".into(),
            src_port: Some(41000),
            dst_port: Some(389),
            protocol: "TCP".into(),
            fwd_bytes: Some(150.0),
            bwd_bytes: Some(150.0),
            label: "Normal".into(),
        },
    ]
}

#[test]
fn enforces_max_nodes_and_max_edges_budget() {
    let (full, _) = build_traffic_graph(&sample_rows()).expect("graph builds");
    assert_eq!(full.node_count(), 5);
    assert_eq!(full.edge_count(), 3);

    let sub = extract_subgraph(
        &full,
        SubgraphConfig {
            max_nodes: 3,
            max_edges: 2,
            only_attacks: true,
            rank_by: EdgeRankBy::AttackCount,
        },
    )
    .expect("subgraph builds");

    assert!(sub.node_count() <= 3);
    assert!(sub.edge_count() <= 2);
    assert_eq!(sub.edge_count(), 2);
}

#[test]
fn rejects_impossible_budget() {
    let (full, _) = build_traffic_graph(&sample_rows()).expect("graph builds");
    let err = extract_subgraph(
        &full,
        SubgraphConfig {
            max_nodes: 1,
            max_edges: 1,
            only_attacks: false,
            rank_by: EdgeRankBy::FlowCount,
        },
    )
    .unwrap_err();

    assert!(matches!(err, TrafficGraphError::InvalidSubgraphBudget));
}

#[test]
fn renders_subgraph_svg_and_attacks_chart() {
    let rows = sample_rows();
    let (full, _) = build_traffic_graph(&rows).expect("graph builds");
    let sub = extract_subgraph(
        &full,
        SubgraphConfig {
            max_nodes: 4,
            max_edges: 2,
            only_attacks: true,
            rank_by: EdgeRankBy::AttackCount,
        },
    )
    .expect("subgraph builds");

    let dir = tempdir().expect("tempdir");
    let svg_path = dir.path().join("attack_sub.svg");
    write_subgraph_svg(&sub, SvgLayoutConfig::default(), &svg_path).expect("renders svg");

    let svg_text = std::fs::read_to_string(&svg_path).expect("reads svg");
    assert!(svg_text.contains("<svg"));
    assert!(svg_text.contains("Ext_Attacker"));

    let chart_path = dir.path().join("attacks_by_dst.png");
    write_attacks_by_dst_chart(&rows, &chart_path).expect("renders png chart");
    assert!(chart_path.exists());
}

#[test]
fn analyzes_exact_brandes_centrality_and_renders_report_svg() {
    let mut rows = sample_rows();
    rows.push(TrafficRow {
        timestamp: "2026-01-15 00:00:04".into(),
        src_node: "Ext_Attacker".into(),
        dst_node: "WAF".into(),
        src_ip: "1.2.3.4".into(),
        dst_ip: "10.0.1.5".into(),
        src_port: Some(50002),
        dst_port: Some(443),
        protocol: "TCP".into(),
        fwd_bytes: Some(120.0),
        bwd_bytes: Some(80.0),
        label: "Attack".into(),
    });

    let (full, _) = build_traffic_graph(&rows).expect("graph builds");
    let report = analyze_traffic_graph(&full, "Ext_Attacker");

    assert_eq!(report.node_count, 5);
    assert_eq!(report.edge_count, 4);
    assert!(!report.is_cyclic);
    assert_eq!(report.weakly_connected_components, 1);

    let waf = report
        .node_metrics
        .iter()
        .find(|m| m.name == "WAF")
        .expect("WAF present");
    let expected_waf_bc = 1.0 / ((5.0 - 1.0) * (5.0 - 2.0));
    assert!((waf.betweenness - expected_waf_bc).abs() < 1e-12);

    let ad_server = report
        .node_metrics
        .iter()
        .find(|m| m.name == "AD_Server")
        .expect("AD_Server present");
    assert_eq!(ad_server.betweenness, 0.0);

    let attacker = report
        .attacker_report
        .as_ref()
        .expect("Ext_Attacker should be present");
    assert_eq!(attacker.reachable_nodes_count, 4);

    let dir = tempdir().expect("tempdir");
    let report_svg = dir.path().join("analysis_report.svg");
    write_analysis_report_svg(&report, &report_svg).expect("renders analysis svg");
    let svg_text = std::fs::read_to_string(&report_svg).expect("reads analysis svg");
    assert!(svg_text.contains("<svg"));
    assert!(svg_text.contains("Graph Data Science Report"));
}

#[test]
fn simulates_what_if_segmentation_without_mutating_original_graph() {
    let (full, _) = build_traffic_graph(&sample_rows()).expect("graph builds");
    let blocked = [("Ext_Attacker", "SIEM_Log"), ("Ext_Attacker", "DB_Server")];

    let sim = simulate_segmentation(
        &full,
        "Isolate SIEM and DB from Ext_Attacker",
        "Ext_Attacker",
        &blocked,
    );

    // Original graph remains untouched
    assert_eq!(full.edge_count(), 3);
    assert_eq!(sim.removed_edges.len(), 2);
    
    assert_eq!(sim.baseline_reachable, 2);

    assert_eq!(sim.segmented_reachable, 0);
    assert_eq!(sim.baseline_total_attacks, 2);
    assert_eq!(sim.segmented_total_attacks, 0);

    let text = render_segmentation_report(&sim);
    assert!(text.contains("Isolate SIEM and DB from Ext_Attacker"));

    let dir = tempdir().expect("tempdir");
    let seg_svg = dir.path().join("segmentation_report.svg");
    write_segmentation_report_svg(&sim, &seg_svg).expect("renders segmentation svg");
    assert!(seg_svg.exists());
}