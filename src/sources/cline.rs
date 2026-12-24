//! Cline(CLI).
//!
//! 위치: `~/.cline/data/sessions/<대화>/<대화>.messages.json`. 대화가 이어지면 파일 전체를 다시 쓴다.

use super::{changed, guard};
use crate::config::Config;
use crate::model::{Event, Source, Tokens};
use crate::paths;
use crate::store::Store;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
struct Session {
    #[serde(default)]
    messages: Vec<Message>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    id: Option<String>,
    ts: Option<i64>,
    model_info: Option<ModelInfo>,
    metrics: Option<Metrics>,
}

#[derive(Deserialize)]
struct ModelInfo {
    id: Option<String>,
}

/// 입력에는 캐시가 포함되어 있다.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Metrics {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
}

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::cline_dirs(cfg) {
        for path in paths::files_with_suffix(&dir.join("sessions"), &[".messages.json"]) {
            guard(&path, errors, scan_file(store, &path));
        }
    }
}

fn scan_file(store: &Store, path: &Path) -> Result<()> {
    let Some((now, _)) = changed(store, path)? else { return Ok(()) };
    let events = parse(&std::fs::read_to_string(path)?)?;
    store.transaction(|store| {
        for e in &events {
            store.add_event(Source::Cline, e)?;
        }
        store.set_file_state(&path.to_string_lossy(), &now)
    })
}

pub fn parse(text: &str) -> Result<Vec<Event>> {
    let s: Session = serde_json::from_str(text).context("알 수 없는 형식")?;
    let event = |m: Message| {
        let (ts, u) = (m.ts?, m.metrics?);
        Some(Event {
            key: format!("{ts}:{}", m.id?),
            ts: ts / 1000,
            model: m.model_info.and_then(|i| i.id).unwrap_or_else(|| "unknown".into()),
            tokens: Tokens {
                input: u.input_tokens.saturating_sub(u.cache_read_tokens + u.cache_write_tokens),
                cache_read: u.cache_read_tokens,
                cache_write: u.cache_write_tokens,
                output: u.output_tokens,
            },
        })
    };
    Ok(s.messages.into_iter().filter_map(event).collect())
}
