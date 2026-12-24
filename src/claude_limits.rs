//! 설치된 Claude Code에 `/usage`를 물어 남은 사용량을 확인한다.
//!
//! `/usage`는 모델을 부르지 않는 로컬 명령이라 토큰을 쓰지 않는다.
//! 로그인 정보는 Claude Code만 다루며, 이 프로그램은 화면에 나올 글자만 받는다.

use crate::model::{Limit, Source};
use crate::paths;
use crate::store::Store;
use anyhow::{Result, bail};
use chrono::{Datelike, Duration as Days, Local, NaiveDate, NaiveTime, TimeZone};
use serde::Deserialize;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Deserialize)]
struct Output {
    #[serde(default)]
    result: String,
    #[serde(default)]
    num_turns: u32,
}

pub fn refresh(store: &Store) -> Result<()> {
    let Some(claude) = find_claude() else {
        bail!("Claude Code CLI를 찾지 못했습니다");
    };
    let now = Local::now().timestamp();
    let text = run_usage(&claude)?;
    let limits = parse(&text, now);
    if limits.is_empty() {
        bail!("한도 정보가 없습니다. 터미널에서 claude를 실행해 구독 계정으로 로그인했는지 확인하세요");
    }
    store.set_limits(Source::ClaudeCode, "", &limits)
}

fn find_claude() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let home = paths::home();
    let mut dirs: Vec<PathBuf> =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    // 바탕화면에서 실행하면 PATH에 빠져 있을 수 있는 기본 설치 위치들
    dirs.extend([
        home.join(".local/bin"),
        home.join("AppData/Roaming/npm"),
        home.join(".claude/local"),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
    ]);
    dirs.iter()
        .filter(|d| d.is_absolute())
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

fn run_usage(claude: &PathBuf) -> Result<String> {
    let cwd = paths::data_dir();
    std::fs::create_dir_all(&cwd)?;
    let mut cmd = Command::new(claude);
    // 사용자의 훅·MCP 서버를 실행하지 않고, 대화 기록도 남기지 않는다.
    cmd.args(["-p", "/usage", "--output-format", "json", "--no-session-persistence"])
        .args(["--setting-sources=", "--strict-mcp-config"])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn()?;
    let mut stdout = child.stdout.take().expect("stdout은 piped로 설정됨");
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        stdout.read_to_string(&mut s).map(|_| s)
    });
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Claude Code가 응답하지 않습니다");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let text = reader.join().unwrap_or_else(|_| Ok(String::new()))?;
    let Ok(out) = serde_json::from_str::<Output>(&text) else {
        bail!("Claude Code 응답을 이해하지 못했습니다. 최신 버전으로 업데이트해 보세요");
    };
    if out.num_turns > 0 {
        // 아주 오래된 버전이 /usage를 일반 질문으로 처리한 경우
        return Err(NeedsUpdate.into());
    }
    Ok(out.result)
}

/// 반복하면 토큰을 쓸 수 있으므로 자동 조회를 멈춰야 하는 오류.
#[derive(Debug)]
pub struct NeedsUpdate;

impl std::fmt::Display for NeedsUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("설치된 Claude Code가 사용량 조회를 지원하지 않아 자동 조회를 멈췄습니다. 업데이트 후 다시 실행하세요")
    }
}
impl std::error::Error for NeedsUpdate {}

/// `/usage` 글에서 "Current session … 23% used … resets 3pm" 형태를 찾는다.
/// 값이 제목과 같은 줄에 있든 다음 줄에 있든 처리한다.
pub fn parse(text: &str, now: i64) -> Vec<Limit> {
    let mut out: Vec<Limit> = Vec::new();
    let mut title: Option<(String, String)> = None;
    for line in text.lines() {
        if let Some(t) = title_of(line) {
            title = Some(t);
        }
        if let (Some((id, label)), Some(used)) = (&title, percent_used(line)) {
            if out.iter().any(|l| &l.id == id) {
                continue;
            }
            out.push(Limit {
                id: id.clone(),
                label: label.clone(),
                used_percent: used,
                resets_at: None,
                observed_at: now,
            });
        }
        if let (Some((id, _)), Some(at)) = (&title, reset_time(line, now))
            && let Some(l) = out.iter_mut().find(|l| &l.id == id && l.resets_at.is_none())
        {
            l.resets_at = Some(at);
        }
    }
    out
}

fn title_of(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.starts_with("Current session") {
        return Some(("five_hour".into(), "5시간".into()));
    }
    let rest = line.strip_prefix("Current week")?;
    let scope = rest.split_once('(').and_then(|(_, r)| r.split_once(')')).map_or("all models", |(s, _)| s);
    if scope == "all models" {
        return Some(("seven_day".into(), "주간".into()));
    }
    let model = scope.trim_end_matches(" only");
    Some((format!("seven_day_{}", model.to_lowercase()), format!("주간 ({model})")))
}

fn percent_used(line: &str) -> Option<f64> {
    let head = &line[..line.find("% used")?];
    let start = head
        .rfind(|c: char| !c.is_ascii_digit() && c != '.')
        .map_or(0, |i| i + head[i..].chars().next().map_or(1, char::len_utf8));
    head[start..].parse().ok()
}

/// "resets 3pm", "Resets Dec 28 at 10:59am (Asia/Seoul)", "resets Dec 28, 10am" → 유닉스 초.
/// Claude Code는 이 PC의 시간대로 표시한다.
fn reset_time(line: &str, now: i64) -> Option<i64> {
    let lower = line.to_lowercase();
    let rest = &lower[lower.find("resets")? + "resets".len()..];
    let rest = rest.split('(').next()?.replace(',', " ");
    let words: Vec<&str> = rest.split_whitespace().filter(|w| *w != "at" && *w != "in").collect();
    let time = words.iter().find_map(|w| clock(w))?;
    let today = Local.timestamp_opt(now, 0).single()?.date_naive();
    let month_at = words.iter().position(|w| month(w).is_some());
    let to_ts = |d: NaiveDate| Local.from_local_datetime(&d.and_time(time)).earliest().map(|t| t.timestamp());
    match month_at {
        Some(i) => {
            let day = words.get(i + 1)?.parse().ok()?;
            let date = NaiveDate::from_ymd_opt(today.year(), month(words[i])?, day)?;
            // 12월에 표시된 1월 날짜는 내년이다.
            let date = if date < today - Days::days(180) { date.with_year(today.year() + 1)? } else { date };
            to_ts(date)
        }
        None => to_ts(today).filter(|t| *t > now).or_else(|| to_ts(today + Days::days(1))),
    }
}

fn clock(w: &str) -> Option<NaiveTime> {
    let (body, pm) = match (w.strip_suffix("am"), w.strip_suffix("pm")) {
        (Some(b), _) => (b, false),
        (_, Some(b)) => (b, true),
        _ => return None,
    };
    let (h, m) = body.split_once(':').unwrap_or((body, "0"));
    let h: u32 = h.parse().ok().filter(|h| (1..=12).contains(h))?;
    NaiveTime::from_hms_opt(h % 12 + if pm { 12 } else { 0 }, m.parse().ok()?, 0)
}

fn month(w: &str) -> Option<u32> {
    const M: [&str; 12] =
        ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    M.iter().position(|m| w.starts_with(m)).map(|i| i as u32 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        Local.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap().timestamp()
    }

    #[test]
    fn one_line_format() {
        let now = at(2026, 12, 24, 11, 0);
        let l = parse(
            "You are using your subscription\n\n\
             Current session: 23% used · resets Dec 24 at 3pm (Asia/Seoul)\n\
             Current week (all models): 41.5% used · resets Dec 28 at 10:59am (Asia/Seoul)\n\
             Current week (Sonnet only): 0% used\n\
             What's contributing: 80% used big context",
            now,
        );
        assert_eq!(l.len(), 3);
        assert_eq!((l[0].id.as_str(), l[0].used_percent), ("five_hour", 23.0));
        assert_eq!(l[0].resets_at, Some(at(2026, 12, 24, 15, 0)));
        assert_eq!((l[1].label.as_str(), l[1].used_percent), ("주간", 41.5));
        assert_eq!(l[1].resets_at, Some(at(2026, 12, 28, 10, 59)));
        assert_eq!((l[2].label.as_str(), l[2].resets_at), ("주간 (Sonnet)", None));
    }

    #[test]
    fn multi_line_format() {
        let now = at(2026, 12, 30, 23, 0);
        let l = parse(
            "  Current session\n  █████▌   12% used\n  Resets 2am (Asia/Seoul)\n\n\
             Current week (all models)\n ▌ 3% used\n  Resets Jan 2, 12am (Asia/Seoul)",
            now,
        );
        assert_eq!(l[0].used_percent, 12.0);
        assert_eq!(l[0].resets_at, Some(at(2026, 12, 31, 2, 0)));
        assert_eq!(l[1].resets_at, Some(at(2027, 1, 2, 0, 0)));
    }

    #[test]
    fn api_key_account_has_no_limits() {
        assert!(parse("Estimated cost: $0.0000\nUsage: 0 input, 0 output", 0).is_empty());
    }
}
