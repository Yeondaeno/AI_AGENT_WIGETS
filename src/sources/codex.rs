//! OpenAI Codex(CLI·데스크톱 앱·IDE).
//!
//! 위치: `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` 및 `archived_sessions/`.
//! `token_count` 이벤트에 누적 토큰과 요금제 한도가 함께 들어 있다.

use super::{changed, contains, guard, lines, parse_ts, read_lines, read_zst};
use crate::config::Config;
use crate::format::window_label;
use crate::model::{Event, Limit, Source, Tokens};
use crate::paths;
use crate::store::Store;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// 로그인하지 않은 것이 확실하면 true. 인증 파일은 있는지만 보고 내용은 읽지 않는다.
pub fn logged_out(cfg: &Config) -> bool {
    // 로그인 정보를 다른 곳에 두거나 다른 서비스에 연결하면 파일만으로는 알 수 없다.
    let elsewhere = ["cli_auth_credentials_store", "model_provider"];
    !super::env_set(&["OPENAI_API_KEY", "CODEX_API_KEY"])
        && paths::codex_dirs(cfg).iter().all(|d| {
            let config = std::fs::read_to_string(d.join("config.toml")).unwrap_or_default();
            !d.join("auth.json").exists() && !elsewhere.iter().any(|k| config.contains(k))
        })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Raw {
    input_tokens: i64,
    cached_input_tokens: i64,
    cache_write_input_tokens: i64,
    output_tokens: i64,
    reasoning_output_tokens: i64,
}

impl Raw {
    fn minus(self, o: Raw) -> Raw {
        Raw {
            input_tokens: self.input_tokens - o.input_tokens,
            cached_input_tokens: self.cached_input_tokens - o.cached_input_tokens,
            cache_write_input_tokens: self.cache_write_input_tokens - o.cache_write_input_tokens,
            output_tokens: self.output_tokens - o.output_tokens,
            reasoning_output_tokens: self.reasoning_output_tokens - o.reasoning_output_tokens,
        }
    }

    fn is_non_negative(&self) -> bool {
        self.input_tokens >= 0 && self.cached_input_tokens >= 0 && self.output_tokens >= 0
    }

    /// Codex의 입력에는 캐시가, 출력에는 추론이 이미 포함되어 있다.
    fn tokens(self) -> Tokens {
        let pos = |n: i64| n.max(0) as u64;
        let input = pos(self.input_tokens);
        let cache_read = pos(self.cached_input_tokens).min(input);
        let cache_write = pos(self.cache_write_input_tokens).min(input - cache_read);
        Tokens {
            input: input - cache_read - cache_write,
            cache_read,
            cache_write,
            output: pos(self.output_tokens),
        }
    }
}

#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    payload: Payload,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Payload {
    #[serde(rename = "type")]
    kind: Option<String>,
    id: Option<String>,
    forked_from_id: Option<String>,
    model: Option<String>,
    info: Option<Info>,
    rate_limits: Option<RateLimits>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Info {
    total_token_usage: Option<Raw>,
    last_token_usage: Option<Raw>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RateLimits {
    limit_id: Option<String>,
    limit_name: Option<String>,
    primary: Option<Window>,
    secondary: Option<Window>,
}

#[derive(Deserialize)]
struct Window {
    used_percent: f64,
    window_minutes: Option<i64>,
    resets_at: Option<i64>,
    /// 2025년 초기 버전 형식
    resets_in_seconds: Option<i64>,
}

/// 파일을 이어 읽을 때 필요한 상태.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Parser {
    root: Option<String>,
    model: Option<String>,
    prev: Option<Raw>,
}

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    for dir in paths::codex_dirs(cfg) {
        let mut files = Vec::new();
        for sub in ["sessions", "archived_sessions"] {
            files.extend(paths::files_with_suffix(&dir.join(sub), &[".jsonl", ".jsonl.zst"]));
        }
        // 파일명이 시작 시각순이므로, 분기된 대화보다 원본 대화를 먼저 읽게 된다.
        files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        for path in files {
            guard(&path, errors, scan_file(store, &path));
        }
    }
}

fn scan_file(store: &Store, path: &Path) -> Result<()> {
    let Some((mut now, old)) = changed(store, path)? else { return Ok(()) };
    let compressed = path.extension().is_some_and(|e| e == "zst");
    let resume = !compressed && now.size >= old.offset && old.offset > 0;
    let mut p: Parser = match resume {
        true => serde_json::from_str(&old.parser)?,
        false => Parser::default(),
    };
    let start = if resume { old.offset } else { 0 };
    let fallback = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    store.transaction(|store| {
        let mut on_line = |line: &[u8]| p.line(store, &fallback, line);
        now.offset = if compressed {
            lines(&read_zst(path)?[..], 0, &mut on_line)?
        } else {
            read_lines(path, start, on_line)?
        };
        now.parser = serde_json::to_string(&p)?;
        store.set_file_state(&path.to_string_lossy(), &now)
    })
}

impl Parser {
    fn line(&mut self, store: &Store, fallback: &str, line: &[u8]) -> Result<()> {
        if !["token_count", "turn_context", "session_meta"].iter().any(|k| contains(line, k)) {
            return Ok(());
        }
        let Ok(l) = serde_json::from_slice::<Line>(line) else { return Ok(()) };
        let p = l.payload;
        match l.kind.as_deref() {
            // 분기된 파일에는 원본의 session_meta도 복사되므로 첫 번째 것만 이 파일의 정보다.
            Some("session_meta") if self.root.is_none() => {
                if let Some(id) = p.id {
                    self.root = Some(store.codex_root(&id, p.forked_from_id.as_deref())?);
                }
            }
            Some("turn_context") => self.model = p.model.or(self.model.take()),
            Some("event_msg") if p.kind.as_deref() == Some("token_count") => {
                let Some(ts) = l.timestamp.as_deref().and_then(parse_ts) else { return Ok(()) };
                if let Some(r) = p.rate_limits {
                    save_limits(store, r, ts)?;
                }
                if let Some(info) = p.info {
                    self.usage(store, fallback, info, ts)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn usage(&mut self, store: &Store, fallback: &str, info: Info, ts: i64) -> Result<()> {
        let Some(total) = info.total_token_usage else { return Ok(()) };
        // 한도만 갱신되면 같은 누적값이 다시 기록된다.
        if self.prev == Some(total) {
            return Ok(());
        }
        let delta = match self.prev.map(|p| total.minus(p)) {
            Some(d) if d.is_non_negative() => d,
            _ => info.last_token_usage.unwrap_or(total),
        };
        self.prev = Some(total);
        let root = self.root.as_deref().unwrap_or(fallback);
        store.add_event(
            Source::Codex,
            &Event {
                key: format!(
                    "{root}:{}:{}:{}:{}",
                    total.input_tokens,
                    total.cached_input_tokens,
                    total.output_tokens,
                    total.reasoning_output_tokens
                ),
                ts,
                model: self.model.clone().unwrap_or_else(|| "unknown".into()),
                tokens: delta.tokens(),
            },
        )
    }
}

fn save_limits(store: &Store, r: RateLimits, ts: i64) -> Result<()> {
    let id = r.limit_id.unwrap_or_else(|| "codex".into());
    let name = match r.limit_name {
        Some(n) if id != "codex" => format!(" ({n})"),
        _ => String::new(),
    };
    let limits: Vec<Limit> = [("primary", r.primary), ("secondary", r.secondary)]
        .into_iter()
        .filter_map(|(slot, w)| {
            let w = w?;
            let window = w.window_minutes.map_or("한도".into(), window_label);
            Some(Limit {
                id: format!("{id}:{slot}"),
                label: format!("{window}{name}"),
                used_percent: w.used_percent,
                resets_at: w.resets_at.or(w.resets_in_seconds.map(|s| ts + s)),
                observed_at: ts,
            })
        })
        .collect();
    store.set_limits(Source::Codex, &format!("{id}:"), &limits)
}
