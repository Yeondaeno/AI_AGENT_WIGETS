//! Pi와 OpenClaw. 두 프로그램은 같은 형식으로 대화를 저장한다.
//!
//! Pi: `~/.pi/agent/sessions/**/*.jsonl`
//! OpenClaw: `~/.openclaw/agents/<이름>/agent/openclaw-agent.sqlite`, 예전 버전은 `sessions/*.jsonl`

use super::{contains, db_changed, guard, open_db, parse_ts, scan_lines, unzstd};
use crate::config::Config;
use crate::model::{Event, Source, Tokens};
use crate::paths;
use crate::store::Store;
use anyhow::Result;
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct Usage {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
}

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::pi_dirs(cfg) {
        for path in paths::files_with_suffix(&dir.join("sessions"), &[".jsonl"]) {
            guard(&path, errors, scan_lines(store, Source::Pi, &path, parse));
        }
    }
}

pub fn scan_openclaw(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::openclaw_dirs(cfg) {
        let Ok(agents) = std::fs::read_dir(dir.join("agents")) else { continue };
        for agent in agents.flatten().map(|e| e.path()) {
            for path in paths::files_with_suffix(&agent.join("sessions"), &[".jsonl"]) {
                guard(&path, errors, scan_lines(store, Source::OpenClaw, &path, parse));
            }
            let db = agent.join("agent/openclaw-agent.sqlite");
            if db.is_file() {
                guard(&db, errors, scan_db(store, &db));
            }
        }
    }
}

/// 같은 파일에 로그인 정보도 들어 있지만, 대화 기록 표만 읽는다.
fn scan_db(store: &Store, path: &Path) -> Result<()> {
    let Some((mut now, old)) = db_changed(store, path)? else { return Ok(()) };
    let db = open_db(path)?;
    if !super::has_table(&db, "transcript_events")? {
        return Ok(());
    }
    store.transaction(|store| {
        now.offset = old.offset; // 마지막으로 읽은 기록의 시각(밀리초)
        let mut st = db.prepare(
            "SELECT created_at, event_json, event_zstd FROM transcript_events
             WHERE created_at >= ?1 ORDER BY created_at",
        )?;
        let mut rows = st.query([old.offset as i64])?;
        while let Some(r) = rows.next()? {
            now.offset = r.get::<_, i64>(0)?.max(0) as u64;
            let line = match r.get::<_, Option<String>>(1)? {
                Some(text) => text.into_bytes(),
                None => unzstd(&r.get::<_, Vec<u8>>(2)?[..])?,
            };
            if let Some(e) = parse(&line) {
                store.add_event(Source::OpenClaw, &e)?;
            }
        }
        store.set_file_state(&path.to_string_lossy(), &now)
    })
}

pub fn parse(line: &[u8]) -> Option<Event> {
    if !contains(line, "\"usage\"") || !contains(line, "\"assistant\"") {
        return None;
    }
    let v: Value = serde_json::from_slice(line).ok()?;
    let m = &v["message"];
    if v["type"] != "message" || m["role"] != "assistant" {
        return None;
    }
    let u = Usage::deserialize(&m["usage"]).ok()?;
    let ms = m["timestamp"].as_i64().or_else(|| Some(parse_ts(v["timestamp"].as_str()?)? * 1000))?;
    Some(Event {
        // 대화를 분기하면 이전 기록이 새 파일로 복사되므로, 바뀌지 않는 내용으로 키를 만든다.
        key: format!("{ms}:{}:{}:{}", u.input, u.cache_read, u.output),
        ts: ms / 1000,
        model: m["model"].as_str().unwrap_or("unknown").into(),
        tokens: Tokens {
            input: u.input,
            cache_read: u.cache_read,
            cache_write: u.cache_write,
            output: u.output,
        },
    })
}
