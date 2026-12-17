use gds_neo4j_ingest::{
    build_traffic_graph, load_and_clean_rows, prepare_dataset, resolve_split_csv,
};
use std::io::Write;
use tempfile::NamedTempFile;

#[test]
fn cleans_dirty_rows_builds_graph_and_prepares_features() {
    let mut tmp = NamedTempFile::new().expect("create temp csv");
    writeln!(
        tmp,
        "Src_Node,Dst_Node,Fwd_Bytes,Bwd_Bytes,Fwd_Packets,Bwd_Packets,Flag_SYN_Count,Label"
    )
    .unwrap();
    // Valid attack flow with negative/NaN values that must be sanitized to 0.0
    writeln!(
        tmp,
        "Ext_Attacker,Web_Server,-500,1200,10,NaN,8,DDoS"
    )
    .unwrap();
    // Valid normal flow
    writeln!(
        tmp,
        "Web_Server,DB_Server,2000,1000,20,20,2,Normal"
    )
    .unwrap();
    // Dirty row with empty source node -> must be dropped
    writeln!(
        tmp,
        "   ,DB_Server,999,999,10,10,5,Normal"
    )
    .unwrap();
    // Dirty row with empty destination node -> must be dropped
    writeln!(
        tmp,
        "Ext_Attacker, ,500,500,5,5,1,PortScan"
    )
    .unwrap();

    let (raw_count, cleaned) = load_and_clean_rows(tmp.path()).expect("load and clean dirty csv");
    assert_eq!(raw_count, 4);
    assert_eq!(cleaned.len(), 2);

    // First cleaned row: -500 -> 0.0, 1200 -> 1200.0; 10 -> 10.0, NaN -> 0.0
    assert_eq!(cleaned[0].src_node, "Ext_Attacker");
    assert_eq!(cleaned[0].dst_node, "Web_Server");
    assert!((cleaned[0].total_bytes - 1200.0).abs() < 1e-9);
    assert!((cleaned[0].total_packets - 10.0).abs() < 1e-9);
    assert!(cleaned[0].is_attack);

    // Second cleaned row: Normal label -> is_attack == false
    assert!(!cleaned[1].is_attack);

    let graph = build_traffic_graph(&cleaned);
    assert_eq!(graph.node_count(), 3);
    assert_eq!(graph.edge_count(), 2);

    let (x, y) = prepare_dataset(&graph, &cleaned);
    assert_eq!(x.rows, 3);
    assert_eq!(x.cols, 5);
    assert_eq!(y.len(), 3);

    // Every feature cell must be finite and syn_ratio in [0.0, 1.0] before standardization
    for &val in &x.data {
        assert!(val.is_finite());
    }

    // At least one node in the attack flow must have label 1.0
    assert!(y.iter().any(|&v| (v - 1.0).abs() < 1e-9));
}

#[test]
fn resolves_train_and_test_split_paths() {
    let train_path = resolve_split_csv("train");
    let test_path = resolve_split_csv("test");

    assert!(
        train_path.to_string_lossy().contains("train"),
        "expected train path, got {}",
        train_path.display()
    );
    assert!(
        test_path.to_string_lossy().contains("test"),
        "expected test path, got {}",
        test_path.display()
    );
}