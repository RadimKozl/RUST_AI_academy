# Universal arXiv MCP Server & Client (Rust)

An end-to-end Rust tutorial and reference implementation of a **Universal Model Context Protocol (MCP)-style HTTP server and client** backed by the **arXiv Atom 1.0 API**.

The project is organized into two crates:
* **`universal_mcp_server`**: An `axum` HTTP server and `ArxivMcpStore` that parse arXiv Atom 1.0 feeds with `quick-xml`, enforce request pacing/rate limiting, and expose **Resources**, **Prompts**, and **Tools**.
* **`universal_mcp_client`**: An asynchronous `reqwest` client (`ArxivMcpClient`) and CLI runner for discovering/reading resources, fetching rendered prompts, and executing paginated searches or paper lookups.

---

## Architecture Overview

```text
+-----------------------+        HTTP (JSON)         +-----------------------+
| universal_mcp_client  | -------------------------> | universal_mcp_server  |
|  - ArxivMcpClient     | <------------------------- |  - ArxivMcpStore      |
|  - CLI demo & tests   |                            |  - quick-xml parser   |
+-----------------------+                            |  - Request pacer      |
                                                     +-----------+-----------+
                                                                 |
                                                     HTTPS (Atom 1.0 XML)
                                                                 v
                                                     +-----------------------+
                                                     |   arXiv Query API     |
                                                     | export.arxiv.org/api/ |
                                                     +-----------------------+
```

### Server Capabilities (`universal_mcp_server`)
* **Configuration (`config.json`)**: Loads server bind address, upstream arXiv API endpoint, `User-Agent`, minimum request interval (`min_request_interval_ms`), pagination defaults/limits, and `featured_categories`, falling back cleanly to built-in defaults when absent.
* **Atom 1.0 Feed Parser (`parse_arxiv_atom_feed`)**: Streams XML events via `quick-xml` (handling `Event::Text`, `Event::GeneralRef`, escaped attribute values such as `&amp;` in URLs, whitespace normalization, and base vs. versioned arXiv IDs like `1706.03762` vs. `1706.03762v7`).
* **Rate-Limited Upstream Fetching**: Uses an async mutex and `Instant` tracking in `pace_request` to respect `min_request_interval_ms` before calling the arXiv API.
* **MCP-Style Endpoints**:
  * `GET /info` — Server metadata and configuration summary.
  * `GET /resources` & `POST /resources/read` — Lists and reads resources (`arxiv://categories`, `arxiv://paper/{arxiv_id}`).
  * `GET /prompts` & `POST /prompts/get` — Lists and renders workflow prompts (`search_papers`, `summarize_paper`, `literature_review`).
  * `GET /tools`, `POST /tools/call`, `POST /tools/search`, `POST /tools/paginated_search`, `POST /tools/get_paper` — Executes search, pagination, and paper retrieval tools.

---

## Prerequisites & Dependencies

* **Rust toolchain** with **Edition 2024** support (`rustc` and `cargo`).
* Key crates used across the workspace:
  * `axum` (`0.8`), `tokio` (`1.x`), `reqwest` (`0.13` with `json` and `query` features), `serde` / `serde_json`, `anyhow`, `tracing` / `tracing-subscriber`.
  * `quick-xml` (`0.42`) in `universal_mcp_server` for Atom XML parsing.
  * `wiremock` (`0.6`) in `[dev-dependencies]` for offline HTTP client/server testing.

---

## Configuration (`config.json`)

Place a `config.json` file in the `universal_mcp_server` working directory (or pass a custom path as the first CLI argument):

```json
{
  "server_name": "arxiv-mcp-server",
  "server_version": "0.1.0",
  "bind_addr": "127.0.0.1:3007",
  "arxiv_api_base_url": "https://export.arxiv.org/api/query",
  "user_agent": "rust-ai-academy-arxiv-mcp/0.1.0 (mailto:dev@example.org)",
  "min_request_interval_ms": 3000,
  "default_page_size": 10,
  "max_page_size": 100,
  "featured_categories": [
    "cs.AI",
    "cs.LG",
    "cs.CL",
    "cs.CR",
    "stat.ML"
  ]
}
```

---

## Running the Server and Client

### 1. Start the Server

In a terminal inside `universal_mcp_server`:

```powershell
cargo run
```

Optional custom config path:

```powershell
cargo run -- path\to\config.json
```

By default, the server listens on `http://127.0.0.1:3007`.

### 2. Run the Client

In a second terminal inside `universal_mcp_client`:

```powershell
cargo run
```

Optional custom server base URL:

```powershell
cargo run -- http://127.0.0.1:3007
```

The client queries `arxiv://categories`, runs a paginated search (`cat:cs.AI AND all:agent`, `page = 1`, `page_size = 3`), prints matching papers, and requests the `summarize_paper` prompt for the first result.

---

## Running Tests

Run unit and mock-backed integration tests in each crate:

```powershell
# Server tests (Atom parsing, entity decoding, pagination, tools, resources, prompts)
cd universal_mcp_server
cargo test

# Client tests (URL trimming, mocked resources, prompts, and paginated_search)
cd ..\universal_mcp_client
cargo test
```

---

## Troubleshooting & Notes

* **`reqwest` `.query(...)` compile error (`E0599`)**: Ensure `reqwest` in `universal_mcp_server/Cargo.toml` enables the `"query"` feature (`features = ["json", "query"]`).
* **`quick-xml` `0.42` iterator / entity handling**: `e.attributes()` yields `Result<Attribute<'_>, AttrError>` (use `.filter_map(Result::ok)`), and XML entities/character references arrive as `Event::GeneralRef` rather than inline inside `Event::Text`.
* **Crate name in `universal_mcp_client`**: The package is named `universal_mcp_client` in `Cargo.toml`, so binaries and integration tests should import `universal_mcp_client::ArxivMcpClient` and include `wiremock = "0.6"` under `[dev-dependencies]`.
* **arXiv rate limiting**: Keep `min_request_interval_ms` set appropriately (e.g., `3000` ms) and include a descriptive `user_agent` when querying the live arXiv API.