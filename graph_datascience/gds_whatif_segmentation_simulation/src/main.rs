use anyhow::{Context, Result};
use gds_whatif_segmentation_simulation::{
    EdgeRankBy, SubgraphConfig, SvgLayoutConfig, analyze_traffic_graph, build_traffic_graph,
    extract_subgraph, load_traffic_rows, render_analysis_report, render_graph_summary,
    render_segmentation_report, simulate_segmentation, write_analysis_report_svg,
    write_attacks_by_dst_chart, write_dot_file, write_segmentation_report_svg,
    write_subgraph_svg,
};

fn main() -> Result<()> {
    let csv_path = "data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load dataset from '{csv_path}'"))?;

    let (full_graph, stats) =
        build_traffic_graph(&rows).context("failed to build full traffic graph")?;

    println!(
        "Full graph loaded: {} nodes, {} edges (from {} rows, {} attacks)\n",
        full_graph.node_count(),
        full_graph.edge_count(),
        stats.total_rows,
        stats.attack_rows
    );

    let layout_cfg = SvgLayoutConfig::default();

    // 1. Bounded subgraph of the top traffic edges (max 10 nodes, max 12 edges)
    let top_traffic_cfg = SubgraphConfig {
        max_nodes: 10,
        max_edges: 12,
        only_attacks: false,
        rank_by: EdgeRankBy::FlowCount,
    };
    let traffic_subgraph = extract_subgraph(&full_graph, top_traffic_cfg)
        .context("failed to extract top-traffic subgraph")?;

    println!(
        "{}",
        render_graph_summary("Top Traffic Subgraph", &traffic_subgraph, Some(&stats))
    );
    write_dot_file(&traffic_subgraph, "subgraph_top_traffic.dot")
        .context("failed to write subgraph_top_traffic.dot")?;
    write_subgraph_svg(&traffic_subgraph, layout_cfg, "subgraph_top_traffic.svg")
        .context("failed to write subgraph_top_traffic.svg")?;

    // 2. Bounded subgraph focused strictly on Attack edges (max 8 nodes, max 10 edges)
    let attack_cfg = SubgraphConfig {
        max_nodes: 8,
        max_edges: 10,
        only_attacks: true,
        rank_by: EdgeRankBy::AttackCount,
    };
    let attack_subgraph = extract_subgraph(&full_graph, attack_cfg)
        .context("failed to extract attack subgraph")?;

    println!(
        "{}",
        render_graph_summary("Attack Subgraph", &attack_subgraph, None)
    );
    write_dot_file(&attack_subgraph, "subgraph_attacks.dot")
        .context("failed to write subgraph_attacks.dot")?;
    write_subgraph_svg(&attack_subgraph, layout_cfg, "subgraph_attacks.svg")
        .context("failed to write subgraph_attacks.svg")?;

    // 3. Bar chart of attacks per destination node via plotters
    write_attacks_by_dst_chart(&rows, "attacks_by_dst.png")
        .context("failed to write attacks_by_dst.png")?;

    // 4. Full-graph GDS analysis (Centrality, Components, BFS & Dijkstra) + SVG dashboard
    let analysis = analyze_traffic_graph(&full_graph, "Ext_Attacker");
    println!("\n{}", render_analysis_report(&analysis, 10));
    write_analysis_report_svg(&analysis, "analysis_report.svg")
        .context("failed to write analysis_report.svg")?;

    // 5. What-If Segmentation Simulation: block direct Ext_Attacker paths to core servers
    let blocked_core_paths = [
        ("Ext_Attacker", "SIEM_Log"),
        ("Ext_Attacker", "File_Server"),
        ("Ext_Attacker", "DB_Server"),
        ("Ext_Attacker", "AD_Server"),
    ];
    let sim = simulate_segmentation(
        &full_graph,
        "Block Direct Attacker-to-Core Paths",
        "Ext_Attacker",
        &blocked_core_paths,
    );
    println!("\n{}", render_segmentation_report(&sim));
    write_segmentation_report_svg(&sim, "segmentation_report.svg")
        .context("failed to write segmentation_report.svg")?;

    println!("Exported DOT, SVG (subgraphs + analysis_report.svg + segmentation_report.svg), and PNG files.");
    Ok(())
}
