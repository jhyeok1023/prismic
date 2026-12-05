use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params_from_iter, types::Value};

use crate::{
    BestRecord, BestRecords, ChartSha256, ClearLamp, JUDGMENT_KIND_COUNT, JudgmentCounts,
    PlayRecord,
};

const SCHEMA_VERSION: i64 = 1;
const JUDGMENT_COLUMNS: [&str; JUDGMENT_KIND_COUNT] =
    ["pgreat", "great", "good", "bad", "poor", "empty_poor"];

#[derive(Debug)]
pub enum RecordError {
    Sqlite(rusqlite::Error),
    /// 이 버전이 모르는(더 새) 스키마다.
    UnknownSchema(i64),
    /// 저장된 램프 번호를 모른다.
    UnknownLamp(i64),
}

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sqlite(error) => write!(f, "record database: {error}"),
            Self::UnknownSchema(version) => {
                write!(
                    f,
                    "record database schema {version} is newer than this build"
                )
            }
            Self::UnknownLamp(code) => write!(f, "record database has unknown clear lamp {code}"),
        }
    }
}

impl std::error::Error for RecordError {}

impl From<rusqlite::Error> for RecordError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

/// 플레이 기록 DB. 플레이 이력(`plays`)과 차트별 최고 기록(`best`)을 둔다.
pub struct RecordDb {
    connection: Connection,
}

impl RecordDb {
    /// 파일이 없으면 만들고 스키마를 준비한다.
    ///
    /// # Errors
    ///
    /// 파일을 열지 못하거나 이 버전이 모르는 스키마면 에러를 돌려준다.
    pub fn open(path: &Path) -> Result<Self, RecordError> {
        Self::prepare(Connection::open(path)?)
    }

    /// 테스트용 메모리 DB.
    ///
    /// # Errors
    ///
    /// SQLite를 열지 못하면 에러를 돌려준다.
    pub fn open_in_memory() -> Result<Self, RecordError> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(connection: Connection) -> Result<Self, RecordError> {
        let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        match version {
            0 => connection.execute_batch(&schema_sql())?,
            SCHEMA_VERSION => {}
            newer => return Err(RecordError::UnknownSchema(newer)),
        }
        Ok(Self { connection })
    }

    /// 모든 차트의 최고 기록.
    ///
    /// # Errors
    ///
    /// 읽기에 실패하거나 모르는 램프 번호가 있으면 에러를 돌려준다.
    pub fn load_best(&self) -> Result<BestRecords, RecordError> {
        let mut statement = self.connection.prepare(&format!(
            "SELECT chart_sha256, {} FROM best",
            best_columns()
        ))?;
        let mut rows = statement.query([])?;
        let mut records = BestRecords::new();
        while let Some(row) = rows.next()? {
            let sha256: ChartSha256 = row.get(0)?;
            records.insert(sha256, best_of_row(row, 1)?);
        }
        Ok(records)
    }

    /// 플레이를 이력에 넣고 그 차트의 최고 기록을 갱신한다. 둘은 한 트랜잭션이다.
    ///
    /// # Errors
    ///
    /// 쓰기에 실패하면 에러를 돌려주고 아무것도 바꾸지 않는다.
    pub fn save(&mut self, play: &PlayRecord) -> Result<BestRecord, RecordError> {
        let transaction = self.connection.transaction()?;
        transaction.execute(&insert_play_sql(), params_from_iter(play_values(play)))?;
        let previous = transaction
            .query_row(
                &format!(
                    "SELECT {} FROM best WHERE chart_sha256 = ?1",
                    best_columns()
                ),
                [&play.chart_sha256[..]],
                |row| Ok(best_of_row(row, 0)),
            )
            .optional()?
            .transpose()?;
        let best = BestRecord::merged(previous.as_ref(), play);
        transaction.execute(
            &insert_best_sql(),
            params_from_iter(best_values(&play.chart_sha256, &best)),
        )?;
        transaction.commit()?;
        Ok(best)
    }

    #[cfg(test)]
    pub(crate) fn connection_for_tests(&self) -> &Connection {
        &self.connection
    }
}

fn judgment_columns(prefix: &str) -> impl Iterator<Item = String> + '_ {
    JUDGMENT_COLUMNS
        .iter()
        .map(move |name| format!("{prefix}{name}"))
}

fn play_columns() -> Vec<String> {
    let mut columns: Vec<String> = [
        "chart_sha256",
        "played_at_unix_ms",
        "random_seed",
        "lamp",
        "aborted",
        "ex_score",
        "max_combo",
        "miss_count",
        "note_count",
        "gauge_percent",
    ]
    .iter()
    .map(|&name| name.to_owned())
    .collect();
    columns.extend(judgment_columns(""));
    columns.extend(judgment_columns("early_"));
    columns.extend(judgment_columns("late_"));
    columns
}

/// `chart_sha256`을 뺀 `best` 열. `best_of_row`가 이 순서로 읽는다.
fn best_column_list() -> Vec<String> {
    let mut columns = vec![String::from("lamp"), String::from("ex_score")];
    columns.extend(judgment_columns("ex_score_"));
    columns.extend(
        [
            "max_combo",
            "note_count",
            "miss_count",
            "play_count",
            "clear_count",
        ]
        .iter()
        .map(|&name| name.to_owned()),
    );
    columns
}

fn best_columns() -> String {
    best_column_list().join(", ")
}

fn column_definitions(columns: &[String], nullable: &[&str]) -> String {
    columns
        .iter()
        .map(|name| match name.as_str() {
            "chart_sha256" => format!("{name} BLOB NOT NULL"),
            "gauge_percent" => format!("{name} REAL NOT NULL"),
            _ if nullable.contains(&name.as_str()) => format!("{name} INTEGER"),
            _ => format!("{name} INTEGER NOT NULL"),
        })
        .collect::<Vec<_>>()
        .join(",\n    ")
}

fn schema_sql() -> String {
    let mut best = vec![String::from("chart_sha256")];
    best.extend(best_column_list());
    format!(
        "BEGIN;
CREATE TABLE plays (
    id INTEGER PRIMARY KEY,
    {}
);
CREATE INDEX plays_by_chart ON plays (chart_sha256);
CREATE TABLE best (
    {},
    PRIMARY KEY (chart_sha256)
);
PRAGMA user_version = {SCHEMA_VERSION};
COMMIT;",
        column_definitions(&play_columns(), &[]),
        column_definitions(&best, &["miss_count"]),
    )
}

fn placeholders(count: usize) -> String {
    (1..=count)
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn insert_play_sql() -> String {
    let columns = play_columns();
    format!(
        "INSERT INTO plays ({}) VALUES ({})",
        columns.join(", "),
        placeholders(columns.len())
    )
}

fn insert_best_sql() -> String {
    let count = best_column_list().len() + 1;
    format!(
        "INSERT OR REPLACE INTO best (chart_sha256, {}) VALUES ({})",
        best_columns(),
        placeholders(count)
    )
}

fn integer(value: u32) -> Value {
    Value::Integer(i64::from(value))
}

fn play_values(play: &PlayRecord) -> Vec<Value> {
    let mut values = vec![
        Value::Blob(play.chart_sha256.to_vec()),
        Value::Integer(play.played_at_unix_ms),
        // SQLite 정수는 부호 있는 64비트라 비트를 그대로 옮긴다. 읽는 쪽은 `as u64`로 되돌린다.
        Value::Integer(play.random_seed as i64),
        Value::Integer(play.lamp.code()),
        Value::Integer(i64::from(play.aborted)),
        integer(play.ex_score),
        integer(play.max_combo),
        integer(play.miss_count),
        integer(play.note_count),
        Value::Real(play.gauge_percent),
    ];
    let JudgmentCounts { total, early, late } = &play.judgments;
    for counts in [total, early, late] {
        values.extend(counts.iter().copied().map(integer));
    }
    values
}

fn best_values(sha256: &ChartSha256, best: &BestRecord) -> Vec<Value> {
    let mut values = vec![
        Value::Blob(sha256.to_vec()),
        Value::Integer(best.lamp.code()),
        integer(best.ex_score),
    ];
    values.extend(best.ex_score_counts.iter().copied().map(integer));
    values.extend([
        integer(best.max_combo),
        integer(best.note_count),
        best.miss_count.map_or(Value::Null, integer),
        integer(best.play_count),
        integer(best.clear_count),
    ]);
    values
}

fn best_of_row(row: &Row<'_>, first: usize) -> Result<BestRecord, RecordError> {
    let lamp_code: i64 = row.get(first)?;
    let lamp = ClearLamp::from_code(lamp_code).ok_or(RecordError::UnknownLamp(lamp_code))?;
    let mut ex_score_counts = [0; JUDGMENT_KIND_COUNT];
    let counts_start = first + 2;
    for (offset, count) in ex_score_counts.iter_mut().enumerate() {
        *count = row.get(counts_start + offset)?;
    }
    let rest = counts_start + JUDGMENT_KIND_COUNT;
    Ok(BestRecord {
        lamp,
        ex_score: row.get(first + 1)?,
        ex_score_counts,
        max_combo: row.get(rest)?,
        note_count: row.get(rest + 1)?,
        miss_count: row.get(rest + 2)?,
        play_count: row.get(rest + 3)?,
        clear_count: row.get(rest + 4)?,
    })
}
