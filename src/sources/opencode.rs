//! OpenCode(CLI·데스크톱 앱)와, 여기서 갈라져 나와 형식이 같은 Kilo Code.
//!
//! 위치: `~/.local/share/opencode/opencode*.db`(SQLite) 또는 예전 버전의 `storage/message/**/*.json`.
//! Kilo Code는 `~/.local/share/kilo/kilo*.db`.

use super::{changed, guard, has_table, open_db};
use crate::config::Config;
use crate::model::{Event, Source, Tokens};
use crate::paths;
use crate::store::Store;
use anyhow::Result;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct Message {
    #[serde(rename = "modelID")]
    model_id: Option<String>,
    #[serde(rename = "providerID")]
    provider_id: Option<String>,
    /// 2.x 형식
    model: Option<ModelRef>,
    time: Option<Time>,
    tokens: Option<TokensJson>,
}

#[derive(Deserialize)]
struct ModelRef {
    id: Option<String>,
    #[serde(rename = "providerID")]
    provider_id: Option<String>,
}

#[derive(Deserialize)]
struct Time {
    created: Option<f64>,
    completed: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TokensJson {
    input: f64,
    output: f64,
    reasoning: f64,
    cache: Cache,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Cache {
    read: f64,
    write: f64,
}

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    scan_dirs(store, Source::OpenCode, paths::opencode_dirs(cfg), errors);
}

pub fn scan_kilo(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    scan_dirs(store, Source::Kilo, paths::kilo_dirs(cfg), errors);
}

fn scan_dirs(store: &Store, source: Source, dirs: Vec<PathBuf>, errors: &mut Vec<String>) {
    for dir in dirs {
        for path in paths::files_with_suffix(&dir.join("storage/message"), &[".json"]) {
            guard(&path, errors, scan_json(store, source, &path));
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for path in rd.flatten().map(|e| e.path()) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with(source.id()) && name.ends_with(".db") {
                guard(&path, errors, scan_db(store, source, &path));
            }
        }
    }
}

fn scan_json(store: &Store, source: Source, path: &Path) -> Result<()> {
    let Some((now, _)) = changed(store, path)? else { return Ok(()) };
    let data = std::fs::read_to_string(path)?;
    store.transaction(|store| {
        if let Some(e) = parse(&data) {
            store.add_event(source, &e)?;
        }
        store.set_file_state(&path.to_string_lossy(), &now)
    })
}

/// 원본 DB는 읽기 전용으로 열고, 마지막으로 본 갱신 시각 이후의 메시지만 읽는다.
fn scan_db(store: &Store, source: Source, path: &Path) -> Result<()> {
    let db = open_db(path)?;
    for table in ["message", "session_message"] {
        if !has_table(&db, table)? {
            continue;
        }
        let id = format!("{}#{table}", path.display());
        let mut state = store.file_state(&id)?.unwrap_or_default();
        store.transaction(|store| {
            let mut st = db.prepare(&format!(
                "SELECT time_updated, data FROM {table} WHERE time_updated >= ?1 ORDER BY time_updated"
            ))?;
            let mut rows = st.query([state.mtime])?;
            while let Some(r) = rows.next()? {
                state.mtime = r.get(0)?;
                if let Some(e) = parse(&r.get::<_, String>(1)?) {
                    store.add_event(source, &e)?;
                }
            }
            store.set_file_state(&id, &state)
        })?;
    }
    Ok(())
}

pub fn parse(data: &str) -> Option<Event> {
    let m: Message = serde_json::from_str(data).ok()?;
    let (created, _) = (m.time.as_ref()?.created?, m.time.as_ref()?.completed?);
    let (model, provider) = match m.model {
        Some(r) => (r.id, r.provider_id),
        None => (m.model_id, m.provider_id),
    };
    // 이 제공자는 내부에서 Claude Code를 실행하므로 Claude 쪽에서 이미 센다.
    if provider.as_deref() == Some("claude-agent") {
        return None;
    }
    let t = m.tokens?;
    let n = |f: f64| f.max(0.0) as u64;
    let tokens = Tokens {
        input: n(t.input),
        cache_read: n(t.cache.read),
        cache_write: n(t.cache.write),
        output: n(t.output) + n(t.reasoning),
    };
    // 분기나 2.x 이전 과정에서 ID가 달라질 수 있어, 바뀌지 않는 내용으로 키를 만든다.
    Some(Event {
        key: format!("{created}:{}:{}:{}", tokens.input, tokens.cache_read, tokens.output),
        ts: (created / 1000.0) as i64,
        model: model.unwrap_or_else(|| "unknown".into()),
        tokens,
    })
}
