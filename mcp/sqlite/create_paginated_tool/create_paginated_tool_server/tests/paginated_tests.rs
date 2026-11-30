use create_paginated_tool_server::{
    execute_paginated_query, open_sqlite_readonly, validate_read_only_sql,
};
use rusqlite::Connection;
use tempfile::TempDir;

#[test]
fn test_paginated_query_pages_and_has_more() {
    let temp = TempDir::new().unwrap();
    let db_path = temp.path().join("f1_paged.sqlite");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE circuits (circuit_id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             INSERT INTO circuits VALUES (1, 'Monza');
             INSERT INTO circuits VALUES (2, 'Silverstone');
             INSERT INTO circuits VALUES (3, 'Suzuka');
             INSERT INTO circuits VALUES (4, 'Interlagos');
             INSERT INTO circuits VALUES (5, 'Spa');",
        )
        .unwrap();
    }

    assert!(validate_read_only_sql("UPDATE circuits SET name = 'X'").is_err());

    let conn = open_sqlite_readonly(&db_path).unwrap();

    let page1 = execute_paginated_query(
        &conn,
        "SELECT circuit_id, name FROM circuits ORDER BY circuit_id",
        Some(1),
        Some(2),
    )
    .unwrap();
    assert_eq!(page1.row_count, 2);
    assert!(page1.has_more);
    assert_eq!(page1.next_page, Some(2));
    assert_eq!(page1.rows[0]["name"], "Monza");

    let page3 = execute_paginated_query(
        &conn,
        "SELECT circuit_id, name FROM circuits ORDER BY circuit_id",
        Some(3),
        Some(2),
    )
    .unwrap();
    assert_eq!(page3.row_count, 1);
    assert!(!page3.has_more);
    assert_eq!(page3.next_page, None);
    assert_eq!(page3.rows[0]["name"], "Spa");
}