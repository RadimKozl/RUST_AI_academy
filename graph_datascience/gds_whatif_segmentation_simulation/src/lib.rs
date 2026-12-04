use csv::ReaderBuilder;
use petgraph::Direction;
use petgraph::algo::{connected_components, dijkstra, is_cyclic_directed, kosaraju_scc};
use petgraph::dot::{Config, Dot};
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use plotters::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::f64::consts::PI;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use thiserror::Error;

/// Domain errors for loading, filtering, and rendering network traffic graphs.
#[derive(Debug, Error)]
pub enum TrafficGraphError {
    #[error("failed to read CSV file '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write output file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("source or destination node is missing in graph index")]
    MissingNodeIndex,
    #[error("invalid subgraph budget: max_nodes must be >= 2 when max_edges > 0")]
    InvalidSubgraphBudget,
}

/// Raw CSV row matching the enterprise network traffic dataset schema.
#[derive(Debug, Deserialize, Clone)]
pub struct TrafficRow {
    #[serde(rename = "Timestamp")]
    pub timestamp: String,
    #[serde(rename = "Src_Node")]
    pub src_node: String,
    #[serde(rename = "Dst_Node")]
    pub dst_node: String,
    #[serde(rename = "Src_IP")]
    pub src_ip: String,
    #[serde(rename = "Dst_IP")]
    pub dst_ip: String,
    #[serde(rename = "Src_Port")]
    pub src_port: Option<u32>,
    #[serde(rename = "Dst_Port")]
    pub dst_port: Option<u32>,
    #[serde(rename = "Protocol")]
    pub protocol: String,
    #[serde(rename = "Fwd_Bytes")]
    pub fwd_bytes: Option<f64>,
    #[serde(rename = "Bwd_Bytes")]
    pub bwd_bytes: Option<f64>,
    #[serde(rename = "Label")]
    pub label: String,
}

/// Node metadata stored in the directed traffic graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkNode {
    pub name: String,
    pub is_destination_target: bool,
}

/// Aggregated edge payload between source and destination network nodes.
#[derive(Debug, Clone, PartialEq)]
pub struct FlowEdge {
    pub flow_count: usize,
    pub attack_count: usize,
    pub total_bytes: f64,
    pub protocols: Vec<String>,
}

/// Summary statistics gathered during CSV ingestion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IngestionStats {
    pub total_rows: usize,
    pub attack_rows: usize,
    pub missing_fwd_bytes: usize,
    pub missing_bwd_bytes: usize,
}

/// Ranking criterion for selecting edges into a bounded subgraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeRankBy {
    FlowCount,
    AttackCount,
}

/// Constraints defining the extracted subgraph size and focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubgraphConfig {
    pub max_nodes: usize,
    pub max_edges: usize,
    pub only_attacks: bool,
    pub rank_by: EdgeRankBy,
}

#[derive(Debug, Clone, Copy)]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct SvgLayoutConfig {
    pub width: f64,
    pub height: f64,
    pub radius_ratio: f64,
}

impl Default for SvgLayoutConfig {
    fn default() -> Self {
        Self {
            width: 1200.0,
            height: 800.0,
            radius_ratio: 0.35,
        }
    }
}

/// Per-node structural and weighted centrality metrics.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeCentralityMetrics {
    pub name: String,
    pub in_degree: usize,
    pub out_degree: usize,
    pub total_degree: usize,
    pub in_flows: usize,
    pub out_flows: usize,
    pub in_attacks: usize,
    pub out_attacks: usize,
    pub in_bytes: f64,
    pub out_bytes: f64,
    pub betweenness: f64,
}

/// Reachability and shortest-path summary from a chosen source node (e.g., `Ext_Attacker`).
#[derive(Debug, Clone, PartialEq)]
pub struct AttackerReachabilityReport {
    pub source_node: String,
    pub reachable_nodes_count: usize,
    pub hop_distances: Vec<(String, usize)>,
    pub cheapest_weighted_paths: Vec<(String, f64)>,
}

/// Global structural report combining Petgraph algorithms and exact Brandes centrality.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphAnalysisReport {
    pub node_count: usize,
    pub edge_count: usize,
    pub is_cyclic: bool,
    pub weakly_connected_components: usize,
    pub strongly_connected_components: usize,
    pub largest_scc_size: usize,
    pub node_metrics: Vec<NodeCentralityMetrics>,
    pub attacker_report: Option<AttackerReachabilityReport>,
}

/// Summary of an edge removed during a What-If segmentation simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct RemovedEdgeSummary {
    pub src_node: String,
    pub dst_node: String,
    pub flow_count: usize,
    pub attack_count: usize,
    pub total_bytes: f64,
}

/// Before/after comparison from simulating network segmentation on a cloned graph.
#[derive(Debug, Clone, PartialEq)]
pub struct SegmentationReport {
    pub policy_name: String,
    pub attacker_name: String,
    pub removed_edges: Vec<RemovedEdgeSummary>,
    pub baseline_reachable: usize,
    pub segmented_reachable: usize,
    pub baseline_total_attacks: usize,
    pub segmented_total_attacks: usize,
    pub baseline_report: GraphAnalysisReport,
    pub segmented_report: GraphAnalysisReport,
}

/// Loads rows from a CSV file while tolerating dirty/missing numeric fields.
pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, TrafficGraphError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| TrafficGraphError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for record in reader.deserialize::<TrafficRow>() {
        let row = record.map_err(|e| TrafficGraphError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;
        rows.push(row);
    }

    Ok(rows)
}

/// Aggregates raw traffic flows into a directed graph of network nodes.
pub fn build_traffic_graph(
    rows: &[TrafficRow],
) -> Result<(DiGraph<NetworkNode, FlowEdge>, IngestionStats), TrafficGraphError> {
    let mut stats = IngestionStats {
        total_rows: rows.len(),
        ..IngestionStats::default()
    };

    let mut dst_names: BTreeSet<String> = BTreeSet::new();
    let mut all_names: BTreeSet<String> = BTreeSet::new();

    for row in rows {
        let src = row.src_node.trim();
        let dst = row.dst_node.trim();
        if !src.is_empty() {
            all_names.insert(src.to_string());
        }
        if !dst.is_empty() {
            all_names.insert(dst.to_string());
            dst_names.insert(dst.to_string());
        }
        if row.label.trim() != "Normal" {
            stats.attack_rows += 1;
        }
        if row.fwd_bytes.is_none() {
            stats.missing_fwd_bytes += 1;
        }
        if row.bwd_bytes.is_none() {
            stats.missing_bwd_bytes += 1;
        }
    }

    let mut graph: DiGraph<NetworkNode, FlowEdge> = DiGraph::new();
    let mut node_map: HashMap<String, NodeIndex> = HashMap::with_capacity(all_names.len());

    for name in all_names {
        let is_dst = dst_names.contains(&name);
        let idx = graph.add_node(NetworkNode {
            name: name.clone(),
            is_destination_target: is_dst,
        });
        node_map.insert(name, idx);
    }

    struct EdgeAcc {
        flow_count: usize,
        attack_count: usize,
        total_bytes: f64,
        protocols: BTreeSet<String>,
    }

    let mut edge_acc: BTreeMap<(NodeIndex, NodeIndex), EdgeAcc> = BTreeMap::new();

    for row in rows {
        let src = row.src_node.trim();
        let dst = row.dst_node.trim();
        if src.is_empty() || dst.is_empty() {
            continue;
        }

        let src_idx = *node_map
            .get(src)
            .ok_or(TrafficGraphError::MissingNodeIndex)?;
        let dst_idx = *node_map
            .get(dst)
            .ok_or(TrafficGraphError::MissingNodeIndex)?;

        let bytes = row.fwd_bytes.unwrap_or(0.0) + row.bwd_bytes.unwrap_or(0.0);
        let is_attack = row.label.trim() != "Normal";
        let proto = row.protocol.trim().to_string();

        let entry = edge_acc.entry((src_idx, dst_idx)).or_insert_with(|| EdgeAcc {
            flow_count: 0,
            attack_count: 0,
            total_bytes: 0.0,
            protocols: BTreeSet::new(),
        });

        entry.flow_count += 1;
        if is_attack {
            entry.attack_count += 1;
        }
        entry.total_bytes += bytes;
        if !proto.is_empty() {
            entry.protocols.insert(proto);
        }
    }

    for ((src_idx, dst_idx), acc) in edge_acc {
        graph.add_edge(
            src_idx,
            dst_idx,
            FlowEdge {
                flow_count: acc.flow_count,
                attack_count: acc.attack_count,
                total_bytes: acc.total_bytes,
                protocols: acc.protocols.into_iter().collect(),
            },
        );
    }

    Ok((graph, stats))
}

/// Extracts a bounded subgraph respecting `max_nodes` and `max_edges`.
pub fn extract_subgraph(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    config: SubgraphConfig,
) -> Result<DiGraph<NetworkNode, FlowEdge>, TrafficGraphError> {
    if config.max_edges > 0 && config.max_nodes < 2 {
        return Err(TrafficGraphError::InvalidSubgraphBudget);
    }

    let mut candidates: Vec<(NodeIndex, NodeIndex, &FlowEdge)> = graph
        .edge_references()
        .filter(|e| !config.only_attacks || e.weight().attack_count > 0)
        .map(|e| (e.source(), e.target(), e.weight()))
        .collect();

    candidates.sort_by(|a, b| {
        let primary = match config.rank_by {
            EdgeRankBy::FlowCount => b.2.flow_count.cmp(&a.2.flow_count),
            EdgeRankBy::AttackCount => b
                .2
                .attack_count
                .cmp(&a.2.attack_count)
                .then_with(|| b.2.flow_count.cmp(&a.2.flow_count)),
        };
        primary
            .then_with(|| graph[a.0].name.cmp(&graph[b.0].name))
            .then_with(|| graph[a.1].name.cmp(&graph[b.1].name))
    });

    let mut sub: DiGraph<NetworkNode, FlowEdge> = DiGraph::new();
    let mut sub_nodes: HashMap<NodeIndex, NodeIndex> = HashMap::with_capacity(config.max_nodes);

    for (src_orig, dst_orig, weight) in candidates {
        if sub.edge_count() >= config.max_edges {
            break;
        }

        let new_nodes_needed = usize::from(!sub_nodes.contains_key(&src_orig))
            + usize::from(src_orig != dst_orig && !sub_nodes.contains_key(&dst_orig));

        if sub.node_count() + new_nodes_needed > config.max_nodes {
            continue;
        }

        let src_sub = *sub_nodes
            .entry(src_orig)
            .or_insert_with(|| sub.add_node(graph[src_orig].clone()));
        let dst_sub = *sub_nodes
            .entry(dst_orig)
            .or_insert_with(|| sub.add_node(graph[dst_orig].clone()));

        sub.add_edge(src_sub, dst_sub, weight.clone());
    }

    Ok(sub)
}

/// Renders a readable terminal summary of a graph or extracted subgraph.
pub fn render_graph_summary(
    title: &str,
    graph: &DiGraph<NetworkNode, FlowEdge>,
    stats: Option<&IngestionStats>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "=== {} ===", title);

    if let Some(s) = stats {
        let _ = writeln!(
            out,
            "CSV Rows: {} | Attacks: {} | Missing Fwd_Bytes: {} | Missing Bwd_Bytes: {}",
            s.total_rows, s.attack_rows, s.missing_fwd_bytes, s.missing_bwd_bytes
        );
    }

    let _ = writeln!(
        out,
        "Topology: {} nodes, {} directed edges\n",
        graph.node_count(),
        graph.edge_count()
    );

    let mut edges: Vec<(String, String, &FlowEdge)> = graph
        .edge_references()
        .map(|e| {
            (
                graph[e.source()].name.clone(),
                graph[e.target()].name.clone(),
                e.weight(),
            )
        })
        .collect();

    edges.sort_by(|a, b| {
        b.2.attack_count
            .cmp(&a.2.attack_count)
            .then_with(|| b.2.flow_count.cmp(&a.2.flow_count))
    });

    for (src, dst, w) in edges {
        let tag = if w.attack_count > 0 { "[!]" } else { "[ ]" };
        let _ = writeln!(
            out,
            "  {} {} -> {} | flows: {} | attacks: {} | bytes: {:.0} | proto: [{}]",
            tag,
            src,
            dst,
            w.flow_count,
            w.attack_count,
            w.total_bytes,
            w.protocols.join(", ")
        );
    }

    out
}

/// Exports the directed traffic graph to Graphviz DOT format.
pub fn render_traffic_dot(graph: &DiGraph<NetworkNode, FlowEdge>) -> String {
    let dot = Dot::with_attr_getters(
        graph,
        &[Config::EdgeNoLabel, Config::NodeNoLabel],
        &|_g, edge_ref| {
            let w = edge_ref.weight();
            let color = if w.attack_count > 0 { "red" } else { "gray40" };
            format!(
                r#"label="flows={} (atk={})\n{:.0} B" color="{}" penwidth={}"#,
                w.flow_count,
                w.attack_count,
                w.total_bytes,
                color,
                if w.attack_count > 0 { 2.0 } else { 1.0 }
            )
        },
        &|_g, (_idx, node)| {
            let shape = if node.is_destination_target {
                "box"
            } else {
                "ellipse"
            };
            format!(r#"label="{}" shape="{}""#, node.name, shape)
        },
    );
    format!("{:?}", dot)
}

/// Writes Graphviz DOT content to disk.
pub fn write_dot_file<P: AsRef<Path>>(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    path: P,
) -> Result<(), TrafficGraphError> {
    let path_ref = path.as_ref();
    let dot = render_traffic_dot(graph);
    fs::write(path_ref, dot).map_err(|e| TrafficGraphError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

/// Computes circular coordinates for nodes in a directed graph in pure Rust.
pub fn compute_circular_layout<N, E>(
    graph: &DiGraph<N, E>,
    cfg: SvgLayoutConfig,
) -> HashMap<NodeIndex, Point2D> {
    let count = graph.node_count();
    let mut positions = HashMap::with_capacity(count);
    if count == 0 {
        return positions;
    }

    let cx = cfg.width * 0.5;
    let cy = cfg.height * 0.5;
    let radius = cfg.width.min(cfg.height) * cfg.radius_ratio;

    for (idx_pos, node_idx) in graph.node_indices().enumerate() {
        let angle = if count == 1 {
            0.0
        } else {
            2.0 * PI * (idx_pos as f64) / (count as f64) - (PI * 0.5)
        };
        positions.insert(
            node_idx,
            Point2D {
                x: cx + radius * angle.cos(),
                y: cy + radius * angle.sin(),
            },
        );
    }

    positions
}

fn escape_xml(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Renders a directed traffic subgraph to a standalone SVG file in pure Rust.
pub fn write_subgraph_svg<P: AsRef<Path>>(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: SvgLayoutConfig,
    output_svg: P,
) -> Result<(), TrafficGraphError> {
    let path_ref = output_svg.as_ref();
    let pos = compute_circular_layout(graph, cfg);
    let mut svg = String::new();

    let _ = writeln!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">"##,
        w = cfg.width,
        h = cfg.height
    );
    let _ = writeln!(
        svg,
        r##"  <defs><marker id="arrow-norm" viewBox="0 0 10 10" refX="22" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M 0 1 L 10 5 L 0 9 z" fill="#64748b"/></marker><marker id="arrow-atk" viewBox="0 0 10 10" refX="22" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse"><path d="M 0 1 L 10 5 L 0 9 z" fill="#dc2626"/></marker></defs>"##
    );
    let _ = writeln!(svg, r##"  <rect width="100%" height="100%" fill="#f8fafc"/>"##);

    for edge in graph.edge_references() {
        let (Some(p1), Some(p2)) = (pos.get(&edge.source()), pos.get(&edge.target())) else {
            continue;
        };
        let w = edge.weight();
        let is_atk = w.attack_count > 0;
        let color = if is_atk { "#dc2626" } else { "#64748b" };
        let marker = if is_atk {
            "url(#arrow-atk)"
        } else {
            "url(#arrow-norm)"
        };
        let stroke_w = (1.5_f64 + (w.flow_count.min(100) as f64) * 0.03).min(4.5_f64);

        let _ = writeln!(
            svg,
            r##"  <line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{color}" stroke-width="{stroke_w:.2}" marker-end="{marker}"/>"##,
            p1.x, p1.y, p2.x, p2.y
        );

        let mx = (p1.x + p2.x) * 0.5;
        let my = (p1.y + p2.y) * 0.5 - 6.0;
        let label = format!("{} flows ({} atk)", w.flow_count, w.attack_count);
        let _ = writeln!(
            svg,
            r##"  <text x="{mx:.1}" y="{my:.1}" text-anchor="middle" font-family="sans-serif" font-size="11" fill="{color}">{}</text>"##,
            escape_xml(&label)
        );
    }

    for node_idx in graph.node_indices() {
        let Some(p) = pos.get(&node_idx) else {
            continue;
        };
        let node = &graph[node_idx];
        let fill = if node.is_destination_target {
            "#dbeafe"
        } else {
            "#ffffff"
        };
        let stroke = if node.is_destination_target {
            "#1d4ed8"
        } else {
            "#334155"
        };

        let _ = writeln!(
            svg,
            r##"  <circle cx="{:.1}" cy="{:.1}" r="14" fill="{fill}" stroke="{stroke}" stroke-width="2"/>"##,
            p.x, p.y
        );
        let _ = writeln!(
            svg,
            r##"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-family="sans-serif" font-size="12" font-weight="600" fill="#0f172a">{}</text>"##,
            p.x,
            p.y + 26.0,
            escape_xml(&node.name)
        );
    }

    let _ = writeln!(svg, "</svg>");
    fs::write(path_ref, svg).map_err(|e| TrafficGraphError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

/// Renders a bar chart of `Attack` counts per destination node (`Dst_Node`) using `plotters`.
pub fn write_attacks_by_dst_chart<P: AsRef<Path>>(
    rows: &[TrafficRow],
    output_png: P,
) -> Result<(), TrafficGraphError> {
    let path_ref = output_png.as_ref();
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();

    for row in rows {
        if row.label.trim() != "Normal" {
            let dst = row.dst_node.trim();
            if !dst.is_empty() {
                *counts.entry(dst.to_string()).or_insert(0) += 1;
            }
        }
    }

    let max_val = counts.values().copied().max().unwrap_or(1);
    let items: Vec<(String, u32)> = counts.into_iter().collect();

    let root = BitMapBackend::new(path_ref, (960, 540)).into_drawing_area();
    root.fill(&WHITE)
        .map_err(|e| TrafficGraphError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(
            "Attack Flows by Destination Node",
            ("sans-serif", 22).into_font(),
        )
        .margin(20)
        .x_label_area_size(45)
        .y_label_area_size(55)
        .build_cartesian_2d(
            0usize..items.len().max(1),
            0u32..(max_val + (max_val / 5).max(1)),
        )
        .map_err(|e| TrafficGraphError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Attack count")
        .x_label_formatter(&|idx| {
            items
                .get(*idx)
                .map(|(name, _)| name.clone())
                .unwrap_or_default()
        })
        .draw()
        .map_err(|e| TrafficGraphError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, count))| {
            Rectangle::new([(i, 0), (i + 1, *count)], RED.mix(0.75).filled())
        }))
        .map_err(|e| TrafficGraphError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| TrafficGraphError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}

/// Computes exact Brandes betweenness centrality for a directed graph (`endpoints = false`),
/// normalized by `(N - 1) * (N - 2)` when `N > 2`.
pub fn compute_exact_brandes_betweenness<N, E>(graph: &DiGraph<N, E>) -> Vec<f64> {
    let n = graph.node_count();
    let mut centrality = vec![0.0_f64; n];
    if n <= 2 {
        return centrality;
    }

    let mut stack: Vec<usize> = Vec::with_capacity(n);
    let mut predecessors: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut sigma = vec![0.0_f64; n];
    let mut dist = vec![-1_i32; n];
    let mut delta = vec![0.0_f64; n];
    let mut queue: VecDeque<usize> = VecDeque::with_capacity(n);

    for s_idx in graph.node_indices() {
        let s = s_idx.index();

        stack.clear();
        for p in &mut predecessors {
            p.clear();
        }
        sigma.fill(0.0);
        dist.fill(-1);
        delta.fill(0.0);
        queue.clear();

        sigma[s] = 1.0;
        dist[s] = 0;
        queue.push_back(s);

        while let Some(v) = queue.pop_front() {
            stack.push(v);
            let v_node = NodeIndex::new(v);
            let next_dist = dist[v] + 1;

            for w_node in graph.neighbors_directed(v_node, Direction::Outgoing) {
                let w = w_node.index();
                if dist[w] < 0 {
                    queue.push_back(w);
                    dist[w] = next_dist;
                }
                if dist[w] == next_dist {
                    sigma[w] += sigma[v];
                    predecessors[w].push(v);
                }
            }
        }

        while let Some(w) = stack.pop() {
            let coeff = (1.0 + delta[w]) / sigma[w];
            for &v in &predecessors[w] {
                delta[v] += sigma[v] * coeff;
            }
            if w != s {
                centrality[w] += delta[w];
            }
        }
    }

    let norm = ((n - 1) * (n - 2)) as f64;
    for c in &mut centrality {
        *c /= norm;
    }

    centrality
}

/// Computes comprehensive structural, centrality, and reachability analytics over the traffic graph.
pub fn analyze_traffic_graph(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    attacker_name: &str,
) -> GraphAnalysisReport {
    let node_count = graph.node_count();
    let edge_count = graph.edge_count();

    // 1. Cycle detection & Connectivity (petgraph::algo)
    let is_cyclic = is_cyclic_directed(graph);
    let wcc_count = connected_components(graph);
    let sccs = kosaraju_scc(graph);
    let scc_count = sccs.len();
    let largest_scc_size = sccs.iter().map(Vec::len).max().unwrap_or(0);

    // 2. Exact Brandes Betweenness Centrality (`endpoints = false`, normalized)
    let bc_scores = compute_exact_brandes_betweenness(graph);

    // 3. Degree & Weighted Degree Centrality (petgraph::Direction + EdgeRef)
    let mut node_metrics = Vec::with_capacity(node_count);
    let mut name_to_idx: HashMap<&str, NodeIndex> = HashMap::with_capacity(node_count);

    for idx in graph.node_indices() {
        let node = &graph[idx];
        name_to_idx.insert(node.name.as_str(), idx);

        let in_edges: Vec<_> = graph.edges_directed(idx, Direction::Incoming).collect();
        let out_edges: Vec<_> = graph.edges_directed(idx, Direction::Outgoing).collect();

        let in_degree = in_edges.len();
        let out_degree = out_edges.len();

        let in_flows: usize = in_edges.iter().map(|e| e.weight().flow_count).sum();
        let out_flows: usize = out_edges.iter().map(|e| e.weight().flow_count).sum();

        let in_attacks: usize = in_edges.iter().map(|e| e.weight().attack_count).sum();
        let out_attacks: usize = out_edges.iter().map(|e| e.weight().attack_count).sum();

        let in_bytes: f64 = in_edges.iter().map(|e| e.weight().total_bytes).sum();
        let out_bytes: f64 = out_edges.iter().map(|e| e.weight().total_bytes).sum();

        let betweenness = bc_scores.get(idx.index()).copied().unwrap_or(0.0);

        node_metrics.push(NodeCentralityMetrics {
            name: node.name.clone(),
            in_degree,
            out_degree,
            total_degree: in_degree + out_degree,
            in_flows,
            out_flows,
            in_attacks,
            out_attacks,
            in_bytes,
            out_bytes,
            betweenness,
        });
    }

    // 4. BFS Reachability & Weighted Dijkstra Shortest Paths from `attacker_name`
    let attacker_report = name_to_idx.get(attacker_name).copied().map(|start_idx| {
        let mut hops: HashMap<NodeIndex, usize> = HashMap::new();
        let mut queue: VecDeque<NodeIndex> = VecDeque::new();
        hops.insert(start_idx, 0);
        queue.push_back(start_idx);

        while let Some(nx) = queue.pop_front() {
            let current_hop = hops[&nx];
            for neighbor in graph.neighbors_directed(nx, Direction::Outgoing) {
                if !hops.contains_key(&neighbor) {
                    hops.insert(neighbor, current_hop + 1);
                    queue.push_back(neighbor);
                }
            }
        }

        let mut hop_distances: Vec<(String, usize)> = hops
            .into_iter()
            .filter(|(idx, _)| *idx != start_idx)
            .map(|(idx, d)| (graph[idx].name.clone(), d))
            .collect();
        hop_distances.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

        let costs = dijkstra(graph, start_idx, None, |edge_ref| {
            let w = edge_ref.weight();
            if w.attack_count > 0 {
                1.0 / (w.attack_count as f64)
            } else {
                1000.0 + (1.0 / (w.flow_count.max(1) as f64))
            }
        });

        let mut cheapest_weighted_paths: Vec<(String, f64)> = costs
            .into_iter()
            .filter(|(idx, _)| *idx != start_idx)
            .map(|(idx, cost)| (graph[idx].name.clone(), cost))
            .collect();
        cheapest_weighted_paths
            .sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

        AttackerReachabilityReport {
            source_node: attacker_name.to_string(),
            reachable_nodes_count: hop_distances.len(),
            hop_distances,
            cheapest_weighted_paths,
        }
    });

    GraphAnalysisReport {
        node_count,
        edge_count,
        is_cyclic,
        weakly_connected_components: wcc_count,
        strongly_connected_components: scc_count,
        largest_scc_size,
        node_metrics,
        attacker_report,
    }
}

/// Formats the graph analysis report into a structured terminal output.
pub fn render_analysis_report(report: &GraphAnalysisReport, top_n: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "=== Graph Data Science Analysis Report ===");
    let _ = writeln!(
        out,
        "Nodes: {} | Edges: {} | Cyclic: {} | WCC: {} | SCC: {} (largest SCC: {})\n",
        report.node_count,
        report.edge_count,
        report.is_cyclic,
        report.weakly_connected_components,
        report.strongly_connected_components,
        report.largest_scc_size
    );

    // Top nodes by incoming attacks
    let mut by_in_attacks = report.node_metrics.clone();
    by_in_attacks.sort_by(|a, b| {
        b.in_attacks
            .cmp(&a.in_attacks)
            .then_with(|| b.in_flows.cmp(&a.in_flows))
    });
    let _ = writeln!(out, "Top {} Targets by Incoming Attacks:", top_n);
    for m in by_in_attacks.iter().filter(|m| m.in_attacks > 0).take(top_n) {
        let _ = writeln!(
            out,
            "  {:<20} | in_attacks: {:>4} | in_flows: {:>5} | in_deg: {:>3} | in_bytes: {:.0}",
            m.name, m.in_attacks, m.in_flows, m.in_degree, m.in_bytes
        );
    }

    // Top nodes by total traffic volume (in_flows + out_flows)
    let mut by_total_flows = report.node_metrics.clone();
    by_total_flows.sort_by(|a, b| (b.in_flows + b.out_flows).cmp(&(a.in_flows + a.out_flows)));
    let _ = writeln!(out, "\nTop {} Hubs by Total Flow Volume:", top_n);
    for m in by_total_flows.iter().take(top_n) {
        let _ = writeln!(
            out,
            "  {:<20} | in_flows: {:>5} | out_flows: {:>5} | deg(in/out): {}/{} | bc: {:.6}",
            m.name, m.in_flows, m.out_flows, m.in_degree, m.out_degree, m.betweenness
        );
    }

    // Top nodes by Exact Brandes Betweenness Centrality
    let mut by_bc = report.node_metrics.clone();
    by_bc.sort_by(|a, b| {
        b.betweenness
            .total_cmp(&a.betweenness)
            .then_with(|| a.name.cmp(&b.name))
    });
    let _ = writeln!(
        out,
        "\nTop {} Bridge Nodes by Exact Betweenness Centrality (endpoints=false):",
        top_n
    );
    let bridges: Vec<_> = by_bc.iter().filter(|m| m.betweenness > 0.0).take(top_n).collect();
    if bridges.is_empty() {
        let _ = writeln!(out, "  (none — all shortest paths are single-hop)");
    } else {
        for m in bridges {
            let _ = writeln!(
                out,
                "  {:<20} | betweenness: {:.6} | in_deg: {:>3} | out_deg: {:>3}",
                m.name, m.betweenness, m.in_degree, m.out_degree
            );
        }
    }

    // Attacker reachability & Dijkstra paths
    if let Some(att) = &report.attacker_report {
        let _ = writeln!(
            out,
            "\nReachability from '{}': {} reachable nodes",
            att.source_node, att.reachable_nodes_count
        );
        for (target, hops) in att.hop_distances.iter().take(top_n) {
            let _ = writeln!(out, "  -> {:<20} | min_hops: {}", target, hops);
        }

        let _ = writeln!(
            out,
            "\nLowest-Cost Attack Paths (Dijkstra, cost = 1 / attack_count):"
        );
        for (target, cost) in att.cheapest_weighted_paths.iter().take(top_n) {
            let _ = writeln!(out, "  -> {:<20} | path_cost: {:.6}", target, cost);
        }
    }

    out
}

/// Simulates network segmentation on a cloned graph by removing directed edges
/// `(src_node -> dst_node)` matching `blocked_pairs`, then re-running GDS analysis.
pub fn simulate_segmentation(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    policy_name: &str,
    attacker_name: &str,
    blocked_pairs: &[(&str, &str)],
) -> SegmentationReport {
    let baseline_report = analyze_traffic_graph(graph, attacker_name);

    let blocked_set: HashSet<(&str, &str)> = blocked_pairs.iter().copied().collect();
    let mut sim_graph = graph.clone();

    let edges_to_remove: Vec<_> = sim_graph
        .edge_references()
        .filter_map(|e| {
            let src = &sim_graph[e.source()].name;
            let dst = &sim_graph[e.target()].name;
            if blocked_set.contains(&(src.as_str(), dst.as_str())) {
                Some((
                    e.id(),
                    RemovedEdgeSummary {
                        src_node: src.clone(),
                        dst_node: dst.clone(),
                        flow_count: e.weight().flow_count,
                        attack_count: e.weight().attack_count,
                        total_bytes: e.weight().total_bytes,
                    },
                ))
            } else {
                None
            }
        })
        .collect();

    let mut removed_edges = Vec::with_capacity(edges_to_remove.len());
    for (edge_id, summary) in edges_to_remove.into_iter().rev() {
        if sim_graph.remove_edge(edge_id).is_some() {
            removed_edges.push(summary);
        }
    }

    removed_edges.sort_by(|a, b| {
        b.attack_count
            .cmp(&a.attack_count)
            .then_with(|| a.dst_node.cmp(&b.dst_node))
    });

    let segmented_report = analyze_traffic_graph(&sim_graph, attacker_name);

    let baseline_reachable = baseline_report
        .attacker_report
        .as_ref()
        .map(|a| a.reachable_nodes_count)
        .unwrap_or(0);
    let segmented_reachable = segmented_report
        .attacker_report
        .as_ref()
        .map(|a| a.reachable_nodes_count)
        .unwrap_or(0);

    let baseline_total_attacks: usize = baseline_report
        .node_metrics
        .iter()
        .map(|m| m.in_attacks)
        .sum();
    let segmented_total_attacks: usize = segmented_report
        .node_metrics
        .iter()
        .map(|m| m.in_attacks)
        .sum();

    SegmentationReport {
        policy_name: policy_name.to_string(),
        attacker_name: attacker_name.to_string(),
        removed_edges,
        baseline_reachable,
        segmented_reachable,
        baseline_total_attacks,
        segmented_total_attacks,
        baseline_report,
        segmented_report,
    }
}

/// Formats a before/after What-If segmentation simulation report for terminal display.
pub fn render_segmentation_report(sim: &SegmentationReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "=== What-If Segmentation Simulation: {} ===", sim.policy_name);
    let _ = writeln!(
        out,
        "Attacker '{}' reachability: {} -> {} nodes | Incoming attacks: {} -> {} | Removed edges: {}",
        sim.attacker_name,
        sim.baseline_reachable,
        sim.segmented_reachable,
        sim.baseline_total_attacks,
        sim.segmented_total_attacks,
        sim.removed_edges.len()
    );

    if !sim.removed_edges.is_empty() {
        let _ = writeln!(out, "\nBlocked / Removed Edges:");
        for edge in &sim.removed_edges {
            let _ = writeln!(
                out,
                "  X {:<14} -> {:<18} | removed_attacks: {:>3} | removed_flows: {:>4} | bytes: {:.0}",
                edge.src_node,
                edge.dst_node,
                edge.attack_count,
                edge.flow_count,
                edge.total_bytes
            );
        }
    }

    let base_map: HashMap<&str, &NodeCentralityMetrics> = sim
        .baseline_report
        .node_metrics
        .iter()
        .map(|m| (m.name.as_str(), m))
        .collect();
    let seg_map: HashMap<&str, &NodeCentralityMetrics> = sim
        .segmented_report
        .node_metrics
        .iter()
        .map(|m| (m.name.as_str(), m))
        .collect();

    let mut affected_names: Vec<&str> = base_map
        .keys()
        .copied()
        .filter(|name| {
            let b = base_map[name];
            let s = seg_map[name];
            b.in_attacks != s.in_attacks || b.in_degree != s.in_degree || b.in_flows != s.in_flows
        })
        .collect();
    affected_names.sort_by(|a, b| {
        let atk_a = base_map[a].in_attacks;
        let atk_b = base_map[b].in_attacks;
        atk_b.cmp(&atk_a).then_with(|| a.cmp(b))
    });

    if !affected_names.is_empty() {
        let _ = writeln!(out, "\nPer-Node Impact (Baseline -> Segmented):");
        for name in affected_names {
            let b = base_map[name];
            let s = seg_map[name];
            let _ = writeln!(
                out,
                "  {:<20} | attacks: {:>3} -> {:>3} | in_deg: {:>3} -> {:>3} | in_flows: {:>5} -> {:>5}",
                name, b.in_attacks, s.in_attacks, b.in_degree, s.in_degree, b.in_flows, s.in_flows
            );
        }
    }

    if let Some(att) = &sim.segmented_report.attacker_report {
        let _ = writeln!(
            out,
            "\nRemaining Reachable Targets from '{}': {}",
            att.source_node, att.reachable_nodes_count
        );
        for (target, hops) in &att.hop_distances {
            let _ = writeln!(out, "  -> {:<20} | min_hops: {}", target, hops);
        }
    }

    out
}

/// Renders a standalone SVG comparison card for a What-If segmentation simulation.
pub fn write_segmentation_report_svg<P: AsRef<Path>>(
    sim: &SegmentationReport,
    output_svg: P,
) -> Result<(), TrafficGraphError> {
    let path_ref = output_svg.as_ref();
    let width = 1280.0_f64;
    let height = 560.0_f64;
    let mut svg = String::new();

    let _ = writeln!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}">"##
    );
    let _ = writeln!(svg, r##"  <rect width="100%" height="100%" fill="#f8fafc"/>"##);

    let _ = writeln!(
        svg,
        r##"  <rect x="24" y="20" width="1232" height="84" rx="10" fill="#1e293b"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <text x="44" y="54" font-family="sans-serif" font-size="22" font-weight="700" fill="#f8fafc">What-If Segmentation Simulation — {}</text>"##,
        escape_xml(&sim.policy_name)
    );
    let kpi = format!(
        "Reachable from '{}': {} -> {}   |   Total Attacks: {} -> {}   |   Removed Edges: {}",
        sim.attacker_name,
        sim.baseline_reachable,
        sim.segmented_reachable,
        sim.baseline_total_attacks,
        sim.segmented_total_attacks,
        sim.removed_edges.len()
    );
    let _ = writeln!(
        svg,
        r##"  <text x="44" y="84" font-family="monospace" font-size="14" fill="#cbd5e1">{}</text>"##,
        escape_xml(&kpi)
    );

    // Left panel: Removed direct attack paths
    let _ = writeln!(
        svg,
        r##"  <rect x="24" y="124" width="600" height="412" rx="8" fill="#ffffff" stroke="#cbd5e1"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <text x="44" y="156" font-family="sans-serif" font-size="16" font-weight="700" fill="#0f172a">1. Removed Edges</text>"##
    );
    for (i, edge) in sim.removed_edges.iter().take(10).enumerate() {
        let y = 188.0 + (i as f64) * 32.0;
        let _ = writeln!(
            svg,
            r##"  <text x="44" y="{:.1}" font-family="monospace" font-size="13" fill="#b91c1c">X {} -&gt; {} ({} atk, {} flows)</text>"##,
            y,
            escape_xml(&edge.src_node),
            escape_xml(&edge.dst_node),
            edge.attack_count,
            edge.flow_count
        );
    }

    // Right panel: Remaining attacker reachability
    let _ = writeln!(
        svg,
        r##"  <rect x="644" y="124" width="612" height="412" rx="8" fill="#ffffff" stroke="#cbd5e1"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <text x="664" y="156" font-family="sans-serif" font-size="16" font-weight="700" fill="#0f172a">2. Post-Segmentation Attacker Reachability</text>"##
    );
    if let Some(att) = &sim.segmented_report.attacker_report {
        if att.hop_distances.is_empty() {
            let _ = writeln!(
                svg,
                r##"  <text x="664" y="192" font-family="sans-serif" font-size="14" fill="#15803d">No reachable targets remaining from '{}'.</text>"##,
                escape_xml(&att.source_node)
            );
        } else {
            for (i, (target, hops)) in att.hop_distances.iter().take(10).enumerate() {
                let y = 188.0 + (i as f64) * 32.0;
                let _ = writeln!(
                    svg,
                    r##"  <text x="664" y="{:.1}" font-family="monospace" font-size="13" fill="#0f172a">-&gt; {:<20} | min_hops: {}</text>"##,
                    y,
                    escape_xml(target),
                    hops
                );
            }
        }
    }

    let _ = writeln!(svg, "</svg>");
    fs::write(path_ref, svg).map_err(|e| TrafficGraphError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

/// Renders a standalone SVG dashboard summarizing the Graph Data Science analysis report.
pub fn write_analysis_report_svg<P: AsRef<Path>>(
    report: &GraphAnalysisReport,
    output_svg: P,
) -> Result<(), TrafficGraphError> {
    let path_ref = output_svg.as_ref();
    let width = 1280.0_f64;
    let height = 760.0_f64;
    let mut svg = String::new();

    let _ = writeln!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}">"##
    );
    let _ = writeln!(svg, r##"  <rect width="100%" height="100%" fill="#f8fafc"/>"##);

    // Header banner
    let _ = writeln!(
        svg,
        r##"  <rect x="24" y="20" width="1232" height="84" rx="10" fill="#0f172a"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <text x="44" y="54" font-family="sans-serif" font-size="22" font-weight="700" fill="#f8fafc">Enterprise Network Traffic — Graph Data Science Report</text>"##
    );
    let summary_line = format!(
        "Nodes: {}   |   Edges: {}   |   Cyclic: {}   |   WCC: {}   |   SCC: {} (largest: {})",
        report.node_count,
        report.edge_count,
        report.is_cyclic,
        report.weakly_connected_components,
        report.strongly_connected_components,
        report.largest_scc_size
    );
    let _ = writeln!(
        svg,
        r##"  <text x="44" y="84" font-family="monospace" font-size="14" fill="#cbd5e1">{}</text>"##,
        escape_xml(&summary_line)
    );

    // Panel 1: Top Attack Targets (left)
    let _ = writeln!(
        svg,
        r##"  <rect x="24" y="124" width="600" height="300" rx="8" fill="#ffffff" stroke="#cbd5e1"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <text x="44" y="154" font-family="sans-serif" font-size="16" font-weight="700" fill="#0f172a">1. Top Targets by Incoming Attacks</text>"##
    );

    let mut by_attacks = report.node_metrics.clone();
    by_attacks.sort_by(|a, b| {
        b.in_attacks
            .cmp(&a.in_attacks)
            .then_with(|| b.in_flows.cmp(&a.in_flows))
    });
    let attack_targets: Vec<_> = by_attacks
        .into_iter()
        .filter(|m| m.in_attacks > 0)
        .take(7)
        .collect();
    let max_atk = attack_targets
        .iter()
        .map(|m| m.in_attacks)
        .max()
        .unwrap_or(1)
        .max(1) as f64;

    for (i, m) in attack_targets.iter().enumerate() {
        let y = 180.0 + (i as f64) * 32.0;
        let bar_w = (m.in_attacks as f64 / max_atk) * 260.0;
        let _ = writeln!(
            svg,
            r##"  <text x="44" y="{:.1}" font-family="sans-serif" font-size="13" fill="#1e293b">{}</text>"##,
            y + 14.0,
            escape_xml(&m.name)
        );
        let _ = writeln!(
            svg,
            r##"  <rect x="210" y="{:.1}" width="{:.1}" height="18" rx="3" fill="#dc2626" opacity="0.85"/>"##,
            y,
            bar_w.max(2.0)
        );
        let _ = writeln!(
            svg,
            r##"  <text x="{:.1}" y="{:.1}" font-family="monospace" font-size="12" fill="#0f172a">{} atk ({:.1} MB)</text>"##,
            218.0 + bar_w,
            y + 14.0,
            m.in_attacks,
            m.in_bytes / 1_000_000.0
        );
    }

    // Panel 2: Exact Brandes Betweenness Centrality Bridges (right)
    let _ = writeln!(
        svg,
        r##"  <rect x="644" y="124" width="612" height="300" rx="8" fill="#ffffff" stroke="#cbd5e1"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <text x="664" y="154" font-family="sans-serif" font-size="16" font-weight="700" fill="#0f172a">2. Exact Bridge Nodes (Brandes BC, endpoints=false)</text>"##
    );

    let mut by_bc = report.node_metrics.clone();
    by_bc.sort_by(|a, b| {
        b.betweenness
            .total_cmp(&a.betweenness)
            .then_with(|| a.name.cmp(&b.name))
    });
    let bridges: Vec<_> = by_bc
        .into_iter()
        .filter(|m| m.betweenness > 0.0)
        .take(7)
        .collect();
    let max_bc = bridges
        .iter()
        .map(|m| m.betweenness)
        .fold(0.0_f64, f64::max)
        .max(1e-9);

    if bridges.is_empty() {
        let _ = writeln!(
            svg,
            r##"  <text x="664" y="195" font-family="sans-serif" font-size="13" fill="#64748b">No intermediate bridge nodes (all paths are 1-hop).</text>"##
        );
    } else {
        for (i, m) in bridges.iter().enumerate() {
            let y = 180.0 + (i as f64) * 32.0;
            let bar_w = (m.betweenness / max_bc) * 230.0;
            let _ = writeln!(
                svg,
                r##"  <text x="664" y="{:.1}" font-family="sans-serif" font-size="13" fill="#1e293b">{}</text>"##,
                y + 14.0,
                escape_xml(&m.name)
            );
            let _ = writeln!(
                svg,
                r##"  <rect x="835" y="{:.1}" width="{:.1}" height="18" rx="3" fill="#2563eb" opacity="0.85"/>"##,
                y,
                bar_w.max(2.0)
            );
            let _ = writeln!(
                svg,
                r##"  <text x="{:.1}" y="{:.1}" font-family="monospace" font-size="12" fill="#0f172a">{:.6} (in:{}/out:{})</text>"##,
                843.0 + bar_w,
                y + 14.0,
                m.betweenness,
                m.in_degree,
                m.out_degree
            );
        }
    }

    // Panel 3: Top Traffic Hubs (bottom-left)
    let _ = writeln!(
        svg,
        r##"  <rect x="24" y="444" width="600" height="292" rx="8" fill="#ffffff" stroke="#cbd5e1"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <text x="44" y="474" font-family="sans-serif" font-size="16" font-weight="700" fill="#0f172a">3. Top Hubs by Total Flow Volume</text>"##
    );

    let mut by_flows = report.node_metrics.clone();
    by_flows.sort_by(|a, b| (b.in_flows + b.out_flows).cmp(&(a.in_flows + a.out_flows)));
    let top_hubs: Vec<_> = by_flows.into_iter().take(7).collect();
    let max_flows = top_hubs
        .iter()
        .map(|m| m.in_flows + m.out_flows)
        .max()
        .unwrap_or(1)
        .max(1) as f64;

    for (i, m) in top_hubs.iter().enumerate() {
        let total = m.in_flows + m.out_flows;
        let y = 498.0 + (i as f64) * 31.0;
        let bar_w = (total as f64 / max_flows) * 240.0;
        let _ = writeln!(
            svg,
            r##"  <text x="44" y="{:.1}" font-family="sans-serif" font-size="13" fill="#1e293b">{}</text>"##,
            y + 14.0,
            escape_xml(&m.name)
        );
        let _ = writeln!(
            svg,
            r##"  <rect x="210" y="{:.1}" width="{:.1}" height="18" rx="3" fill="#0d9488" opacity="0.85"/>"##,
            y,
            bar_w.max(2.0)
        );
        let _ = writeln!(
            svg,
            r##"  <text x="{:.1}" y="{:.1}" font-family="monospace" font-size="12" fill="#0f172a">{} flows (in:{}/out:{})</text>"##,
            218.0 + bar_w,
            y + 14.0,
            total,
            m.in_flows,
            m.out_flows
        );
    }

    // Panel 4: Attacker Reachability & Dijkstra Cost (bottom-right)
    let _ = writeln!(
        svg,
        r##"  <rect x="644" y="444" width="612" height="292" rx="8" fill="#ffffff" stroke="#cbd5e1"/>"##
    );
    if let Some(att) = &report.attacker_report {
        let _ = writeln!(
            svg,
            r##"  <text x="664" y="474" font-family="sans-serif" font-size="16" font-weight="700" fill="#0f172a">4. Attacker Reachability &amp; Dijkstra Cost ('{}')</text>"##,
            escape_xml(&att.source_node)
        );
        let hop_map: HashMap<&str, usize> = att
            .hop_distances
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .collect();

        for (i, (target, cost)) in att.cheapest_weighted_paths.iter().take(7).enumerate() {
            let y = 504.0 + (i as f64) * 31.0;
            let hops = hop_map.get(target.as_str()).copied().unwrap_or(0);
            let _ = writeln!(
                svg,
                r##"  <text x="664" y="{:.1}" font-family="monospace" font-size="13" fill="#1e293b">-&gt; {:<19} | hops: {} | cost: {:.6}</text>"##,
                y,
                escape_xml(target),
                hops,
                cost
            );
        }
    } else {
        let _ = writeln!(
            svg,
            r##"  <text x="664" y="474" font-family="sans-serif" font-size="16" font-weight="700" fill="#0f172a">4. Attacker Reachability</text>"##
        );
        let _ = writeln!(
            svg,
            r##"  <text x="664" y="508" font-family="sans-serif" font-size="13" fill="#64748b">Attacker source node not found in graph.</text>"##
        );
    }

    let _ = writeln!(svg, "</svg>");
    fs::write(path_ref, svg).map_err(|e| TrafficGraphError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}