use std::collections::HashMap;

use rusqlite::Connection;
use serde_json::json;
use universal_mcp_server::{
    CallToolRequest, GetPromptRequest, ServerConfig, UniversalSqliteMcpStore,
};
use tempfile::TempDir;

#[tokio::test]
async fn test_universal_store_schema_resources_prompts_and_tools() {
    let temp = TempDir::new().unwrap();
    let db_path = temp.path().join("f1_universal.sqlite");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE constructors (
                constructor_id INTEGER PRIMARY KEY,
                name TEXT NOT NULL
             );
             CREATE TABLE drivers (
                driver_id INTEGER PRIMARY KEY,
                surname TEXT NOT NULL,
                constructor_id INTEGER REFERENCES constructors(constructor_id)
             );
             INSERT INTO constructors VALUES (1, 'Red Bull'), (2, 'Ferrari');
             INSERT INTO drivers VALUES (1, 'Verstappen', 1), (2, 'Leclerc', 2), (3, 'Sainz', 2);",
        )
        .unwrap();
    }

    let cfg = ServerConfig {
        db_path: db_path.display().to_string(),
        allow_write: false,
        default_page_size: 2,
        ..ServerConfig::default()
    };

    let store = UniversalSqliteMcpStore::from_config(cfg).unwrap();

    // 1. Database model
    let model = store.database_model().await.unwrap();
    assert_eq!(model.table_count, 2);

    // 2. Resources
    let resources = store.list_resources().await.unwrap();
    assert!(resources.iter().any(|r| r.uri == "sqlite://schema"));
    assert!(resources.iter().any(|r| r.uri == "sqlite://table/drivers/sample"));

    let sample = store.read_resource("sqlite://table/drivers/sample").await.unwrap();
    assert_eq!(sample.content["table"], "drivers");

    // 3. Prompts
    let prompt = store
        .get_prompt(GetPromptRequest {
            name: "write_sql_query".to_string(),
            arguments: HashMap::from([("question".to_string(), "List Ferrari drivers".to_string())]),
        })
        .await
        .unwrap();
    assert_eq!(prompt.messages.len(), 2);

    // 4. Paginated tool
    let paged = store
        .paginated_query(
            "SELECT driver_id, surname FROM drivers ORDER BY driver_id".to_string(),
            Some(1),
            Some(2),
        )
        .await
        .unwrap();
    assert_eq!(paged.row_count, 2);
    assert!(paged.has_more);
    assert_eq!(paged.next_page, Some(2));

    // 5. Write tool blocked when allow_write = false
    let blocked = store
        .call_tool(CallToolRequest {
            name: "write_query".to_string(),
            arguments: json!({ "sql": "DELETE FROM drivers" }),
        })
        .await;
    assert!(blocked.is_error);
}