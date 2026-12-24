//! Hermes Agent(Nous Research).
//!
//! 위치: `~/.hermes/state.db`(Windows는 `%LOCALAPPDATA%\hermes`), 프로필마다 `profiles/<이름>/state.db`.
//! 대화와 모델마다 누적값만 있으므로, 지난번보다 늘어난 만큼을 그 시각의 사용량으로 기록한다.

use super::{db_changed, guard, has_table, open_db};
use crate::config::Config;
use crate::model::{Event, Source, Tokens};
use crate::paths;
use crate::store::{FileState, Store};
use anyhow::Result;
use std::path::Path;

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::hermes_dirs(cfg) {
        let profiles = std::fs::read_dir(dir.join("profiles")).into_iter().flatten().flatten();
        for home in std::iter::once(dir).chain(profiles.map(|e| e.path())) {
            let db = home.join("state.db");
            if db.is_file() {
                guard(&db, errors, scan_db(store, &db));
            }
        }
    }
}

fn scan_db(store: &Store, path: &Path) -> Result<()> {
    let Some((now, _)) = db_changed(store, path)? else { return Ok(()) };
    let db = open_db(path)?;
    let columns = "SUM(input_tokens), SUM(cache_read_tokens), SUM(cache_write_tokens), SUM(output_tokens)";
    let sql = if has_table(&db, "session_model_usage")? {
        format!(
            "SELECT u.session_id, u.model, CAST(MAX(COALESCE(u.last_seen, s.ended_at, s.started_at)) AS INTEGER),
                {}
             FROM session_model_usage u JOIN sessions s ON s.id = u.session_id GROUP BY u.session_id, u.model",
            columns.replace("SUM(", "SUM(u.")
        )
    } else {
        format!(
            "SELECT id, COALESCE(model, 'unknown'), CAST(COALESCE(ended_at, started_at) AS INTEGER), {columns}
             FROM sessions GROUP BY id"
        )
    };
    store.transaction(|store| {
        let mut st = db.prepare(&sql)?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let n = |i| Ok::<_, rusqlite::Error>(r.get::<_, Option<i64>>(i)?.unwrap_or(0).max(0) as u64);
            let total = Tokens { input: n(3)?, cache_read: n(4)?, cache_write: n(5)?, output: n(6)? };
            let (session, model): (String, String) = (r.get(0)?, r.get(1)?);
            add_growth(store, &session, &model, r.get(2)?, total)?;
        }
        store.set_file_state(&path.to_string_lossy(), &now)
    })
}

/// 지난번 누적값과의 차이를 새 기록으로 더한다.
fn add_growth(store: &Store, session: &str, model: &str, ts: i64, total: Tokens) -> Result<()> {
    let id = format!("hermes#{session}#{model}");
    let seen = store.file_state(&id)?.unwrap_or_default();
    let last: Vec<u64> = seen.parser.split(',').filter_map(|s| s.parse().ok()).collect();
    let last = match last[..] {
        [input, cache_read, cache_write, output] => Tokens { input, cache_read, cache_write, output },
        _ => Tokens::default(),
    };
    let tokens = total.saturating_sub(last);
    if tokens.total() == 0 {
        return Ok(());
    }
    let key = format!("{session}:{model}:{}", total.total());
    store.add_event(Source::Hermes, &Event { key, ts, model: model.into(), tokens })?;
    let parser = format!("{},{},{},{}", total.input, total.cache_read, total.cache_write, total.output);
    store.set_file_state(&id, &FileState { parser, ..Default::default() })
}
