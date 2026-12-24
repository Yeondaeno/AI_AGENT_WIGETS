//! Claude Code(CLI·데스크톱 Code 탭·IDE)와 Cowork.
//!
//! 위치: `~/.claude/projects/**/*.jsonl`. 한 줄이 메시지 하나다.

use super::{changed, contains, guard, parse_ts, read_lines};
use crate::config::Config;
use crate::model::{Event, Source, Tokens};
use crate::paths;
use crate::store::{Store, local_midnight};
use anyhow::Result;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    uuid: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<UsageJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct UsageJson {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
}

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::claude_dirs(cfg) {
        scan_projects(store, Source::ClaudeCode, &dir.join("projects"), errors);
    }
}

pub fn scan_cowork(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::cowork_project_dirs(cfg) {
        scan_projects(store, Source::Cowork, &dir, errors);
    }
}

fn scan_projects(store: &Store, source: Source, dir: &Path, errors: &mut Vec<String>) {
    for path in paths::files_with_suffix(dir, &[".jsonl"]) {
        guard(&path, errors, scan_file(store, source, &path));
    }
}

fn scan_file(store: &Store, source: Source, path: &Path) -> Result<()> {
    let Some((mut now, old)) = changed(store, path)? else { return Ok(()) };
    // 파일이 줄었다면 새로 쓰인 것이므로 처음부터 읽는다. 키가 같으면 중복되지 않는다.
    let start = if now.size < old.offset { 0 } else { old.offset };
    store.transaction(|store| {
        now.offset = read_lines(path, start, |line| {
            if let Some(e) = parse_line(line) {
                store.add_event(source, &e)?;
            }
            Ok(())
        })?;
        store.set_file_state(&path.to_string_lossy(), &now)
    })
}

pub fn parse_line(line: &[u8]) -> Option<Event> {
    if !contains(line, "\"usage\"") || !contains(line, "\"assistant\"") {
        return None;
    }
    let l: Line = serde_json::from_slice(line).ok()?;
    if l.kind.as_deref() != Some("assistant") {
        return None;
    }
    let m = l.message?;
    let u = m.usage?;
    // 이어하기·분기·하위 에이전트로 같은 응답이 여러 파일에 복사될 수 있다.
    let key = match (&m.id, &l.request_id) {
        (Some(id), req) => format!("{id}:{}", req.as_deref().unwrap_or("")),
        (None, _) => l.uuid?,
    };
    Some(Event {
        key,
        ts: parse_ts(l.timestamp.as_deref()?)?,
        model: m.model.unwrap_or_else(|| "unknown".into()),
        tokens: Tokens {
            input: u.input_tokens.unwrap_or(0),
            cache_read: u.cache_read_input_tokens.unwrap_or(0),
            cache_write: u.cache_creation_input_tokens.unwrap_or(0),
            output: u.output_tokens.unwrap_or(0),
        },
    })
}

/// `stats-cache.json`: Claude Code가 `/usage` 통계용으로 보관하는 누적 합계.
/// 30일이 지나 지워진 로그의 합계도 여기에는 남아 있다.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatsCache {
    last_computed_date: Option<String>,
    #[serde(default)]
    model_usage: HashMap<String, StatsModel>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct StatsModel {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
}

/// 통계 파일의 합계에서 장부에 이미 있는 같은 기간의 사용량을 뺀 나머지.
pub fn recovered(store: &Store, cfg: &Config) -> Result<Tokens> {
    let mut stats = Tokens::default();
    let mut until = None;
    for dir in paths::claude_dirs(cfg) {
        let Ok(text) = std::fs::read_to_string(dir.join("stats-cache.json")) else { continue };
        let Ok(s) = serde_json::from_str::<StatsCache>(&text) else { continue };
        let Some(date) = s
            .last_computed_date
            .and_then(|d| chrono::NaiveDate::parse_from_str(d.get(..10)?, "%Y-%m-%d").ok())
        else {
            continue;
        };
        // 날짜 경계가 애매하면 적게 잡히는 쪽(더 늦은 시각까지 빼기)을 택한다.
        until = until.max(Some(local_midnight(date + chrono::Days::new(2))));
        for m in s.model_usage.values() {
            stats += Tokens {
                input: m.input_tokens,
                cache_read: m.cache_read_input_tokens,
                cache_write: m.cache_creation_input_tokens,
                output: m.output_tokens,
            };
        }
    }
    match until {
        Some(t) => Ok(stats.saturating_sub(store.total_before(Source::ClaudeCode, t)?)),
        None => Ok(Tokens::default()),
    }
}
