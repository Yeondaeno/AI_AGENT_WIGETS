//! Kimi Code(`~/.kimi-code`)와 예전 Kimi CLI(`~/.kimi`).
//!
//! 위치: `sessions/**/wire.jsonl`. 요청마다 사용량이 한 줄씩 남는다.

use super::{contains, guard, scan_lines};
use crate::config::Config;
use crate::model::{Event, Source, Tokens};
use crate::paths;
use crate::store::Store;
use serde::Deserialize;
use serde_json::Value;

/// 두 버전은 같은 값을 다른 이름으로 적는다.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Usage {
    #[serde(rename = "inputOther", alias = "input_other")]
    input: u64,
    output: u64,
    #[serde(rename = "inputCacheRead", alias = "input_cache_read")]
    cache_read: u64,
    #[serde(rename = "inputCacheCreation", alias = "input_cache_creation")]
    cache_write: u64,
}

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::kimi_dirs(cfg) {
        for path in paths::files_with_suffix(&dir.join("sessions"), &["wire.jsonl"]) {
            guard(&path, errors, scan_lines(store, Source::Kimi, &path, parse));
        }
    }
}

pub fn parse(line: &[u8]) -> Option<Event> {
    if !contains(line, "\"usage.record\"") && !contains(line, "\"token_usage\"") {
        return None;
    }
    let v: Value = serde_json::from_slice(line).ok()?;
    let (seconds, model, usage) = if v["type"] == "usage.record" {
        (v["time"].as_f64()? / 1000.0, v["model"].as_str(), &v["usage"])
    } else if v["message"]["type"] == "StatusUpdate" {
        (v["timestamp"].as_f64()?, None, &v["message"]["payload"]["token_usage"])
    } else {
        return None;
    };
    let u = Usage::deserialize(usage).ok()?;
    let tokens =
        Tokens { input: u.input, cache_read: u.cache_read, cache_write: u.cache_write, output: u.output };
    Some(Event {
        // 새 버전으로 옮기거나 대화를 복사해도 같은 키가 되도록 내용으로 만든다.
        key: format!("{}:{}:{}:{}", seconds as i64, tokens.input, tokens.cache_read, tokens.output),
        ts: seconds as i64,
        model: model.unwrap_or("kimi").into(),
        tokens,
    })
}
