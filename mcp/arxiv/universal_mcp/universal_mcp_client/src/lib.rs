use std::collections::HashMap;

use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallToolResponse {
    pub tool: String,
    pub is_error: bool,
    pub result: JsonValue,
}

#[derive(Debug, Clone)]
pub struct ArxivMcpClient {
    base_url: String,
    http: Client,
}

impl ArxivMcpClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http: Client::new(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub async fn list_resources(&self) -> Result<Vec<ResourceDescriptor>> {
        let url = format!("{}/resources", self.base_url);
        let resp = self.http.get(&url).send().await?.error_for_status()?;
        resp.json::<Vec<ResourceDescriptor>>()
            .await
            .context("Invalid /resources JSON")
    }

    pub async fn read_resource(&self, uri: &str) -> Result<ReadResourceResponse> {
        let url = format!("{}/resources/read", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({ "uri": uri }))
            .send()
            .await?
            .error_for_status()?;
        resp.json::<ReadResourceResponse>()
            .await
            .context("Invalid /resources/read JSON")
    }

    pub async fn list_prompts(&self) -> Result<Vec<PromptDescriptor>> {
        let url = format!("{}/prompts", self.base_url);
        let resp = self.http.get(&url).send().await?.error_for_status()?;
        resp.json::<Vec<PromptDescriptor>>()
            .await
            .context("Invalid /prompts JSON")
    }

    pub async fn get_prompt(
        &self,
        name: &str,
        arguments: HashMap<String, String>,
    ) -> Result<GetPromptResponse> {
        let url = format!("{}/prompts/get", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({ "name": name, "arguments": arguments }))
            .send()
            .await?
            .error_for_status()?;
        resp.json::<GetPromptResponse>()
            .await
            .context("Invalid /prompts/get JSON")
    }

    pub async fn list_tools(&self) -> Result<Vec<ToolDescriptor>> {
        let url = format!("{}/tools", self.base_url);
        let resp = self.http.get(&url).send().await?.error_for_status()?;
        resp.json::<Vec<ToolDescriptor>>()
            .await
            .context("Invalid /tools JSON")
    }

    pub async fn paginated_search(
        &self,
        search_query: &str,
        page: Option<usize>,
        page_size: Option<usize>,
    ) -> Result<PaginatedSearchResponse> {
        let url = format!("{}/tools/paginated_search", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({
                "search_query": search_query,
                "page": page,
                "page_size": page_size
            }))
            .send()
            .await?
            .error_for_status()?;
        resp.json::<PaginatedSearchResponse>()
            .await
            .context("Invalid /tools/paginated_search JSON")
    }

    pub async fn get_paper(&self, arxiv_id: &str) -> Result<ArxivPaper> {
        let url = format!("{}/tools/get_paper", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&serde_json::json!({ "arxiv_id": arxiv_id }))
            .send()
            .await?
            .error_for_status()?;
        resp.json::<ArxivPaper>()
            .await
            .context("Invalid /tools/get_paper JSON")
    }
}