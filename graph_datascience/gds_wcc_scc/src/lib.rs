use csv::ReaderBuilder;
use petgraph::Direction;
use petgraph::algo::tarjan_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use plotters::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ComponentError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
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
pub enum ComponentMode {
    Wcc,
    Scc,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentSummary {
    pub rank: usize,
    pub component_id: usize,
    pub size: usize,
    pub internal_flows: usize,
    pub internal_attacks: usize,
    pub has_cycle: bool,
    pub sample_members: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentReport {
    pub mode: ComponentMode,
    pub node_count: usize,
    pub component_count: usize,
    pub largest_component_size: usize,
    pub singleton_count: usize,
    pub cyclic_component_count: usize,
    pub components: Vec<ComponentSummary>,
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, ComponentError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| ComponentError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| ComponentError::CsvRead {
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

fn summarize_groups(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    mode: ComponentMode,
    mut raw_groups: Vec<Vec<NodeIndex>>,
) -> ComponentReport {
    let n = graph.node_count();
    for grp in &mut raw_groups {
        grp.sort_by_key(|idx| graph[*idx].name.clone());
    }
    raw_groups.sort_by(|a, b| {
        b.len()
            .cmp(&a.len())
            .then_with(|| graph[a[0]].name.cmp(&graph[b[0]].name))
    });

    let largest_component_size = raw_groups.first().map(|g| g.len()).unwrap_or(0);
    let singleton_count = raw_groups.iter().filter(|g| g.len() == 1).count();

    let mut summaries = Vec::with_capacity(raw_groups.len());
    let mut cyclic_component_count = 0usize;

    for (rank_idx, members) in raw_groups.iter().enumerate() {
        let member_set: BTreeSet<usize> = members.iter().map(|idx| idx.index()).collect();
        let mut internal_flows = 0usize;
        let mut internal_attacks = 0usize;
        let mut has_cycle = false;

        for &u in members {
            for e in graph.edges_directed(u, Direction::Outgoing) {
                let v = e.target().index();
                if member_set.contains(&v) {
                    internal_flows += e.weight().flow_count;
                    internal_attacks += e.weight().attack_count;
                    if u.index() == v {
                        has_cycle = true;
                    }
                }
            }
        }

        if members.len() > 1 {
            has_cycle = true;
        }
        if has_cycle {
            cyclic_component_count += 1;
        }

        let sample_members: Vec<String> = members
            .iter()
            .take(5)
            .map(|idx| graph[*idx].name.clone())
            .collect();

        summaries.push(ComponentSummary {
            rank: rank_idx + 1,
            component_id: rank_idx,
            size: members.len(),
            internal_flows,
            internal_attacks,
            has_cycle,
            sample_members,
        });
    }

    ComponentReport {
        mode,
        node_count: n,
        component_count: summaries.len(),
        largest_component_size,
        singleton_count,
        cyclic_component_count,
        components: summaries,
    }
}

pub fn compute_wcc(graph: &DiGraph<NetworkNode, FlowEdge>) -> ComponentReport {
    let n = graph.node_count();
    let mut adj: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];

    for u in graph.node_indices() {
        let ui = u.index();
        for e in graph.edges_directed(u, Direction::Outgoing) {
            let vi = e.target().index();
            adj[ui].insert(vi);
            adj[vi].insert(ui);
        }
    }

    let mut visited = vec![false; n];
    let mut groups = Vec::new();

    for start in 0..n {
        if visited[start] {
            continue;
        }
        let mut queue = VecDeque::new();
        let mut comp = Vec::new();
        visited[start] = true;
        queue.push_back(start);

        while let Some(u) = queue.pop_front() {
            comp.push(NodeIndex::new(u));
            for &nb in &adj[u] {
                if !visited[nb] {
                    visited[nb] = true;
                    queue.push_back(nb);
                }
            }
        }
        groups.push(comp);
    }

    summarize_groups(graph, ComponentMode::Wcc, groups)
}

pub fn compute_scc(graph: &DiGraph<NetworkNode, FlowEdge>) -> ComponentReport {
    let sccs = tarjan_scc(graph);
    summarize_groups(graph, ComponentMode::Scc, sccs)
}

pub fn render_component_report(report: &ComponentReport, top_n: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== {:?} Components ===",
        report.mode
    );
    let _ = writeln!(
        out,
        "Nodes: {} | Components: {} | Largest: {} | Singletons: {} | Cyclic: {}",
        report.node_count,
        report.component_count,
        report.largest_component_size,
        report.singleton_count,
        report.cyclic_component_count
    );
    let _ = writeln!(
        out,
        "{:<5} {:<8} {:>8} {:>10} {:>10} {:<7}  {:<36}",
        "Rank", "CompID", "Size", "IntFlows", "IntAtk", "Cycle", "Sample Members"
    );

    for c in report.components.iter().take(top_n) {
        let preview = c.sample_members.join(", ");
        let _ = writeln!(
            out,
            "{:<5} {:<8} {:>8} {:>10} {:>10} {:<7}  {:<36}",
            c.rank,
            c.component_id,
            c.size,
            c.internal_flows,
            c.internal_attacks,
            if c.has_cycle { "yes" } else { "no" },
            preview
        );
    }

    out
}

pub fn write_component_report_file<P: AsRef<Path>>(
    report: &ComponentReport,
    top_n: usize,
    path: P,
) -> Result<(), ComponentError> {
    let path_ref = path.as_ref();
    let text = render_component_report(report, top_n);
    fs::write(path_ref, text).map_err(|e| ComponentError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_component_chart<P: AsRef<Path>>(
    report: &ComponentReport,
    top_n: usize,
    output_png: P,
) -> Result<(), ComponentError> {
    let path_ref = output_png.as_ref();
    let items: Vec<(String, usize)> = report
        .components
        .iter()
        .take(top_n)
        .map(|c| (format!("Comp{}", c.component_id), c.size))
        .collect();

    let max_size = items.iter().map(|(_, s)| *s).max().unwrap_or(1).max(1) as f64;
    let y_max = max_size * 1.15;
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Top {} {:?} Components (Total={})",
        items.len(),
        report.mode,
        report.component_count
    );

    let root = BitMapBackend::new(path_ref, (1280, 620)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| ComponentError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(80)
        .build_cartesian_2d(0.0..(items.len().max(1) as f64), y_min..y_max)
        .map_err(|e| ComponentError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Component size (nodes)")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{:.0}", y)
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| ComponentError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_color = match report.mode {
        ComponentMode::Wcc => GREEN,
        ComponentMode::Scc => RED,
    };
    let bar_style = bar_color.mix(0.78).filled();

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, size))| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, *size as f64)], bar_style)
        }))
        .map_err(|e| ComponentError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let label_style = TextStyle::from(("sans-serif", 13).into_font()).color(&BLACK);

    chart
        .draw_series(items.iter().enumerate().map(|(i, (label, _))| {
            let center_x = i as f64 + 0.35;
            let label_y = y_min * 0.55;
            Text::new(label.clone(), (center_x, label_y), label_style.clone())
        }))
        .map_err(|e| ComponentError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| ComponentError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}