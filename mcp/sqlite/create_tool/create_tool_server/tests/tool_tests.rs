use create_tool_server::{
    execute_read_query, execute_write_query, open_sqlite_store_conn, validate_read_only_sql,
};
use rusqlite::Connection;
use tempfile::TempDir;

#[test]
fn test_read_query_blocks_mutations_and_respects_limit() {
    let temp = TempDir::new().unwrap();
    let db_path = temp.path().join("f1_tools.sqlite");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE drivers (driver_id INTEGER PRIMARY KEY, surname TEXT NOT NULL);
             INSERT INTO drivers VALUES (1, 'Verstappen');
             INSERT INTO drivers VALUES (2, 'Hamilton');
             INSERT INTO drivers VALUES (3, 'Leclerc');",
        )
        .unwrap();
    }

    assert!(validate_read_only_sql("DELETE FROM drivers").is_err());
    assert!(validate_read_only_sql("SELECT * FROM drivers; DROP TABLE drivers").is_err());

    let conn = open_sqlite_store_conn(&db_path, false).unwrap();
    let res = execute_read_query(&conn, "SELECT surname FROM drivers ORDER BY driver_id", Some(2))
        .unwrap();
    assert_eq!(res.row_count, 2);
    assert!(res.truncated);
    assert_eq!(res.rows[0]["surname"], "Verstappen");
}

#[test]
fn test_write_query_respects_allow_write_flag() {
    let temp = TempDir::new().unwrap();
    let db_path = temp.path().join("f1_write.sqlite");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE seasons (year INTEGER PRIMARY KEY, url TEXT NOT NULL);",
        )
        .unwrap();
    }

    let ro_conn = open_sqlite_store_conn(&db_path, false).unwrap();
    assert!(
        execute_write_query(&ro_conn, false, "INSERT INTO seasons VALUES (2025, 'https://example.com')")
            .is_err()
    );

    let rw_conn = open_sqlite_store_conn(&db_path, true).unwrap();
    let written = execute_write_query(
        &rw_conn,
        true,
        "INSERT INTO seasons VALUES (2025, 'https://example.com')",
    )
    .unwrap();
    assert_eq!(written.rows_affected, 1);
    assert_eq!(written.last_insert_rowid, 2025);
}