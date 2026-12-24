//! GitHub Copilot CLI.
//!
//! 위치: `~/.copilot/session-state/<대화>/events.jsonl`.
//! 요청마다 `session.usage_record`가 남는다. 예전 버전은 종료할 때 남기는 합계만 있다.

use super::{changed, contains, guard, parse_ts, read_lines};
use crate::config::Config;
use crate::model::{Event, Source, Tokens};
use crate::paths;
use crate::store::Store;
use anyhow::Result;
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;

/// 입력에는 캐시가, 출력에는 추론 토큰이 포함되어 있다.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
}

impl Usage {
    fn tokens(&self) -> Tokens {
        Tokens {
            input: self.input_tokens.saturating_sub(self.cache_read_tokens + self.cache_write_tokens),
            cache_read: self.cache_read_tokens,
            cache_write: self.cache_write_tokens,
            output: self.output_tokens,
        }
    }
}

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::copilot_dirs(cfg) {
        for path in paths::files_with_suffix(&dir.join("session-state"), &["events.jsonl"]) {
            guard(&path, errors, scan_file(store, &path));
        }
    }
}

fn scan_file(store: &Store, path: &Path) -> Result<()> {
    let Some((mut now, old)) = changed(store, path)? else { return Ok(()) };
    let start = if now.size >= old.offset { old.offset } else { 0 };
    let session = path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
    // 요청별 기록이 한 번이라도 나온 대화에서는 종료 합계를 세지 않는다.
    let mut detailed = start > 0 && old.parser == "detailed";
    store.transaction(|store| {
        now.offset = read_lines(path, start, |line| {
            if contains(line, "\"session.usage_record\"") {
                if let Some(e) = parse_record(line) {
                    detailed = true;
                    store.add_event(Source::Copilot, &e)?;
                }
            } else if !detailed && contains(line, "\"session.shutdown\"") {
                for e in parse_shutdown(&session, line) {
                    store.add_event(Source::Copilot, &e)?;
                }
            }
            Ok(())
        })?;
        now.parser = if detailed { "detailed".into() } else { String::new() };
        store.set_file_state(&path.to_string_lossy(), &now)
    })
}

pub fn parse_record(line: &[u8]) -> Option<Event> {
    let v: Value = serde_json::from_slice(line).ok()?;
    let usage = (v["type"] == "session.usage_record").then(|| &v["data"]["usage"])?;
    // 분기한 대화에 복사된 기록은 원래 대화의 번호를 그대로 갖는다.
    let from = &usage["accounting"];
    Some(Event {
        key: format!("{}:{}", from["sourceSessionId"].as_str()?, from["sequence"].as_u64()?),
        ts: parse_ts(v["timestamp"].as_str()?)?,
        model: usage["model"].as_str().unwrap_or("unknown").into(),
        tokens: Usage::deserialize(usage).ok()?.tokens(),
    })
}

/// 종료할 때마다 합계가 다시 적힐 수 있어, 대화와 모델마다 가장 큰 값 하나만 남도록 키를 만든다.
pub fn parse_shutdown(session: &str, line: &[u8]) -> Vec<Event> {
    let Ok(v) = serde_json::from_slice::<Value>(line) else { return Vec::new() };
    let Some(ts) = v["timestamp"].as_str().and_then(parse_ts) else { return Vec::new() };
    let Some(models) = v["data"]["modelMetrics"].as_object() else { return Vec::new() };
    models
        .iter()
        .filter_map(|(model, m)| {
            let tokens = Usage::deserialize(&m["usage"]).ok()?.tokens();
            Some(Event { key: format!("{session}:{model}"), ts, model: model.clone(), tokens })
        })
        .collect()
}
