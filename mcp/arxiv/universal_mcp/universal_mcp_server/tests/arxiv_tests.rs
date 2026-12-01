//! Integration tests. They run offline against a local mock of the arXiv API.

use std::collections::HashMap;

use axum::extract::RawQuery;
use axum::routing::get;
use axum::Router;
use serde_json::json;
use universal_mcp_server::{
    parse_arxiv_atom_feed, ArxivMcpStore, ArxivServerConfig, CallToolRequest, GetPromptRequest,
    PaginatedSearchRequest,
};

const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom"
      xmlns:opensearch="http://a9.com/-/spec/opensearch/1.1/"
      xmlns:arxiv="http://arxiv.org/schemas/atom">
  <title>Query results</title>
  <opensearch:totalResults>3</opensearch:totalResults>
  <entry>
    <id>http://arxiv.org/abs/1706.03762v7</id>
    <published>2017-06-12T17:57:34Z</published>
    <updated>2023-08-02T00:41:18Z</updated>
    <title>Attention &amp; Memory:
      a &lt;Test&gt;</title>
    <summary>  Caf&#233; models
      and R&amp;D.  </summary>
    <author><name>Ada Example</name></author>
    <author><name>Liam O&apos;Brien</name></author>
    <link href="http://arxiv.org/abs/1706.03762v7?a=1&amp;b=2" rel="alternate" type="text/html"/>
    <link title="pdf" href="http://arxiv.org/pdf/1706.03762v7" rel="related" type="application/pdf"/>
    <arxiv:primary_category term="cs.CL"/>
    <category term="cs.CL"/>
    <category term="cs.LG"/>
  </entry>
</feed>"#;

/// Serves FEED for every request, so no test touches the real arXiv API.
async fn mock_store() -> ArxivMcpStore {
    let app = Router::new().route(
        "/api/query",
        get(|RawQuery(_): RawQuery| async { FEED }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    ArxivMcpStore::from_config(ArxivServerConfig {
        arxiv_api_base_url: format!("http://{addr}/api/query"),
        min_request_interval_ms: 0,
        ..Default::default()
    })
    .unwrap()
}

#[test]
fn parses_entry_fields() {
    let (total, papers) = parse_arxiv_atom_feed(FEED).unwrap();
    assert_eq!(total, 3);
    assert_eq!(papers.len(), 1);
    let p = &papers[0];
    assert_eq!(p.id, "1706.03762");
    assert_eq!(p.versioned_id, "1706.03762v7");
    assert_eq!(p.published, "2017-06-12T17:57:34Z");
    assert_eq!(p.updated, "2023-08-02T00:41:18Z");
    assert_eq!(p.categories, ["cs.CL", "cs.LG"]);
    assert_eq!(p.primary_category.as_deref(), Some("cs.CL"));
    assert_eq!(p.pdf_url.as_deref(), Some("http://arxiv.org/pdf/1706.03762v7"));
}

#[test]
fn decodes_xml_entities() {
    let (_, papers) = parse_arxiv_atom_feed(FEED).unwrap();
    let p = &papers[0];
    assert_eq!(p.title, "Attention & Memory: a <Test>");
    assert_eq!(p.summary, "Café models and R&D.");
    assert_eq!(p.authors, ["Ada Example", "Liam O'Brien"]);
    assert_eq!(
        p.abs_url.as_deref(),
        Some("http://arxiv.org/abs/1706.03762v7?a=1&b=2")
    );
}

#[test]
fn handles_empty_feed_and_default_config() {
    let (total, papers) = parse_arxiv_atom_feed("<feed></feed>").unwrap();
    assert_eq!((total, papers.len()), (0, 0));

    let cfg: ArxivServerConfig = serde_json::from_str("{}").unwrap();
    assert_eq!(cfg.bind_addr, "127.0.0.1:3007");
    assert_eq!(cfg.min_request_interval_ms, 3000);
}

#[tokio::test]
async fn paginated_search_reports_next_page() {
    let store = mock_store().await;
    let res = store
        .paginated_search(PaginatedSearchRequest {
            search_query: "all:attention".into(),
            page: Some(1),
            page_size: Some(1),
            sort_by: None,
            sort_order: None,
        })
        .await
        .unwrap();
    assert_eq!((res.start, res.returned_count, res.total_results), (0, 1, 3));
    assert!(res.has_more);
    assert_eq!(res.next_page, Some(2));
}

#[tokio::test]
async fn call_tool_success_and_errors() {
    let store = mock_store().await;
    let call = |name: &str, arguments| {
        store.call_tool(CallToolRequest { name: name.into(), arguments })
    };

    let ok = call("get_paper", json!({ "arxiv_id": "1706.03762" })).await;
    assert!(!ok.is_error);
    assert_eq!(ok.result["id"], "1706.03762");

    assert!(call("search_arxiv", json!({ "search_query": "  " })).await.is_error);
    assert!(call("get_paper", json!({})).await.is_error);
    assert!(call("nope", json!({})).await.is_error);
}

#[tokio::test]
async fn resources_and_prompts() {
    let store = mock_store().await;
    let res = store.read_resource("arxiv://paper/1706.03762").await.unwrap();
    assert_eq!(res.content["versioned_id"], "1706.03762v7");
    assert!(store.read_resource("arxiv://bogus").await.is_err());

    let missing = store
        .get_prompt(GetPromptRequest {
            name: "literature_review".into(),
            arguments: HashMap::new(),
        })
        .await;
    assert!(missing.is_err());
}