//! Qwen Code.
//!
//! 위치: `~/.qwen/usage/token-usage-YYYY-MM.jsonl`(요청마다 한 줄).
//! 이 파일이 생기기 전의 기록은 `projects/**/chats/*.jsonl`에서 읽는다.

use super::{contains, guard, parse_ts, scan_lines};
use crate::config::Config;
use crate::model::{Event, Source, Tokens};
use crate::paths;
use crate::store::{FileState, Store};
use anyhow::Result;
use serde::Deserialize;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    id: String,
    timestamp: String,
    model: Option<String>,
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cached_tokens: u64,
    #[serde(default)]
    total_tokens: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Chat {
    uuid: String,
    timestamp: String,
    model: Option<String>,
    usage_metadata: ChatUsage,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct ChatUsage {
    prompt_token_count: u64,
    candidates_token_count: u64,
    thoughts_token_count: u64,
    cached_content_token_count: u64,
    total_token_count: u64,
}

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::qwen_dirs(cfg) {
        let usage = paths::files_with_suffix(&dir.join("usage"), &[".jsonl"]);
        // 같은 요청이 두 곳에 있으므로, 대화 파일은 사용량 파일이 시작되기 전까지만 읽는다.
        let until = match usage_start(store, &dir, &usage) {
            Ok(t) => t,
            Err(e) => {
                guard(&dir, errors, Err(e));
                continue;
            }
        };
        for path in usage {
            guard(&path, errors, scan_lines(store, Source::Qwen, &path, parse_request));
        }
        for path in paths::files_with_suffix(&dir.join("projects"), &[".jsonl"]) {
            if path.components().any(|c| c.as_os_str() == "chats") {
                let parse = |line: &[u8]| parse_chat(line).filter(|e| e.ts < until);
                guard(&path, errors, scan_lines(store, Source::Qwen, &path, parse));
            }
        }
    }
}

/// 사용량 파일의 첫 기록 시각. 오래된 파일이 지워져도 처음 본 값을 계속 쓴다.
fn usage_start(store: &Store, dir: &Path, files: &[PathBuf]) -> Result<i64> {
    let id = format!("{}#usage-start", dir.display());
    if let Some(s) = store.file_state(&id)? {
        return Ok(s.mtime);
    }
    let Some(first) = files.first() else { return Ok(i64::MAX) };
    let mut line = Vec::new();
    BufReader::new(std::fs::File::open(first)?).read_until(b'\n', &mut line)?;
    let Some(e) = parse_request(&line) else { return Ok(i64::MAX) };
    store.set_file_state(&id, &FileState { mtime: e.ts, ..Default::default() })?;
    Ok(e.ts)
}

/// 추론 토큰이 출력에 포함됐는지는 AI마다 다르므로 전체에서 입력을 뺀다.
fn tokens(input: u64, cached: u64, output: u64, total: u64) -> Tokens {
    let cache_read = cached.min(input);
    Tokens {
        input: input - cache_read,
        cache_read,
        cache_write: 0,
        output: total.saturating_sub(input).max(output),
    }
}

pub fn parse_request(line: &[u8]) -> Option<Event> {
    let r: Request = serde_json::from_slice(line).ok()?;
    Some(Event {
        key: r.id,
        ts: parse_ts(&r.timestamp)?,
        model: r.model.unwrap_or_else(|| "unknown".into()),
        tokens: tokens(r.input_tokens, r.cached_tokens, r.output_tokens, r.total_tokens),
    })
}

pub fn parse_chat(line: &[u8]) -> Option<Event> {
    if !contains(line, "\"usageMetadata\"") {
        return None;
    }
    let c: Chat = serde_json::from_slice(line).ok()?;
    let u = c.usage_metadata;
    let total = match u.total_token_count {
        0 => u.prompt_token_count + u.candidates_token_count + u.thoughts_token_count,
        t => t,
    };
    Some(Event {
        key: c.uuid,
        ts: parse_ts(&c.timestamp)?,
        model: c.model.unwrap_or_else(|| "unknown".into()),
        tokens: tokens(u.prompt_token_count, u.cached_content_token_count, u.candidates_token_count, total),
    })
}
