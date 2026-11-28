use std::collections::BTreeMap;
use std::fs::File;
use std::path::Path;

use anyhow::{bail, Context, Result};
use csv::ReaderBuilder;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tracing::info;

pub const SCHEMA_SQL: &str = include_str!("../schema.sql");

pub const IMPORTED_TABLES: [&str; 14] = [
    "seasons",
    "circuits",
    "races",
    "constructors",
    "drivers",
    "status",
    "results",
    "sprint_results",
    "constructor_results",
    "constructor_standings",
    "driver_standings",
    "qualifying",
    "pit_stops",
    "lap_times",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportSummary {
    pub table_counts: BTreeMap<String, i64>,
}

pub fn parse_opt_i64(s: &str) -> Result<Option<i64>> {
    let t = s.trim();
    if t.is_empty() || t == "\\N" {
        Ok(None)
    } else {
        t.parse::<i64>()
            .map(Some)
            .with_context(|| format!("Invalid integer '{t}'"))
    }
}

pub fn parse_i64(s: &str) -> Result<i64> {
    parse_opt_i64(s)?.with_context(|| "Expected non-null integer, got NULL/\\N")
}

pub fn parse_opt_f64(s: &str) -> Result<Option<f64>> {
    let t = s.trim();
    if t.is_empty() || t == "\\N" {
        Ok(None)
    } else {
        t.parse::<f64>()
            .map(Some)
            .with_context(|| format!("Invalid float '{t}'"))
    }
}

pub fn parse_f64(s: &str) -> Result<f64> {
    Ok(parse_opt_f64(s)?.unwrap_or(0.0))
}

pub fn parse_opt_str(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() || t == "\\N" {
        None
    } else {
        Some(t.to_string())
    }
}

fn open_reader(path: &Path) -> Result<csv::Reader<File>> {
    let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    Ok(ReaderBuilder::new().has_headers(true).from_reader(file))
}

pub fn open_and_init_db(db_path: &Path) -> Result<Connection> {
    if let Some(parent) = db_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create directory {}", parent.display()))?;
        }
    }

    let conn = Connection::open(db_path)
        .with_context(|| format!("Failed to open SQLite database {}", db_path.display()))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;",
    )?;
    conn.execute_batch(SCHEMA_SQL)?;
    Ok(conn)
}

pub fn import_f1_csvs(conn: &mut Connection, csv_dir: &Path) -> Result<ImportSummary> {
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    let tx = conn.transaction()?;

    // 1. seasons
    {
        let mut rdr = open_reader(&csv_dir.join("seasons.csv"))?;
        let mut stmt =
            tx.prepare("INSERT OR REPLACE INTO seasons (year, url) VALUES (?1, ?2)")?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![parse_i64(&r[0])?, r[1].trim()])?;
        }
    }

    // 2. circuits
    {
        let mut rdr = open_reader(&csv_dir.join("circuits.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO circuits
             (circuit_id, circuit_ref, name, location, country, lat, lng, alt, url)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                r[1].trim(),
                r[2].trim(),
                r[3].trim(),
                r[4].trim(),
                parse_f64(&r[5])?,
                parse_f64(&r[6])?,
                parse_opt_i64(&r[7])?,
                r[8].trim(),
            ])?;
        }
    }

    // 3. races
    {
        let mut rdr = open_reader(&csv_dir.join("races.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO races
             (race_id, year, round, circuit_id, name, date, time, url,
              fp1_date, fp1_time, fp2_date, fp2_time, fp3_date, fp3_time,
              quali_date, quali_time, sprint_date, sprint_time)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                parse_i64(&r[1])?,
                parse_i64(&r[2])?,
                parse_i64(&r[3])?,
                r[4].trim(),
                r[5].trim(),
                parse_opt_str(&r[6]),
                r[7].trim(),
                parse_opt_str(&r[8]),
                parse_opt_str(&r[9]),
                parse_opt_str(&r[10]),
                parse_opt_str(&r[11]),
                parse_opt_str(&r[12]),
                parse_opt_str(&r[13]),
                parse_opt_str(&r[14]),
                parse_opt_str(&r[15]),
                parse_opt_str(&r[16]),
                parse_opt_str(&r[17]),
            ])?;
        }
    }

    // 4. constructors
    {
        let mut rdr = open_reader(&csv_dir.join("constructors.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO constructors
             (constructor_id, constructor_ref, name, nationality, url)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                r[1].trim(),
                r[2].trim(),
                r[3].trim(),
                r[4].trim(),
            ])?;
        }
    }

    // 5. drivers
    {
        let mut rdr = open_reader(&csv_dir.join("drivers.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO drivers
             (driver_id, driver_ref, number, code, forename, surname, dob, nationality, url)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                r[1].trim(),
                parse_opt_i64(&r[2])?,
                parse_opt_str(&r[3]),
                r[4].trim(),
                r[5].trim(),
                r[6].trim(),
                r[7].trim(),
                r[8].trim(),
            ])?;
        }
    }

    // 6. status
    {
        let mut rdr = open_reader(&csv_dir.join("status.csv"))?;
        let mut stmt =
            tx.prepare("INSERT OR REPLACE INTO status (status_id, status) VALUES (?1, ?2)")?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![parse_i64(&r[0])?, r[1].trim()])?;
        }
    }

    // 7. results
    {
        let mut rdr = open_reader(&csv_dir.join("results.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO results
             (result_id, race_id, driver_id, constructor_id, number, grid, position,
              position_text, position_order, points, laps, time, milliseconds,
              fastest_lap, rank, fastest_lap_time, fastest_lap_speed, status_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                parse_i64(&r[1])?,
                parse_i64(&r[2])?,
                parse_i64(&r[3])?,
                parse_opt_i64(&r[4])?,
                parse_i64(&r[5])?,
                parse_opt_i64(&r[6])?,
                r[7].trim(),
                parse_i64(&r[8])?,
                parse_f64(&r[9])?,
                parse_i64(&r[10])?,
                parse_opt_str(&r[11]),
                parse_opt_i64(&r[12])?,
                parse_opt_i64(&r[13])?,
                parse_opt_i64(&r[14])?,
                parse_opt_str(&r[15]),
                parse_opt_f64(&r[16])?,
                parse_i64(&r[17])?,
            ])?;
        }
    }

    // 8. sprint_results
    {
        let mut rdr = open_reader(&csv_dir.join("sprint_results.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO sprint_results
             (result_id, race_id, driver_id, constructor_id, number, grid, position,
              position_text, position_order, points, laps, time, milliseconds,
              fastest_lap, fastest_lap_time, status_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                parse_i64(&r[1])?,
                parse_i64(&r[2])?,
                parse_i64(&r[3])?,
                parse_i64(&r[4])?,
                parse_i64(&r[5])?,
                parse_opt_i64(&r[6])?,
                r[7].trim(),
                parse_i64(&r[8])?,
                parse_f64(&r[9])?,
                parse_i64(&r[10])?,
                parse_opt_str(&r[11]),
                parse_opt_i64(&r[12])?,
                parse_opt_i64(&r[13])?,
                parse_opt_str(&r[14]),
                parse_i64(&r[15])?,
            ])?;
        }
    }

    // 9. constructor_results
    {
        let mut rdr = open_reader(&csv_dir.join("constructor_results.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO constructor_results
             (constructor_results_id, race_id, constructor_id, points, status)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                parse_i64(&r[1])?,
                parse_i64(&r[2])?,
                parse_f64(&r[3])?,
                parse_opt_str(&r[4]),
            ])?;
        }
    }

    // 10. constructor_standings
    {
        let mut rdr = open_reader(&csv_dir.join("constructor_standings.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO constructor_standings
             (constructor_standings_id, race_id, constructor_id, points, position, position_text, wins)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                parse_i64(&r[1])?,
                parse_i64(&r[2])?,
                parse_f64(&r[3])?,
                parse_i64(&r[4])?,
                r[5].trim(),
                parse_i64(&r[6])?,
            ])?;
        }
    }

    // 11. driver_standings
    {
        let mut rdr = open_reader(&csv_dir.join("driver_standings.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO driver_standings
             (driver_standings_id, race_id, driver_id, points, position, position_text, wins)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                parse_i64(&r[1])?,
                parse_i64(&r[2])?,
                parse_f64(&r[3])?,
                parse_i64(&r[4])?,
                r[5].trim(),
                parse_i64(&r[6])?,
            ])?;
        }
    }

    // 12. qualifying
    {
        let mut rdr = open_reader(&csv_dir.join("qualifying.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO qualifying
             (qualify_id, race_id, driver_id, constructor_id, number, position, q1, q2, q3)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                parse_i64(&r[1])?,
                parse_i64(&r[2])?,
                parse_i64(&r[3])?,
                parse_i64(&r[4])?,
                parse_i64(&r[5])?,
                parse_opt_str(&r[6]),
                parse_opt_str(&r[7]),
                parse_opt_str(&r[8]),
            ])?;
        }
    }

    // 13. pit_stops
    {
        let mut rdr = open_reader(&csv_dir.join("pit_stops.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO pit_stops
             (race_id, driver_id, stop, lap, time, duration, milliseconds)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                parse_i64(&r[1])?,
                parse_i64(&r[2])?,
                parse_i64(&r[3])?,
                r[4].trim(),
                parse_opt_str(&r[5]),
                parse_i64(&r[6])?,
            ])?;
        }
    }

    // 14. lap_times
    {
        let mut rdr = open_reader(&csv_dir.join("lap_times.csv"))?;
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO lap_times
             (race_id, driver_id, lap, position, time, milliseconds)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for rec in rdr.records() {
            let r = rec?;
            stmt.execute(params![
                parse_i64(&r[0])?,
                parse_i64(&r[1])?,
                parse_i64(&r[2])?,
                parse_i64(&r[3])?,
                r[4].trim(),
                parse_i64(&r[5])?,
            ])?;
        }
    }

    tx.commit()?;

    let fk_err: Option<String> = conn
        .query_row("PRAGMA foreign_key_check", [], |row| row.get(0))
        .optional()?;
    if let Some(table) = fk_err {
        bail!("Foreign key violation in table '{table}'");
    }

    let mut table_counts = BTreeMap::new();
    for table in IMPORTED_TABLES {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        let count: i64 = conn.query_row(&sql, [], |row| row.get(0))?;
        table_counts.insert(table.to_string(), count);
    }

    info!(?table_counts, "F1 CSV import completed and verified");
    Ok(ImportSummary { table_counts })
}

pub fn run_import(csv_dir: &Path, db_path: &Path) -> Result<ImportSummary> {
    let mut conn = open_and_init_db(db_path)?;
    import_f1_csvs(&mut conn, csv_dir)
}