use std::collections::HashMap;
use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use quick_xml::escape::unescape;
use quick_xml::events::attributes::Attributes;
use quick_xml::events::Event;
use quick_xml::Reader;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tokio::net::TcpListener;
use tokio::sync::Mutex as AsyncMutex;
use tracing::{debug, info, warn};

// ============================================================================
// 1. Configuration (config.json)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArxivServerConfig {
    #[serde(default = "default_server_name")]
    pub server_name: String,
    #[serde(default = "default_server_version")]
    pub server_version: String,
    #[serde(default = "default_bind_addr")]
    pub bind_addr: String,
    #[serde(default = "default_api_url")]
    pub arxiv_api_base_url: String,
    #[serde(default = "default_user_agent")]
    pub user_agent: String,
    #[serde(default = "default_interval_ms")]
    pub min_request_interval_ms: u64,
    #[serde(default = "default_page_size")]
    pub default_page_size: usize,
    #[serde(default = "default_max_page_size")]
    pub max_page_size: usize,
    #[serde(default = "default_categories")]
    pub featured_categories: Vec<String>,
}

fn default_server_name() -> String {
    "arxiv-mcp-server".to_string()
}
fn default_server_version() -> String {
    "0.1.0".to_string()
}
fn default_bind_addr() -> String {
    "127.0.0.1:3007".to_string()
}
fn default_api_url() -> String {
    "https://export.arxiv.org/api/query".to_string()
}
fn default_user_agent() -> String {
    "rust-ai-academy-arxiv-mcp/0.1.0".to_string()
}
fn default_interval_ms() -> u64 {
    3000
}
fn default_page_size() -> usize {
    10
}
fn default_max_page_size() -> usize {
    100
}
fn default_categories() -> Vec<String> {
    vec![
        "cs.AI".to_string(),
        "cs.LG".to_string(),
        "cs.CL".to_string(),
        "stat.ML".to_string(),
    ]
}

impl Default for ArxivServerConfig {
    fn default() -> Self {
        Self {
            server_name: default_server_name(),
            server_version: default_server_version(),
            bind_addr: default_bind_addr(),
            arxiv_api_base_url: default_api_url(),
            user_agent: default_user_agent(),
            min_request_interval_ms: default_interval_ms(),
            default_page_size: default_page_size(),
            max_page_size: default_max_page_size(),
            featured_categories: default_categories(),
        }
    }
}

impl ArxivServerConfig {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let p = path.as_ref();
        let raw = fs::read_to_string(p)
            .with_context(|| format!("Failed to read config file at {}", p.display()))?;
        serde_json::from_str(&raw)
            .with_context(|| format!("Failed to parse JSON config at {}", p.display()))
    }

    pub fn load_or_default(path: impl AsRef<Path>) -> Result<Self> {
        let p = path.as_ref();
        if p.exists() {
            Self::from_file(p)
        } else {
            warn!(path = %p.display(), "Config file not found, using built-in defaults");
            Ok(Self::default())
        }
    }
}

// ============================================================================
// 2. arXiv Domain Model & Atom XML Parser
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArxivPaper {
    pub id: String,
    pub versioned_id: String,
    pub title: String,
    pub summary: String,
    pub authors: Vec<String>,
    pub categories: Vec<String>,
    pub primary_category: Option<String>,
    pub published: String,
    pub updated: String,
    pub abs_url: Option<String>,
    pub pdf_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchPapersRequest {
    pub search_query: String,
    #[serde(default)]
    pub sort_by: Option<String>,
    #[serde(default)]
    pub sort_order: Option<String>,
    #[serde(default)]
    pub max_results: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaginatedSearchRequest {
    pub search_query: String,
    #[serde(default)]
    pub page: Option<usize>,
    #[serde(default)]
    pub page_size: Option<usize>,
    #[serde(default)]
    pub sort_by: Option<String>,
    #[serde(default)]
    pub sort_order: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetPaperRequest {
    pub arxiv_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchPapersResponse {
    pub query: String,
    pub total_results: usize,
    pub returned_count: usize,
    pub duration_ms: u128,
    pub papers: Vec<ArxivPaper>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaginatedSearchResponse {
    pub query: String,
    pub page: usize,
    pub page_size: usize,
    pub start: usize,
    pub total_results: usize,
    pub returned_count: usize,
    pub has_more: bool,
    pub next_page: Option<usize>,
    pub duration_ms: u128,
    pub papers: Vec<ArxivPaper>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceDescriptor {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReadResourceRequest {
    pub uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadResourceResponse {
    pub uri: String,
    pub mime_type: String,
    pub content: JsonValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptDescriptor {
    pub name: String,
    pub description: String,
    pub arguments: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GetPromptRequest {
    pub name: String,
    #[serde(default)]
    pub arguments: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetPromptResponse {
    pub name: String,
    pub description: String,
    pub messages: Vec<PromptMessage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CallToolRequest {
    pub name: String,
    #[serde(default)]
    pub arguments: JsonValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallToolResponse {
    pub tool: String,
    pub is_error: bool,
    pub result: JsonValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ErrorResponse {
    error: String,
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_arxiv_id(raw_id_url: &str) -> (String, String) {
    let trimmed = raw_id_url.trim();
    let after_abs = trimmed
        .rsplit("/abs/")
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches('/');
    let versioned = after_abs.to_string();
    let base = match versioned.rfind('v') {
        Some(idx)
            if versioned[idx + 1..].chars().all(|c| c.is_ascii_digit())
                && idx + 1 < versioned.len() =>
        {
            versioned[..idx].to_string()
        }
        _ => versioned.clone(),
    };
    (base, versioned)
}

fn apply_entry_attributes(
    attrs: Attributes<'_>,
    tag_name: &str,
    primary_category: &mut Option<String>,
    categories: &mut Vec<String>,
    abs_url: &mut Option<String>,
    pdf_url: &mut Option<String>,
) {
    if tag_name == "arxiv:primary_category" {
        for attr in attrs.filter_map(Result::ok) {
            if attr.key.as_ref() == "term" {
                *primary_category = Some(attr.value.into_owned());
            }
        }
    } else if tag_name == "category" {
        for attr in attrs.filter_map(Result::ok) {
            if attr.key.as_ref() == "term" {
                let term = attr.value.into_owned();
                if !categories.contains(&term) {
                    categories.push(term);
                }
            }
        }
    } else if tag_name == "link" {
        let mut href: Option<String> = None;
        let mut rel: Option<String> = None;
        let mut link_title: Option<String> = None;
        for attr in attrs.filter_map(Result::ok) {
            match attr.key.as_ref() {
                "href" => {
                    // Attribute values arrive escaped (`&amp;` in query strings).
                    href = Some(match unescape(&attr.value) {
                        Ok(v) => v.into_owned(),
                        Err(_) => attr.value.into_owned(),
                    })
                }
                "rel" => rel = Some(attr.value.into_owned()),
                "title" => link_title = Some(attr.value.into_owned()),
                _ => {}
            }
        }
        if let Some(h) = href {
            if link_title.as_deref() == Some("pdf") {
                *pdf_url = Some(h);
            } else if rel.as_deref() == Some("alternate") && abs_url.is_none() {
                *abs_url = Some(h);
            }
        }
    }
}

/// Parses an Atom 1.0 XML feed returned by the arXiv API.
pub fn parse_arxiv_atom_feed(xml_str: &str) -> Result<(usize, Vec<ArxivPaper>)> {
    let mut reader = Reader::from_str(xml_str);
    // Text is not trimmed: entity references split text into several events,
    // so trimming would drop the spaces around them. Fields are normalized later.

    let mut total_results: usize = 0;
    let mut papers: Vec<ArxivPaper> = Vec::new();

    let mut in_entry = false;
    let mut in_author = false;
    let mut current_tag = String::new();

    let mut raw_id = String::new();
    let mut title = String::new();
    let mut summary = String::new();
    let mut published = String::new();
    let mut updated = String::new();
    let mut author_name = String::new();
    let mut authors: Vec<String> = Vec::new();
    let mut categories: Vec<String> = Vec::new();
    let mut primary_category: Option<String> = None;
    let mut abs_url: Option<String> = None;
    let mut pdf_url: Option<String> = None;

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) => break,
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                if name == "entry" {
                    in_entry = true;
                    raw_id.clear();
                    title.clear();
                    summary.clear();
                    published.clear();
                    updated.clear();
                    authors.clear();
                    categories.clear();
                    primary_category = None;
                    abs_url = None;
                    pdf_url = None;
                } else if in_entry && name == "author" {
                    in_author = true;
                } else if in_entry {
                    apply_entry_attributes(
                        e.attributes(),
                        &name,
                        &mut primary_category,
                        &mut categories,
                        &mut abs_url,
                        &mut pdf_url,
                    );
                    current_tag = name;
                } else {
                    current_tag = name;
                }
            }
            Ok(Event::Empty(e)) if in_entry => {
                let name = e.name().as_ref().to_string();
                apply_entry_attributes(
                    e.attributes(),
                    &name,
                    &mut primary_category,
                    &mut categories,
                    &mut abs_url,
                    &mut pdf_url,
                );
            }
            // quick-xml reports `&amp;`, `&#233;` etc. separately from text.
            ev @ Ok(Event::Text(_) | Event::GeneralRef(_)) => {
                let text: String = match ev {
                    Ok(Event::Text(e)) => e.as_ref().to_string(),
                    Ok(Event::GeneralRef(e)) => {
                        let reference = format!("&{};", e.as_ref());
                        unescape(&reference)
                            .map_err(|err| anyhow::anyhow!("XML unescape error: {err}"))?
                            .into_owned()
                    }
                    _ => unreachable!(),
                };
                if !in_entry {
                    if current_tag == "opensearch:totalResults" {
                        total_results = text.trim().parse::<usize>().unwrap_or(0);
                    }
                } else if in_author && current_tag == "name" {
                    author_name.push_str(&text);
                } else {
                    match current_tag.as_str() {
                        "id" => raw_id.push_str(&text),
                        "title" => title.push_str(&text),
                        "summary" => summary.push_str(&text),
                        "published" => published.push_str(&text),
                        "updated" => updated.push_str(&text),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let name = e.name().as_ref().to_string();
                if name == "entry" && in_entry {
                    let (base_id, versioned_id) = extract_arxiv_id(&raw_id);
                    if primary_category.is_none() {
                        primary_category = categories.first().cloned();
                    }
                    papers.push(ArxivPaper {
                        id: base_id,
                        versioned_id,
                        title: normalize_ws(&title),
                        summary: normalize_ws(&summary),
                        authors: authors.clone(),
                        categories: categories.clone(),
                        primary_category: primary_category.clone(),
                        published: published.trim().to_string(),
                        updated: updated.trim().to_string(),
                        abs_url: abs_url.clone(),
                        pdf_url: pdf_url.clone(),
                    });
                    in_entry = false;
                } else if in_author && name == "name" {
                    let cleaned = normalize_ws(&author_name);
                    if !cleaned.is_empty() {
                        authors.push(cleaned);
                    }
                    author_name.clear();
                } else if name == "author" {
                    in_author = false;
                }
                current_tag.clear();
            }
            Err(e) => anyhow::bail!("Failed parsing arXiv Atom XML: {e}"),
            _ => {}
        }
        buf.clear();
    }

    if total_results < papers.len() {
        total_results = papers.len();
    }

    Ok((total_results, papers))
}

// ============================================================================
// 3. Universal arXiv MCP Store
// ============================================================================

#[derive(Clone)]
pub struct ArxivMcpStore {
    config: Arc<ArxivServerConfig>,
    http: Client,
    last_request: Arc<AsyncMutex<Option<Instant>>>,
}

impl ArxivMcpStore {
    pub fn from_config(config: ArxivServerConfig) -> Result<Self> {
        let http = Client::builder()
            .user_agent(&config.user_agent)
            .timeout(Duration::from_secs(20))
            .build()
            .context("Failed to build reqwest client for arXiv MCP server")?;

        info!(
            server = %config.server_name,
            api = %config.arxiv_api_base_url,
            interval_ms = config.min_request_interval_ms,
            "Initialized arXiv MCP Store"
        );

        Ok(Self {
            config: Arc::new(config),
            http,
            last_request: Arc::new(AsyncMutex::new(None)),
        })
    }

    pub fn config(&self) -> &ArxivServerConfig {
        &self.config
    }

    async fn pace_request(&self) {
        if self.config.min_request_interval_ms == 0 {
            return;
        }
        let min_gap = Duration::from_millis(self.config.min_request_interval_ms);
        let mut guard = self.last_request.lock().await;
        if let Some(prev) = *guard {
            let elapsed = prev.elapsed();
            if elapsed < min_gap {
                let wait = min_gap - elapsed;
                debug!(wait_ms = wait.as_millis(), "Pacing arXiv API request");
                tokio::time::sleep(wait).await;
            }
        }
        *guard = Some(Instant::now());
    }

    async fn fetch_feed(&self, params: &[(&str, String)]) -> Result<String> {
        self.pace_request().await;
        let query_pairs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let resp = self
            .http
            .get(&self.config.arxiv_api_base_url)
            .query(&query_pairs)
            .send()
            .await
            .context("Failed to send request to arXiv API")?
            .error_for_status()
            .context("arXiv API returned non-success HTTP status")?;

        resp.text()
            .await
            .context("Failed to read Atom XML body from arXiv API")
    }

    pub async fn search_papers(
        &self,
        req: SearchPapersRequest,
    ) -> Result<SearchPapersResponse> {
        let query = req.search_query.trim();
        if query.is_empty() {
            anyhow::bail!("search_query cannot be empty");
        }

        let limit = req
            .max_results
            .unwrap_or(self.config.default_page_size)
            .clamp(1, self.config.max_page_size.max(1));

        let mut params = vec![
            ("search_query", query.to_string()),
            ("start", "0".to_string()),
            ("max_results", limit.to_string()),
        ];
        if let Some(sb) = req.sort_by.as_deref() {
            params.push(("sortBy", sb.to_string()));
        }
        if let Some(so) = req.sort_order.as_deref() {
            params.push(("sortOrder", so.to_string()));
        }

        let start = Instant::now();
        let xml = self.fetch_feed(&params).await?;
        let (total_results, papers) = parse_arxiv_atom_feed(&xml)?;
        let returned_count = papers.len();

        Ok(SearchPapersResponse {
            query: query.to_string(),
            total_results,
            returned_count,
            duration_ms: start.elapsed().as_millis(),
            papers,
        })
    }

    pub async fn paginated_search(
        &self,
        req: PaginatedSearchRequest,
    ) -> Result<PaginatedSearchResponse> {
        let query = req.search_query.trim();
        if query.is_empty() {
            anyhow::bail!("search_query cannot be empty");
        }

        let page = req.page.unwrap_or(1).max(1);
        let default_ps = self.config.default_page_size.max(1);
        let max_ps = self.config.max_page_size.max(default_ps);
        let page_size = req.page_size.unwrap_or(default_ps).clamp(1, max_ps);
        let start_idx = (page - 1).saturating_mul(page_size);

        let mut params = vec![
            ("search_query", query.to_string()),
            ("start", start_idx.to_string()),
            ("max_results", page_size.to_string()),
        ];
        if let Some(sb) = req.sort_by.as_deref() {
            params.push(("sortBy", sb.to_string()));
        }
        if let Some(so) = req.sort_order.as_deref() {
            params.push(("sortOrder", so.to_string()));
        }

        let started = Instant::now();
        let xml = self.fetch_feed(&params).await?;
        let (total_results, papers) = parse_arxiv_atom_feed(&xml)?;
        let returned_count = papers.len();
        let has_more = start_idx + returned_count < total_results;
        let next_page = if has_more { Some(page + 1) } else { None };

        Ok(PaginatedSearchResponse {
            query: query.to_string(),
            page,
            page_size,
            start: start_idx,
            total_results,
            returned_count,
            has_more,
            next_page,
            duration_ms: started.elapsed().as_millis(),
            papers,
        })
    }

    pub async fn get_paper(&self, arxiv_id: &str) -> Result<ArxivPaper> {
        let clean_id = arxiv_id.trim();
        if clean_id.is_empty() {
            anyhow::bail!("arxiv_id cannot be empty");
        }

        let params = vec![
            ("id_list", clean_id.to_string()),
            ("max_results", "1".to_string()),
        ];
        let xml = self.fetch_feed(&params).await?;
        let (_total, mut papers) = parse_arxiv_atom_feed(&xml)?;
        papers
            .pop()
            .with_context(|| format!("No arXiv paper found for id '{clean_id}'"))
    }

    // --- Resources ---

    pub fn list_resources(&self) -> Vec<ResourceDescriptor> {
        vec![
            ResourceDescriptor {
                uri: "arxiv://categories".to_string(),
                name: "Featured arXiv Categories".to_string(),
                description: "Configured arXiv subject categories for discovery and filtering.".to_string(),
                mime_type: "application/json".to_string(),
            },
            ResourceDescriptor {
                uri: "arxiv://paper/{arxiv_id}".to_string(),
                name: "arXiv Paper Metadata & Abstract".to_string(),
                description: "Retrieve parsed metadata, authors, categories, PDF/ABS links, and abstract by arXiv ID.".to_string(),
                mime_type: "application/json".to_string(),
            },
        ]
    }

    pub async fn read_resource(&self, uri: &str) -> Result<ReadResourceResponse> {
        if uri == "arxiv://categories" {
            return Ok(ReadResourceResponse {
                uri: uri.to_string(),
                mime_type: "application/json".to_string(),
                content: serde_json::json!({
                    "featured_categories": self.config.featured_categories,
                    "api_endpoint": self.config.arxiv_api_base_url,
                }),
            });
        }

        if let Some(paper_id) = uri.strip_prefix("arxiv://paper/") {
            let paper = self.get_paper(paper_id).await?;
            return Ok(ReadResourceResponse {
                uri: uri.to_string(),
                mime_type: "application/json".to_string(),
                content: serde_json::to_value(paper)?,
            });
        }

        anyhow::bail!("Unsupported resource URI '{uri}'")
    }

    // --- Prompts ---

    pub fn list_prompts(&self) -> Vec<PromptDescriptor> {
        vec![
            PromptDescriptor {
                name: "search_papers".to_string(),
                description: "Build a structured arXiv search query for a topic and optional category.".to_string(),
                arguments: vec!["topic".to_string(), "category".to_string()],
            },
            PromptDescriptor {
                name: "summarize_paper".to_string(),
                description: "Fetch a specific arXiv paper and prompt for a structured technical summary.".to_string(),
                arguments: vec!["arxiv_id".to_string()],
            },
            PromptDescriptor {
                name: "literature_review".to_string(),
                description: "Guide an agent to gather and compare recent arXiv papers using paginated_search.".to_string(),
                arguments: vec!["topic".to_string(), "page_size".to_string()],
            },
        ]
    }

    pub async fn get_prompt(&self, req: GetPromptRequest) -> Result<GetPromptResponse> {
        match req.name.as_str() {
            "search_papers" => {
                let topic = req
                    .arguments
                    .get("topic")
                    .context("Missing required prompt argument 'topic'")?;
                let category = req
                    .arguments
                    .get("category")
                    .cloned()
                    .unwrap_or_else(|| self.config.featured_categories.join(" OR "));
                Ok(GetPromptResponse {
                    name: req.name,
                    description: "arXiv query construction prompt.".to_string(),
                    messages: vec![
                        PromptMessage {
                            role: "system".to_string(),
                            content: "You are a research assistant querying arXiv. Prefer precise field prefixes (ti:, au:, abs:, cat:) and combine terms with AND/OR.".to_string(),
                        },
                        PromptMessage {
                            role: "user".to_string(),
                            content: format!(
                                "Find relevant arXiv papers on '{topic}' within category scope '{category}'. Call tool 'search_arxiv' or 'paginated_search'."
                            ),
                        },
                    ],
                })
            }
            "summarize_paper" => {
                let arxiv_id = req
                    .arguments
                    .get("arxiv_id")
                    .context("Missing required prompt argument 'arxiv_id'")?;
                let paper = self.get_paper(arxiv_id).await?;
                Ok(GetPromptResponse {
                    name: req.name,
                    description: format!("Summary prompt for arXiv:{arxiv_id}."),
                    messages: vec![
                        PromptMessage {
                            role: "system".to_string(),
                            content: "Provide accurate, concise scientific summaries grounded strictly in the provided paper metadata and abstract.".to_string(),
                        },
                        PromptMessage {
                            role: "user".to_string(),
                            content: format!(
                                "Summarize this paper (problem, method, key takeaways, and limitations):\n{}",
                                serde_json::to_string_pretty(&paper)?
                            ),
                        },
                    ],
                })
            }
            "literature_review" => {
                let topic = req
                    .arguments
                    .get("topic")
                    .context("Missing required prompt argument 'topic'")?;
                let page_size = req
                    .arguments
                    .get("page_size")
                    .cloned()
                    .unwrap_or_else(|| self.config.default_page_size.to_string());
                Ok(GetPromptResponse {
                    name: req.name,
                    description: "Literature review workflow prompt.".to_string(),
                    messages: vec![
                        PromptMessage {
                            role: "system".to_string(),
                            content: "Use 'paginated_search' with page=1 and respect has_more/next_page when gathering papers.".to_string(),
                        },
                        PromptMessage {
                            role: "user".to_string(),
                            content: format!(
                                "Conduct a structured literature review on '{topic}' using 'paginated_search' with page_size={page_size}."
                            ),
                        },
                    ],
                })
            }
            other => anyhow::bail!("Unknown prompt '{other}'"),
        }
    }

    // --- Tools ---

    pub fn list_tools(&self) -> Vec<ToolDescriptor> {
        vec![
            ToolDescriptor {
                name: "search_arxiv".to_string(),
                description: "Search arXiv papers using search_query, sort_by, sort_order, and max_results.".to_string(),
            },
            ToolDescriptor {
                name: "paginated_search".to_string(),
                description: "Paginate through arXiv search results using page and page_size.".to_string(),
            },
            ToolDescriptor {
                name: "get_paper".to_string(),
                description: "Fetch a single arXiv paper's metadata and abstract by arxiv_id.".to_string(),
            },
        ]
    }

    pub async fn call_tool(&self, req: CallToolRequest) -> CallToolResponse {
        match req.name.as_str() {
            "search_arxiv" => match serde_json::from_value::<SearchPapersRequest>(req.arguments) {
                Ok(args) => match self.search_papers(args).await {
                    Ok(res) => CallToolResponse {
                        tool: req.name,
                        is_error: false,
                        result: serde_json::to_value(res).unwrap_or(JsonValue::Null),
                    },
                    Err(err) => CallToolResponse {
                        tool: req.name,
                        is_error: true,
                        result: serde_json::json!({ "error": err.to_string() }),
                    },
                },
                Err(err) => CallToolResponse {
                    tool: req.name,
                    is_error: true,
                    result: serde_json::json!({ "error": format!("Invalid arguments: {err}") }),
                },
            },
            "paginated_search" => {
                match serde_json::from_value::<PaginatedSearchRequest>(req.arguments) {
                    Ok(args) => match self.paginated_search(args).await {
                        Ok(res) => CallToolResponse {
                            tool: req.name,
                            is_error: false,
                            result: serde_json::to_value(res).unwrap_or(JsonValue::Null),
                        },
                        Err(err) => CallToolResponse {
                            tool: req.name,
                            is_error: true,
                            result: serde_json::json!({ "error": err.to_string() }),
                        },
                    },
                    Err(err) => CallToolResponse {
                        tool: req.name,
                        is_error: true,
                        result: serde_json::json!({ "error": format!("Invalid arguments: {err}") }),
                    },
                }
            }
            "get_paper" => match serde_json::from_value::<GetPaperRequest>(req.arguments) {
                Ok(args) => match self.get_paper(&args.arxiv_id).await {
                    Ok(res) => CallToolResponse {
                        tool: req.name,
                        is_error: false,
                        result: serde_json::to_value(res).unwrap_or(JsonValue::Null),
                    },
                    Err(err) => CallToolResponse {
                        tool: req.name,
                        is_error: true,
                        result: serde_json::json!({ "error": err.to_string() }),
                    },
                },
                Err(err) => CallToolResponse {
                    tool: req.name,
                    is_error: true,
                    result: serde_json::json!({ "error": format!("Invalid arguments: {err}") }),
                },
            },
            other => CallToolResponse {
                tool: other.to_string(),
                is_error: true,
                result: serde_json::json!({ "error": format!("Unknown tool '{other}'") }),
            },
        }
    }
}

// ============================================================================
// 4. Axum HTTP Handlers & Router
// ============================================================================

fn error_response(err: anyhow::Error) -> axum::response::Response {
    let msg = err.to_string();
    let status = if msg.contains("cannot be empty")
        || msg.contains("Unknown")
        || msg.contains("Unsupported")
        || msg.contains("Missing required")
        || msg.contains("No arXiv paper found")
    {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    (status, Json(ErrorResponse { error: msg })).into_response()
}

async fn handle_info(State(store): State<ArxivMcpStore>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "server_name": store.config().server_name,
            "server_version": store.config().server_version,
            "arxiv_api_base_url": store.config().arxiv_api_base_url,
            "min_request_interval_ms": store.config().min_request_interval_ms,
            "default_page_size": store.config().default_page_size,
            "max_page_size": store.config().max_page_size,
        })),
    )
}

async fn handle_list_resources(State(store): State<ArxivMcpStore>) -> impl IntoResponse {
    (StatusCode::OK, Json(store.list_resources()))
}

async fn handle_read_resource(
    State(store): State<ArxivMcpStore>,
    Json(req): Json<ReadResourceRequest>,
) -> impl IntoResponse {
    match store.read_resource(&req.uri).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_list_prompts(State(store): State<ArxivMcpStore>) -> impl IntoResponse {
    (StatusCode::OK, Json(store.list_prompts()))
}

async fn handle_get_prompt(
    State(store): State<ArxivMcpStore>,
    Json(req): Json<GetPromptRequest>,
) -> impl IntoResponse {
    match store.get_prompt(req).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_list_tools(State(store): State<ArxivMcpStore>) -> impl IntoResponse {
    (StatusCode::OK, Json(store.list_tools()))
}

async fn handle_search(
    State(store): State<ArxivMcpStore>,
    Json(req): Json<SearchPapersRequest>,
) -> impl IntoResponse {
    match store.search_papers(req).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_paginated_search(
    State(store): State<ArxivMcpStore>,
    Json(req): Json<PaginatedSearchRequest>,
) -> impl IntoResponse {
    match store.paginated_search(req).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_get_paper(
    State(store): State<ArxivMcpStore>,
    Json(req): Json<GetPaperRequest>,
) -> impl IntoResponse {
    match store.get_paper(&req.arxiv_id).await {
        Ok(res) => (StatusCode::OK, Json(res)).into_response(),
        Err(err) => error_response(err),
    }
}

async fn handle_call_tool(
    State(store): State<ArxivMcpStore>,
    Json(req): Json<CallToolRequest>,
) -> impl IntoResponse {
    let resp = store.call_tool(req).await;
    let status = if resp.is_error {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::OK
    };
    (status, Json(resp)).into_response()
}

pub fn build_router(store: ArxivMcpStore) -> Router {
    Router::new()
        .route("/info", get(handle_info))
        .route("/resources", get(handle_list_resources))
        .route("/resources/read", post(handle_read_resource))
        .route("/prompts", get(handle_list_prompts))
        .route("/prompts/get", post(handle_get_prompt))
        .route("/tools", get(handle_list_tools))
        .route("/tools/call", post(handle_call_tool))
        .route("/tools/search", post(handle_search))
        .route("/tools/paginated_search", post(handle_paginated_search))
        .route("/tools/get_paper", post(handle_get_paper))
        .with_state(store)
}

pub async fn run_server(store: ArxivMcpStore) -> Result<()> {
    let addr: SocketAddr = store
        .config()
        .bind_addr
        .parse()
        .with_context(|| format!("Invalid bind_addr '{}'", store.config().bind_addr))?;
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("Failed to bind arXiv MCP server to {addr}"))?;
    info!(
        server = %store.config().server_name,
        %addr,
        "arXiv MCP server listening"
    );
    axum::serve(listener, build_router(store)).await?;
    Ok(())
}