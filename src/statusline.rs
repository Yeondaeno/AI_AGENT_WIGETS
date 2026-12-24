//! Claude Code 상태줄(statusLine) 연동. 공식 문서에 있는 방식이다.
//! https://code.claude.com/docs/en/statusline
//!
//! 터미널에서 Claude Code를 쓰는 동안 응답마다 한도 정보가 전달되어, 조회보다 빠르게 갱신된다.

use crate::model::{Limit, Source};
use crate::store::Store;
use crate::{format, paths};
use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};
use std::path::PathBuf;

const EXE: &str = if cfg!(windows) { "ai-usage-cli.exe" } else { "ai-usage-cli" };

/// 상태줄 JSON을 저장하고, 터미널에 보여줄 한 줄을 돌려준다.
pub fn handle(store: &Store, input: &str, now: i64) -> Result<String> {
    let v: Value = serde_json::from_str(input)?;
    let mut parts = Vec::new();
    for (pos, (id, label)) in
        [("five_hour", "5시간"), ("seven_day", "주간"), ("spend_limit", "지출 한도")].into_iter().enumerate()
    {
        let w = &v["rate_limits"][id];
        let Some(used) = w["used_percentage"].as_f64() else { continue };
        let limit = Limit {
            id: id.into(),
            label: label.into(),
            used_percent: used,
            resets_at: w["resets_at"].as_i64(),
            observed_at: now,
        };
        parts.push(format!("{label} {} 남음", format::percent_left(limit.remaining_percent(now))));
        store.put_limit(Source::ClaudeCode, &limit, pos as i64)?;
    }
    if parts.is_empty() {
        parts.push(v["model"]["display_name"].as_str().unwrap_or("Claude").to_string());
    }
    Ok(parts.join(" · "))
}

fn claude_dir() -> PathBuf {
    paths::home().join(".claude")
}

fn read_settings() -> Result<Map<String, Value>> {
    let path = claude_dir().join("settings.json");
    match std::fs::read_to_string(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(e.into()),
        Ok(t) if t.trim().is_empty() => Ok(Map::new()),
        Ok(t) => serde_json::from_str(t.trim_start_matches('\u{feff}'))
            .context("Claude 설정 파일(settings.json)의 형식이 잘못되어 수정하지 않았습니다"),
    }
}

fn write_settings(s: &Map<String, Value>) -> Result<()> {
    let path = claude_dir().join("settings.json");
    if path.exists() {
        std::fs::copy(&path, claude_dir().join("settings.json.ai-usage-backup"))?;
    }
    std::fs::write(path, serde_json::to_string_pretty(s)? + "\n")?;
    Ok(())
}

fn is_ours(v: &Value) -> bool {
    v["command"].as_str().is_some_and(|c| c.contains("ai-usage-cli"))
}

pub fn is_connected() -> bool {
    read_settings().is_ok_and(|s| s.get("statusLine").is_some_and(is_ours))
}

/// 보조 프로그램을 `~/.claude`에 복사하고 설정에 등록한다.
///
/// 복사하는 이유: 한글이나 공백이 든 경로는 셸마다 따옴표 규칙이 달라 실패하기 쉽다.
/// `~/.claude/...`는 Git Bash와 PowerShell에서 모두 그대로 쓸 수 있다.
pub fn connect() -> Result<()> {
    let mut s = read_settings()?;
    if s.get("statusLine").is_some_and(|v| !is_ours(v)) {
        bail!("이미 다른 상태줄을 쓰고 있어 덮어쓰지 않았습니다");
    }
    let src = std::env::current_exe()?.with_file_name(EXE);
    if !src.is_file() {
        bail!("{EXE} 파일이 위젯과 같은 폴더에 있어야 합니다");
    }
    std::fs::create_dir_all(claude_dir())?;
    let dst = claude_dir().join(EXE);
    if src != dst {
        std::fs::copy(&src, &dst).context("보조 프로그램을 복사하지 못했습니다")?;
    }
    s.insert(
        "statusLine".into(),
        json!({"type": "command", "command": format!("~/.claude/{EXE} statusline")}),
    );
    write_settings(&s)
}

pub fn disconnect() -> Result<()> {
    let mut s = read_settings()?;
    if s.get("statusLine").is_some_and(is_ours) {
        s.shift_remove("statusLine");
        write_settings(&s)?;
    }
    Ok(())
}
