use csv::ReaderBuilder;
use petgraph::Direction;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use thiserror::Error;
use petgraph::dot::{Config, Dot};
use plotters::prelude::*;

#[derive(Debug, Error)]
pub enum CommunityError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("invalid LPA config: max_iterations must be >= 1")]
    InvalidConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct TrafficRow {
    #[serde(rename = "Src_Node")]
    pub src_node: String,
    #[serde(rename = "Dst_Node")]
    pub dst_node: String,
    #[serde(rename = "Fwd_Bytes")]
    pub fwd_bytes: Option<f64>,
    #[serde(rename = "Bwd_Bytes")]
    pub bwd_bytes: Option<f64>,
    #[serde(rename = "Label")]
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkNode {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlowEdge {
    pub flow_count: usize,
    pub attack_count: usize,
    pub total_bytes: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommunityWeightBy {
    FlowCount,
    AttackCount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LabelPropagationConfig {
    pub max_iterations: usize,
    pub weight_by: CommunityWeightBy,
    /// If `true`, it also takes into account incoming edges (in a directed graph it helps
    /// connect sources and destinations with a shared communication pattern).
    pub treat_undirected_for_propagation: bool,
}

impl Default for LabelPropagationConfig {
    fn default() -> Self {
        Self {
            max_iterations: 25,
            weight_by: CommunityWeightBy::FlowCount,
            treat_undirected_for_propagation: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CommunitySummary {
    pub community_id: usize,
    pub members: Vec<String>,
    pub internal_flows: usize,
    pub crossing_flows: usize,
    pub internal_attacks: usize,
    pub crossing_attacks: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CommunityDetectionReport {
    pub weight_by: CommunityWeightBy,
    pub iterations_run: usize,
    pub converged: bool,
    pub modularity: f64,
    pub node_to_community: BTreeMap<String, usize>,
    pub communities: Vec<CommunitySummary>,
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, CommunityError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| CommunityError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| CommunityError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;
        rows.push(row);
    }
    Ok(rows)
}

pub fn build_traffic_graph(rows: &[TrafficRow]) -> DiGraph<NetworkNode, FlowEdge> {
    let mut names = BTreeSet::new();
    for r in rows {
        let s = r.src_node.trim();
        let d = r.dst_node.trim();
        if !s.is_empty() {
            names.insert(s.to_string());
        }
        if !d.is_empty() {
            names.insert(d.to_string());
        }
    }

    let mut graph = DiGraph::new();
    let mut idx_map = BTreeMap::new();
    for name in names {
        let idx = graph.add_node(NetworkNode { name: name.clone() });
        idx_map.insert(name, idx);
    }

    #[derive(Default)]
    struct Acc {
        flows: usize,
        attacks: usize,
        bytes: f64,
    }

    let mut edges: BTreeMap<(NodeIndex, NodeIndex), Acc> = BTreeMap::new();
    for r in rows {
        let s = r.src_node.trim();
        let d = r.dst_node.trim();
        if s.is_empty() || d.is_empty() {
            continue;
        }
        let u = idx_map[s];
        let v = idx_map[d];
        let entry = edges.entry((u, v)).or_default();
        entry.flows += 1;
        if r.label.trim() != "Normal" {
            entry.attacks += 1;
        }
        entry.bytes += r.fwd_bytes.unwrap_or(0.0) + r.bwd_bytes.unwrap_or(0.0);
    }

    for ((u, v), acc) in edges {
        graph.add_edge(
            u,
            v,
            FlowEdge {
                flow_count: acc.flows,
                attack_count: acc.attacks,
                total_bytes: acc.bytes,
            },
        );
    }

    graph
}

fn edge_weight(w: &FlowEdge, by: CommunityWeightBy) -> f64 {
    match by {
        CommunityWeightBy::FlowCount => w.flow_count as f64,
        CommunityWeightBy::AttackCount => w.attack_count as f64,
    }
}

pub fn compute_directed_modularity(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    labels: &BTreeMap<NodeIndex, usize>,
    by: CommunityWeightBy,
) -> f64 {
    let m: f64 = graph
        .edge_references()
        .map(|e| edge_weight(e.weight(), by))
        .sum();
    if m <= 0.0 {
        return 0.0;
    }

    let mut k_out: BTreeMap<NodeIndex, f64> = BTreeMap::new();
    let mut k_in: BTreeMap<NodeIndex, f64> = BTreeMap::new();
    for n in graph.node_indices() {
        k_out.insert(n, 0.0);
        k_in.insert(n, 0.0);
    }

    for e in graph.edge_references() {
        let w = edge_weight(e.weight(), by);
        *k_out.entry(e.source()).or_insert(0.0) += w;
        *k_in.entry(e.target()).or_insert(0.0) += w;
    }

    let mut q = 0.0;
    for e in graph.edge_references() {
        let u = e.source();
        let v = e.target();
        if labels.get(&u) == labels.get(&v) {
            let a_uv = edge_weight(e.weight(), by);
            q += a_uv - (k_out[&u] * k_in[&v]) / m;
        }
    }

    q / m
}

pub fn detect_communities_lpa(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: LabelPropagationConfig,
) -> Result<CommunityDetectionReport, CommunityError> {
    if cfg.max_iterations == 0 {
        return Err(CommunityError::InvalidConfig);
    }

    let mut ordered_nodes: Vec<NodeIndex> = graph.node_indices().collect();
    ordered_nodes.sort_by(|a, b| graph[*a].name.cmp(&graph[*b].name));

    let mut labels: BTreeMap<NodeIndex, usize> = BTreeMap::new();
    for (i, &n) in ordered_nodes.iter().enumerate() {
        labels.insert(n, i);
    }

    let mut iterations_run = 0;
    let mut converged = false;

    for iter in 1..=cfg.max_iterations {
        iterations_run = iter;
        let mut changed = false;

        for &u in &ordered_nodes {
            let mut score_by_label: BTreeMap<usize, f64> = BTreeMap::new();

            for e in graph.edges_directed(u, Direction::Outgoing) {
                let w = edge_weight(e.weight(), cfg.weight_by);
                if w > 0.0 {
                    let lbl = labels[&e.target()];
                    *score_by_label.entry(lbl).or_insert(0.0) += w;
                }
            }

            if cfg.treat_undirected_for_propagation {
                for e in graph.edges_directed(u, Direction::Incoming) {
                    let w = edge_weight(e.weight(), cfg.weight_by);
                    if w > 0.0 {
                        let lbl = labels[&e.source()];
                        *score_by_label.entry(lbl).or_insert(0.0) += w;
                    }
                }
            }

            if let Some((&best_lbl, _)) = score_by_label.iter().max_by(|(l1, s1), (l2, s2)| {
                s1.total_cmp(s2).then_with(|| l2.cmp(l1))
            }) {
                let current = labels[&u];
                if best_lbl != current {
                    labels.insert(u, best_lbl);
                    changed = true;
                }
            }
        }

        if !changed {
            converged = true;
            break;
        }
    }

    let mut grouped: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for &n in &ordered_nodes {
        grouped
            .entry(labels[&n])
            .or_default()
            .push(graph[n].name.clone());
    }

    let mut raw_groups: Vec<(usize, Vec<String>)> = grouped.into_iter().collect();
    raw_groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.1[0].cmp(&b.1[0])));

    let mut raw_to_compact: BTreeMap<usize, usize> = BTreeMap::new();
    for (compact_id, (raw_id, _)) in raw_groups.iter().enumerate() {
        raw_to_compact.insert(*raw_id, compact_id);
    }

    let mut compact_labels: BTreeMap<NodeIndex, usize> = BTreeMap::new();
    let mut node_to_community: BTreeMap<String, usize> = BTreeMap::new();
    for &n in &ordered_nodes {
        let cid = raw_to_compact[&labels[&n]];
        compact_labels.insert(n, cid);
        node_to_community.insert(graph[n].name.clone(), cid);
    }

    let mut internal_flows = BTreeMap::<usize, usize>::new();
    let mut crossing_flows = BTreeMap::<usize, usize>::new();
    let mut internal_attacks = BTreeMap::<usize, usize>::new();
    let mut crossing_attacks = BTreeMap::<usize, usize>::new();

    for e in graph.edge_references() {
        let cu = compact_labels[&e.source()];
        let cv = compact_labels[&e.target()];
        let w = e.weight();
        if cu == cv {
            *internal_flows.entry(cu).or_insert(0) += w.flow_count;
            *internal_attacks.entry(cu).or_insert(0) += w.attack_count;
        } else {
            *crossing_flows.entry(cu).or_insert(0) += w.flow_count;
            *crossing_flows.entry(cv).or_insert(0) += w.flow_count;
            *crossing_attacks.entry(cu).or_insert(0) += w.attack_count;
            *crossing_attacks.entry(cv).or_insert(0) += w.attack_count;
        }
    }

    let communities: Vec<CommunitySummary> = raw_groups
        .into_iter()
        .enumerate()
        .map(|(cid, (_, mut members))| {
            members.sort();
            CommunitySummary {
                community_id: cid,
                members,
                internal_flows: internal_flows.get(&cid).copied().unwrap_or(0),
                crossing_flows: crossing_flows.get(&cid).copied().unwrap_or(0),
                internal_attacks: internal_attacks.get(&cid).copied().unwrap_or(0),
                crossing_attacks: crossing_attacks.get(&cid).copied().unwrap_or(0),
            }
        })
        .collect();

    let modularity = compute_directed_modularity(graph, &compact_labels, cfg.weight_by);

    Ok(CommunityDetectionReport {
        weight_by: cfg.weight_by,
        iterations_run,
        converged,
        modularity,
        node_to_community,
        communities,
    })
}

pub fn render_community_report(report: &CommunityDetectionReport, top_communities: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Community Detection (LPA) | weight: {:?} ===",
        report.weight_by
    );
    let _ = writeln!(
        out,
        "Iterations: {} | Converged: {} | Modularity Q: {:.6} | Communities: {}",
        report.iterations_run,
        report.converged,
        report.modularity,
        report.communities.len()
    );

    for c in report.communities.iter().take(top_communities) {
        let preview: Vec<&str> = c.members.iter().take(6).map(String::as_str).collect();
        let suffix = if c.members.len() > 6 {
            format!(" ... (+{})", c.members.len() - 6)
        } else {
            String::new()
        };
        let _ = writeln!(
            out,
            "\n  [Community {}] size={} | int_flows={} | cross_flows={} | int_atk={} | cross_atk={}",
            c.community_id,
            c.members.len(),
            c.internal_flows,
            c.crossing_flows,
            c.internal_attacks,
            c.crossing_attacks
        );
        let _ = writeln!(out, "    members: [{}]{}", preview.join(", "), suffix);
    }

    out
}

pub fn write_community_report_file<P: AsRef<Path>>(
    report: &CommunityDetectionReport,
    path: P,
) -> Result<(), CommunityError> {
    let path_ref = path.as_ref();
    let content = render_community_report(report, 20);
    fs::write(path_ref, content).map_err(|e| CommunityError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

fn escape_xml(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Exports the graph to Graphviz DOT format, with node colors based on the assigned community.
pub fn render_community_dot(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    report: &CommunityDetectionReport,
) -> String {
    const PALETTE: [&str; 8] = [
        "#dbeafe", "#fee2e2", "#dcfce7", "#fef3c7", "#f3e8ff", "#e0f2fe", "#fce7f3", "#f1f5f9",
    ];

    let edge_attr =
        |_g: &DiGraph<NetworkNode, FlowEdge>, edge_ref: petgraph::graph::EdgeReference<'_, FlowEdge>| {
            let w = edge_ref.weight();
            let color = if w.attack_count > 0 { "red" } else { "gray40" };
            format!(
                r#"label="flows={} (atk={})" color="{}" penwidth={}"#,
                w.flow_count,
                w.attack_count,
                color,
                if w.attack_count > 0 { 2.0 } else { 1.0 }
            )
        };

    let node_attr =
        |_g: &DiGraph<NetworkNode, FlowEdge>, (_idx, node): (NodeIndex, &NetworkNode)| {
            let cid = report
                .node_to_community
                .get(&node.name)
                .copied()
                .unwrap_or(0);
            let fill = PALETTE[cid % PALETTE.len()];
            format!(
                r#"label="{} (C{})" style="filled" fillcolor="{}""#,
                node.name, cid, fill
            )
        };

    let dot = Dot::with_attr_getters(
        graph,
        &[Config::EdgeNoLabel, Config::NodeNoLabel],
        &edge_attr,
        &node_attr,
    );
    format!("{:?}", dot)
}

pub fn write_community_dot_file<P: AsRef<Path>>(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    report: &CommunityDetectionReport,
    path: P,
) -> Result<(), CommunityError> {
    let path_ref = path.as_ref();
    let dot = render_community_dot(graph, report);
    fs::write(path_ref, dot).map_err(|e| CommunityError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

/// Renders a separate SVG dashboard for community detection (LPA) results.
pub fn write_community_report_svg<P: AsRef<Path>>(
    report: &CommunityDetectionReport,
    output_svg: P,
) -> Result<(), CommunityError> {
    let path_ref = output_svg.as_ref();
    let width = 1280.0_f64;
    let height = 620.0_f64;
    let mut svg = String::new();

    let _ = writeln!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}">"##
    );
    let _ = writeln!(svg, r##"  <rect width="100%" height="100%" fill="#f8fafc"/>"##);

    // Header
    let _ = writeln!(
        svg,
        r##"  <rect x="24" y="20" width="1232" height="84" rx="10" fill="#0f172a"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <text x="44" y="54" font-family="sans-serif" font-size="22" font-weight="700" fill="#f8fafc">Community Detection (LPA) — {:?}</text>"##,
        report.weight_by
    );
    let summary = format!(
        "Communities: {}   |   Modularity Q: {:.6}   |   Iterations: {}   |   Converged: {}",
        report.communities.len(),
        report.modularity,
        report.iterations_run,
        report.converged
    );
    let _ = writeln!(
        svg,
        r##"  <text x="44" y="84" font-family="monospace" font-size="14" fill="#cbd5e1">{}</text>"##,
        escape_xml(&summary)
    );

    // Left panel: community size (number of nodes)
    let _ = writeln!(
        svg,
        r##"  <rect x="24" y="124" width="600" height="472" rx="8" fill="#ffffff" stroke="#cbd5e1"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <text x="44" y="156" font-family="sans-serif" font-size="16" font-weight="700" fill="#0f172a">1. Top Communities by Member Count</text>"##
    );

    let top_comms: Vec<_> = report.communities.iter().take(10).collect();
    let max_size = top_comms
        .iter()
        .map(|c| c.members.len())
        .max()
        .unwrap_or(1)
        .max(1) as f64;

    for (i, c) in top_comms.iter().enumerate() {
        let y = 182.0 + (i as f64) * 38.0;
        let bar_w = (c.members.len() as f64 / max_size) * 260.0;
        let _ = writeln!(
            svg,
            r##"  <text x="44" y="{:.1}" font-family="monospace" font-size="13" fill="#0f172a">C{:<2}</text>"##,
            y + 14.0,
            c.community_id
        );
        let _ = writeln!(
            svg,
            r##"  <rect x="92" y="{:.1}" width="{:.1}" height="20" rx="3" fill="#2563eb" opacity="0.85"/>"##,
            y,
            bar_w.max(2.0)
        );
        let _ = writeln!(
            svg,
            r##"  <text x="{:.1}" y="{:.1}" font-family="monospace" font-size="12" fill="#1e293b">{} nodes (atk int/cross: {}/{})</text>"##,
            100.0 + bar_w,
            y + 14.0,
            c.members.len(),
            c.internal_attacks,
            c.crossing_attacks
        );
    }

    // Right panel: members and flows of the main communities
    let _ = writeln!(
        svg,
        r##"  <rect x="644" y="124" width="612" height="472" rx="8" fill="#ffffff" stroke="#cbd5e1"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <text x="664" y="156" font-family="sans-serif" font-size="16" font-weight="700" fill="#0f172a">2. Community Flow &amp; Attack Breakdown</text>"##
    );

    for (i, c) in top_comms.iter().enumerate() {
        let y = 184.0 + (i as f64) * 38.0;
        let sample: String = c
            .members
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let line = format!(
            "C{:<2} | int_f:{:<6} cross_f:{:<6} | [{}]",
            c.community_id, c.internal_flows, c.crossing_flows, sample
        );
        let _ = writeln!(
            svg,
            r##"  <text x="664" y="{:.1}" font-family="monospace" font-size="12" fill="#0f172a">{}</text>"##,
            y + 14.0,
            escape_xml(&line)
        );
    }

    let _ = writeln!(svg, "</svg>");
    fs::write(path_ref, svg).map_err(|e| CommunityError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

/// Renders a PNG bar chart of the number of members in top communities using `plotters`.m
pub fn write_community_sizes_chart<P: AsRef<Path>>(
    report: &CommunityDetectionReport,
    top_n: usize,
    output_png: P,
) -> Result<(), CommunityError> {
    let path_ref = output_png.as_ref();
    let items: Vec<(String, u32)> = report
        .communities
        .iter()
        .take(top_n)
        .map(|c| (format!("C{}", c.community_id), c.members.len() as u32))
        .collect();

    let max_val = items.iter().map(|(_, v)| *v).max().unwrap_or(1).max(1);
    let root = BitMapBackend::new(path_ref, (960, 540)).into_drawing_area();
    root.fill(&WHITE)
        .map_err(|e| CommunityError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(
            &format!("Top {} LPA Communities ({:?})", items.len(), report.weight_by),
            ("sans-serif", 22).into_font(),
        )
        .margin(20)
        .x_label_area_size(45)
        .y_label_area_size(60)
        .build_cartesian_2d(
            0usize..items.len().max(1),
            0u32..(max_val + (max_val / 5).max(1)),
        )
        .map_err(|e| CommunityError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Node count")
        .x_label_formatter(&|idx| {
            items
                .get(*idx)
                .map(|(name, _)| name.clone())
                .unwrap_or_default()
        })
        .draw()
        .map_err(|e| CommunityError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, count))| {
            Rectangle::new([(i, 0), (i + 1, *count)], BLUE.mix(0.75).filled())
        }))
        .map_err(|e| CommunityError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| CommunityError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}