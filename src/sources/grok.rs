//! Grok Build(xAI의 CLI).
//!
//! 위치: `~/.grok/sessions/<폴더>/<대화>/usage.json`. 차례마다 모델별 사용량이 있다.

use super::{changed, guard, parse_ts};
use crate::config::Config;
use crate::model::{Event, Source, Tokens};
use crate::paths;
use crate::store::Store;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    session_id: String,
    #[serde(default)]
    turns: Vec<Turn>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Turn {
    turn_number: u64,
    ended_at: Option<String>,
    #[serde(default)]
    model_usage: BTreeMap<String, Usage>,
}

/// 입력에는 캐시가, 출력에는 추론 토큰이 포함되어 있다.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    cached_read_tokens: u64,
    cache_creation_tokens: u64,
}

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::grok_dirs(cfg) {
        for path in paths::files_with_suffix(&dir.join("sessions"), &["usage.json"]) {
            guard(&path, errors, scan_file(store, &path));
        }
    }
}

fn scan_file(store: &Store, path: &Path) -> Result<()> {
    let Some((now, _)) = changed(store, path)? else { return Ok(()) };
    let events = parse(&std::fs::read_to_string(path)?)?;
    store.transaction(|store| {
        for e in &events {
            store.add_event(Source::Grok, e)?;
        }
        store.set_file_state(&path.to_string_lossy(), &now)
    })
}

pub fn parse(text: &str) -> Result<Vec<Event>> {
    let s: Session = serde_json::from_str(text).context("알 수 없는 형식")?;
    let mut out = Vec::new();
    for t in s.turns {
        let Some(ts) = t.ended_at.as_deref().and_then(parse_ts) else { continue };
        for (model, u) in t.model_usage {
            out.push(Event {
                key: format!("{}:{}:{model}", s.session_id, t.turn_number),
                ts,
                tokens: Tokens {
                    input: u.input_tokens.saturating_sub(u.cached_read_tokens + u.cache_creation_tokens),
                    cache_read: u.cached_read_tokens,
                    cache_write: u.cache_creation_tokens,
                    output: u.output_tokens,
                },
                model,
            });
        }
    }
    Ok(out)
}
