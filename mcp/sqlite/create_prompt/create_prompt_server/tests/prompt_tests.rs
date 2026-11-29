use std::collections::BTreeMap;

use rusqlite::Connection;
use create_prompt_server::{available_prompts, load_schema_summary, open_sqlite_readonly, render_prompt};
use tempfile::TempDir;

#[test]
fn test_render_analyze_database_schema_prompt() {
    let temp = TempDir::new().unwrap();
    let db_path = temp.path().join("f1_mini.sqlite");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE constructors (
                 constructor_id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL
             );
             CREATE TABLE results (
                 result_id INTEGER PRIMARY KEY,
                 constructor_id INTEGER NOT NULL REFERENCES constructors(constructor_id),
                 points REAL NOT NULL
             );
             INSERT INTO constructors VALUES (1, 'Ferrari');
             INSERT INTO results VALUES (1, 1, 25.0);",
        )
        .unwrap();
    }

    let conn = open_sqlite_readonly(&db_path).unwrap();
    let summary = load_schema_summary(&conn, &db_path).unwrap();
    assert_eq!(summary.table_count, 2);

    let prompts = available_prompts();
    assert!(prompts.iter().any(|p| p.name == "analyze_database_schema"));
    assert!(prompts.iter().any(|p| p.name == "system_instructions"));

    let mut args = BTreeMap::new();
    args.insert("focus_table".to_string(), "results".to_string());
    let rendered = render_prompt(&summary, "analyze_database_schema", &args).unwrap();

    assert!(rendered.prompt.contains("results"));
    assert!(rendered.prompt.contains("constructor_id -> constructors.constructor_id"));
    assert!(rendered.prompt.contains("[FOCUS]"));
}