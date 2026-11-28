use std::fs;
use std::path::Path;

use import_data::{open_and_init_db, run_import};
use tempfile::TempDir;

fn write_minimal_f1_csvs(dir: &Path) {
    fs::write(
        dir.join("seasons.csv"),
        "year,url\n\
         2009,http://example.com/2009\n\
         2021,http://example.com/2021\n",
    )
    .unwrap();
    fs::write(
        dir.join("circuits.csv"),
        "circuitId,circuitRef,name,location,country,lat,lng,alt,url\n\
         1,albert_park,Albert Park Grand Prix Circuit,Melbourne,Australia,-37.8497,144.968,10,http://example.com\n",
    )
    .unwrap();
    fs::write(
        dir.join("races.csv"),
        "raceId,year,round,circuitId,name,date,time,url,fp1_date,fp1_time,fp2_date,fp2_time,fp3_date,fp3_time,quali_date,quali_time,sprint_date,sprint_time\n\
         18,2009,1,1,Australian Grand Prix,2009-03-29,06:00:00,http://example.com,\\N,\\N,\\N,\\N,\\N,\\N,\\N,\\N,\\N,\\N\n\
         841,2021,1,1,Australian Grand Prix,2021-03-21,05:00:00,http://example.com,\\N,\\N,\\N,\\N,\\N,\\N,\\N,\\N,\\N,\\N\n",
    )
    .unwrap();
    fs::write(
        dir.join("constructors.csv"),
        "constructorId,constructorRef,name,nationality,url\n\
         1,mclaren,McLaren,British,http://example.com\n",
    )
    .unwrap();
    fs::write(
        dir.join("drivers.csv"),
        "driverId,driverRef,number,code,forename,surname,dob,nationality,url\n\
         1,hamilton,44,HAM,Lewis,Hamilton,1985-01-07,British,http://example.com\n",
    )
    .unwrap();
    fs::write(
        dir.join("status.csv"),
        "statusId,status\n\
         1,Finished\n",
    )
    .unwrap();
    fs::write(
        dir.join("results.csv"),
        "resultId,raceId,driverId,constructorId,number,grid,position,positionText,positionOrder,points,laps,time,milliseconds,fastestLap,rank,fastestLapTime,fastestLapSpeed,statusId\n\
         1,18,1,1,44,1,1,1,1,25.0,58,1:34:50.616,5690616,39,2,1:27.452,218.300,1\n",
    )
    .unwrap();
    fs::write(
        dir.join("sprint_results.csv"),
        "resultId,raceId,driverId,constructorId,number,grid,position,positionText,positionOrder,points,laps,time,milliseconds,fastestLap,fastestLapTime,statusId\n\
         1,841,1,1,44,1,1,1,1,3,17,25:38.426,1538426,14,1:30.013,1\n",
    )
    .unwrap();
    fs::write(
        dir.join("constructor_results.csv"),
        "constructorResultsId,raceId,constructorId,points,status\n\
         1,18,1,25.5,\\N\n",
    )
    .unwrap();
    fs::write(
        dir.join("constructor_standings.csv"),
        "constructorStandingsId,raceId,constructorId,points,position,positionText,wins\n\
         1,18,1,25.5,1,1,1\n",
    )
    .unwrap();
    fs::write(
        dir.join("driver_standings.csv"),
        "driverStandingsId,raceId,driverId,points,position,positionText,wins\n\
         1,18,1,25.0,1,1,1\n",
    )
    .unwrap();
    fs::write(
        dir.join("qualifying.csv"),
        "qualifyId,raceId,driverId,constructorId,number,position,q1,q2,q3\n\
         1,18,1,1,44,1,1:26.572,1:25.187,1:26.714\n",
    )
    .unwrap();
    fs::write(
        dir.join("pit_stops.csv"),
        "raceId,driverId,stop,lap,time,duration,milliseconds\n\
         841,1,1,1,17:05:23,26.898,26898\n",
    )
    .unwrap();
    fs::write(
        dir.join("lap_times.csv"),
        "raceId,driverId,lap,position,time,milliseconds\n\
         841,1,1,1,1:38.109,98109\n",
    )
    .unwrap();
}

#[test]
fn test_import_all_14_f1_csvs_and_foreign_keys() {
    let temp = TempDir::new().unwrap();
    let csv_dir = temp.path().join("csv");
    fs::create_dir_all(&csv_dir).unwrap();
    write_minimal_f1_csvs(&csv_dir);

    let db_path = temp.path().join("f1_test.sqlite");
    let summary = run_import(&csv_dir, &db_path).unwrap();

    assert_eq!(summary.table_counts.len(), 14);
    assert_eq!(summary.table_counts["seasons"], 2);
    assert_eq!(summary.table_counts["races"], 2);
    assert_eq!(summary.table_counts["results"], 1);
    assert_eq!(summary.table_counts["sprint_results"], 1);

    let conn = open_and_init_db(&db_path).unwrap();
    let bad_race = conn.execute(
        "INSERT INTO results (result_id, race_id, driver_id, constructor_id, number, grid, position, position_text, position_order, points, laps, time, milliseconds, fastest_lap, rank, fastest_lap_time, fastest_lap_speed, status_id)
         VALUES (999, 999999, 1, 1, 44, 1, 1, '1', 1, 25.0, 58, NULL, NULL, NULL, NULL, NULL, NULL, 1)",
        [],
    );
    assert!(
        bad_race.is_err(),
        "Foreign key constraint should reject missing race_id"
    );
}