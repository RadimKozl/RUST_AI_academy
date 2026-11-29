use std::collections::BTreeMap;

use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptDescriptor {
    pub name: String,
    pub title: String,
    pub description: String,
    pub arguments: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderedPrompt {
    pub name: String,
    pub arguments: BTreeMap<String, String>,
    pub prompt: String,
}

#[derive(Debug, Clone, Serialize)]
struct RenderPromptRequest<'a> {
    name: &'a str,
    arguments: &'a BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct SqlitePromptsClient {
    base_url: String,
    http: Client,
}

impl SqlitePromptsClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http: Client::new(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub async fn list_prompts(&self) -> Result<Vec<PromptDescriptor>> {
        let url = format!("{}/prompts", self.base_url);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .with_context(|| format!("Failed GET {url}"))?
            .error_for_status()?;
        resp.json::<Vec<PromptDescriptor>>()
            .await
            .context("Invalid prompts list JSON")
    }

    pub async fn get_prompt(
        &self,
        name: &str,
        args: &BTreeMap<String, String>,
    ) -> Result<RenderedPrompt> {
        let url = format!("{}/prompts/{name}", self.base_url);
        let resp = self
            .http
            .get(&url)
            .query(args)
            .send()
            .await
            .with_context(|| format!("Failed GET {url}"))?
            .error_for_status()?;
        resp.json::<RenderedPrompt>()
            .await
            .context("Invalid rendered prompt JSON")
    }

    pub async fn render_prompt(
        &self,
        name: &str,
        arguments: &BTreeMap<String, String>,
    ) -> Result<RenderedPrompt> {
        let url = format!("{}/prompts/render", self.base_url);
        let payload = RenderPromptRequest { name, arguments };
        let resp = self
            .http
            .post(&url)
            .json(&payload)
            .send()
            .await
            .with_context(|| format!("Failed POST {url}"))?
            .error_for_status()?;
        resp.json::<RenderedPrompt>()
            .await
            .context("Invalid rendered prompt JSON")
    }
}