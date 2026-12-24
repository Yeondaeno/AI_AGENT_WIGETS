//! Google Gemini CLI.
//!
//! 위치: `~/.gemini/tmp/<프로젝트>/chats/session-*.json(l)`.
//! 예전 버전은 파일 전체가 JSON 하나, 새 버전은 한 줄에 기록 하나다.

use super::{changed, guard, parse_ts};
use crate::config::Config;
use crate::model::{Event, Source, Tokens};
use crate::paths;
use crate::store::Store;
use anyhow::Result;
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;

/// 로그인하지 않은 것이 확실하면 true. 인증 파일은 있는지만 보고 내용은 읽지 않는다.
pub fn logged_out(cfg: &Config) -> bool {
    let keys = ["GEMINI_API_KEY", "GOOGLE_API_KEY", "GOOGLE_GENAI_USE_VERTEXAI", "GOOGLE_GENAI_USE_GCA"];
    !super::env_set(&keys)
        && paths::gemini_dirs(cfg).iter().filter_map(|tmp| tmp.parent()).all(|d| {
            // 로그인 방법을 골랐다면 인증 정보가 운영체제 보관함에 있을 수 있다.
            let settings = std::fs::read_to_string(d.join("settings.json")).unwrap_or_default();
            let files = ["oauth_creds.json", "gemini-credentials.json", ".env"];
            !files.iter().any(|f| d.join(f).exists())
                && !settings.contains("selectedType")
                && !settings.contains("selectedAuthType")
        })
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    timestamp: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    model: Option<String>,
    tokens: Option<TokensJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TokensJson {
    input: Option<u64>,
    output: Option<u64>,
    cached: Option<u64>,
    thoughts: Option<u64>,
    tool: Option<u64>,
}

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::gemini_dirs(cfg) {
        for path in paths::files_with_suffix(&dir, &[".json", ".jsonl"]) {
            if path.components().any(|c| c.as_os_str() == "chats") {
                guard(&path, errors, scan_file(store, &path));
            }
        }
    }
}

fn scan_file(store: &Store, path: &Path) -> Result<()> {
    let Some((now, _)) = changed(store, path)? else { return Ok(()) };
    let text = std::fs::read_to_string(path)?;
    store.transaction(|store| {
        for e in parse(&text) {
            store.add_event(Source::Gemini, &e)?;
        }
        store.set_file_state(&path.to_string_lossy(), &now)
    })
}

pub fn parse(text: &str) -> Vec<Event> {
    // 여러 줄로 정리된 JSON 하나인지, 줄마다 독립된 JSON인지 모두 처리한다.
    let records: Vec<Value> = match serde_json::from_str::<Value>(text) {
        Ok(v) => vec![v],
        Err(_) => text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect(),
    };
    let mut session = String::new();
    let mut out = Vec::new();
    for mut r in records {
        if let Some(id) = r.get("sessionId").and_then(Value::as_str) {
            session = id.to_string();
        }
        // 새 버전은 `$set` 기록 안에 메시지 목록 전체를 다시 쓰기도 한다. 키가 같아 중복되지 않는다.
        let nested = r.get_mut("messages").map(Value::take);
        let nested = nested.or_else(|| r.get_mut("$set")?.get_mut("messages").map(Value::take));
        match nested {
            Some(Value::Array(list)) => out.extend(list.into_iter().filter_map(|m| event(&session, m))),
            _ => out.extend(event(&session, r)),
        }
    }
    out
}

fn event(session: &str, v: Value) -> Option<Event> {
    let m: Message = serde_json::from_value(v).ok()?;
    if m.kind.as_deref() != Some("gemini") {
        return None;
    }
    let t = m.tokens?;
    // 입력에는 캐시가 포함되어 있고, 추론·도구 토큰은 따로 기록된다.
    let input = t.input.unwrap_or(0);
    let cache_read = t.cached.unwrap_or(0).min(input);
    Some(Event {
        key: format!("{session}:{}", m.id?),
        ts: parse_ts(m.timestamp.as_deref()?)?,
        model: m.model.unwrap_or_else(|| "unknown".into()),
        tokens: Tokens {
            input: input - cache_read + t.tool.unwrap_or(0),
            cache_read,
            cache_write: 0,
            output: t.output.unwrap_or(0) + t.thoughts.unwrap_or(0),
        },
    })
}
