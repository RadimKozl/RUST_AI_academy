PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS seasons (
    year  INTEGER PRIMARY KEY,
    url   TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS circuits (
    circuit_id   INTEGER PRIMARY KEY,
    circuit_ref  TEXT NOT NULL UNIQUE,
    name         TEXT NOT NULL,
    location     TEXT NOT NULL,
    country      TEXT NOT NULL,
    lat          REAL NOT NULL,
    lng          REAL NOT NULL,
    alt          INTEGER,
    url          TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS races (
    race_id      INTEGER PRIMARY KEY,
    year         INTEGER NOT NULL,
    round        INTEGER NOT NULL,
    circuit_id   INTEGER NOT NULL,
    name         TEXT NOT NULL,
    date         TEXT NOT NULL,
    time         TEXT,
    url          TEXT NOT NULL,
    fp1_date     TEXT,
    fp1_time     TEXT,
    fp2_date     TEXT,
    fp2_time     TEXT,
    fp3_date     TEXT,
    fp3_time     TEXT,
    quali_date   TEXT,
    quali_time   TEXT,
    sprint_date  TEXT,
    sprint_time  TEXT,
    FOREIGN KEY (year) REFERENCES seasons(year)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (circuit_id) REFERENCES circuits(circuit_id)
        ON DELETE RESTRICT ON UPDATE CASCADE
);

CREATE TABLE IF NOT EXISTS constructors (
    constructor_id   INTEGER PRIMARY KEY,
    constructor_ref  TEXT NOT NULL UNIQUE,
    name             TEXT NOT NULL,
    nationality      TEXT NOT NULL,
    url              TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS drivers (
    driver_id    INTEGER PRIMARY KEY,
    driver_ref   TEXT NOT NULL UNIQUE,
    number       INTEGER,
    code         TEXT,
    forename     TEXT NOT NULL,
    surname      TEXT NOT NULL,
    dob          TEXT NOT NULL,
    nationality  TEXT NOT NULL,
    url          TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS status (
    status_id  INTEGER PRIMARY KEY,
    status     TEXT NOT NULL UNIQUE
);

CREATE TABLE IF NOT EXISTS results (
    result_id         INTEGER PRIMARY KEY,
    race_id           INTEGER NOT NULL,
    driver_id         INTEGER NOT NULL,
    constructor_id    INTEGER NOT NULL,
    number            INTEGER,
    grid              INTEGER NOT NULL,
    position          INTEGER,
    position_text     TEXT NOT NULL,
    position_order    INTEGER NOT NULL,
    points            REAL NOT NULL DEFAULT 0.0,
    laps              INTEGER NOT NULL,
    time              TEXT,
    milliseconds      INTEGER,
    fastest_lap       INTEGER,
    rank              INTEGER,
    fastest_lap_time  TEXT,
    fastest_lap_speed REAL,
    status_id         INTEGER NOT NULL,
    FOREIGN KEY (race_id) REFERENCES races(race_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (driver_id) REFERENCES drivers(driver_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (constructor_id) REFERENCES constructors(constructor_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (status_id) REFERENCES status(status_id)
        ON DELETE RESTRICT ON UPDATE CASCADE
);

CREATE TABLE IF NOT EXISTS sprint_results (
    result_id         INTEGER PRIMARY KEY,
    race_id           INTEGER NOT NULL,
    driver_id         INTEGER NOT NULL,
    constructor_id    INTEGER NOT NULL,
    number            INTEGER NOT NULL,
    grid              INTEGER NOT NULL,
    position          INTEGER,
    position_text     TEXT NOT NULL,
    position_order    INTEGER NOT NULL,
    points            REAL NOT NULL DEFAULT 0.0,
    laps              INTEGER NOT NULL,
    time              TEXT,
    milliseconds      INTEGER,
    fastest_lap       INTEGER,
    fastest_lap_time  TEXT,
    status_id         INTEGER NOT NULL,
    FOREIGN KEY (race_id) REFERENCES races(race_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (driver_id) REFERENCES drivers(driver_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (constructor_id) REFERENCES constructors(constructor_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (status_id) REFERENCES status(status_id)
        ON DELETE RESTRICT ON UPDATE CASCADE
);

CREATE TABLE IF NOT EXISTS constructor_results (
    constructor_results_id  INTEGER PRIMARY KEY,
    race_id                 INTEGER NOT NULL,
    constructor_id          INTEGER NOT NULL,
    points                  REAL NOT NULL DEFAULT 0.0,
    status                  TEXT,
    FOREIGN KEY (race_id) REFERENCES races(race_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (constructor_id) REFERENCES constructors(constructor_id)
        ON DELETE RESTRICT ON UPDATE CASCADE
);

CREATE TABLE IF NOT EXISTS constructor_standings (
    constructor_standings_id  INTEGER PRIMARY KEY,
    race_id                   INTEGER NOT NULL,
    constructor_id            INTEGER NOT NULL,
    points                    REAL NOT NULL DEFAULT 0.0,
    position                  INTEGER NOT NULL,
    position_text             TEXT NOT NULL,
    wins                      INTEGER NOT NULL DEFAULT 0,
    FOREIGN KEY (race_id) REFERENCES races(race_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (constructor_id) REFERENCES constructors(constructor_id)
        ON DELETE RESTRICT ON UPDATE CASCADE
);

CREATE TABLE IF NOT EXISTS driver_standings (
    driver_standings_id  INTEGER PRIMARY KEY,
    race_id              INTEGER NOT NULL,
    driver_id            INTEGER NOT NULL,
    points               REAL NOT NULL DEFAULT 0.0,
    position             INTEGER NOT NULL,
    position_text        TEXT NOT NULL,
    wins                 INTEGER NOT NULL DEFAULT 0,
    FOREIGN KEY (race_id) REFERENCES races(race_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (driver_id) REFERENCES drivers(driver_id)
        ON DELETE RESTRICT ON UPDATE CASCADE
);

CREATE TABLE IF NOT EXISTS qualifying (
    qualify_id      INTEGER PRIMARY KEY,
    race_id         INTEGER NOT NULL,
    driver_id       INTEGER NOT NULL,
    constructor_id  INTEGER NOT NULL,
    number          INTEGER NOT NULL,
    position        INTEGER NOT NULL,
    q1              TEXT,
    q2              TEXT,
    q3              TEXT,
    FOREIGN KEY (race_id) REFERENCES races(race_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (driver_id) REFERENCES drivers(driver_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (constructor_id) REFERENCES constructors(constructor_id)
        ON DELETE RESTRICT ON UPDATE CASCADE
);

CREATE TABLE IF NOT EXISTS pit_stops (
    race_id       INTEGER NOT NULL,
    driver_id     INTEGER NOT NULL,
    stop          INTEGER NOT NULL,
    lap           INTEGER NOT NULL,
    time          TEXT NOT NULL,
    duration      TEXT,
    milliseconds  INTEGER NOT NULL,
    PRIMARY KEY (race_id, driver_id, stop),
    FOREIGN KEY (race_id) REFERENCES races(race_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (driver_id) REFERENCES drivers(driver_id)
        ON DELETE RESTRICT ON UPDATE CASCADE
);

CREATE TABLE IF NOT EXISTS lap_times (
    race_id       INTEGER NOT NULL,
    driver_id     INTEGER NOT NULL,
    lap           INTEGER NOT NULL,
    position      INTEGER NOT NULL,
    time          TEXT NOT NULL,
    milliseconds  INTEGER NOT NULL,
    PRIMARY KEY (race_id, driver_id, lap),
    FOREIGN KEY (race_id) REFERENCES races(race_id)
        ON DELETE RESTRICT ON UPDATE CASCADE,
    FOREIGN KEY (driver_id) REFERENCES drivers(driver_id)
        ON DELETE RESTRICT ON UPDATE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_races_year ON races(year);
CREATE INDEX IF NOT EXISTS idx_races_circuit ON races(circuit_id);
CREATE INDEX IF NOT EXISTS idx_results_race ON results(race_id);
CREATE INDEX IF NOT EXISTS idx_results_driver ON results(driver_id);
CREATE INDEX IF NOT EXISTS idx_results_ctor ON results(constructor_id);
CREATE INDEX IF NOT EXISTS idx_results_status ON results(status_id);
CREATE INDEX IF NOT EXISTS idx_sprint_results_race ON sprint_results(race_id);
CREATE INDEX IF NOT EXISTS idx_sprint_results_driver ON sprint_results(driver_id);
CREATE INDEX IF NOT EXISTS idx_sprint_results_ctor ON sprint_results(constructor_id);
CREATE INDEX IF NOT EXISTS idx_constructor_results_race ON constructor_results(race_id);
CREATE INDEX IF NOT EXISTS idx_constructor_results_ctor ON constructor_results(constructor_id);
CREATE INDEX IF NOT EXISTS idx_constructor_standings_race ON constructor_standings(race_id);
CREATE INDEX IF NOT EXISTS idx_constructor_standings_ctor ON constructor_standings(constructor_id);
CREATE INDEX IF NOT EXISTS idx_driver_standings_race ON driver_standings(race_id);
CREATE INDEX IF NOT EXISTS idx_driver_standings_driver ON driver_standings(driver_id);
CREATE INDEX IF NOT EXISTS idx_qualifying_race ON qualifying(race_id);
CREATE INDEX IF NOT EXISTS idx_qualifying_driver ON qualifying(driver_id);
CREATE INDEX IF NOT EXISTS idx_qualifying_ctor ON qualifying(constructor_id);
CREATE INDEX IF NOT EXISTS idx_pit_stops_driver ON pit_stops(driver_id);
CREATE INDEX IF NOT EXISTS idx_lap_times_driver ON lap_times(driver_id);