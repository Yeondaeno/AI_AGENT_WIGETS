//! 설치된 Claude Code에 `/usage`를 물어 남은 사용량을 확인한다.
//!
//! `/usage`는 모델을 부르지 않는 로컬 명령이라 토큰을 쓰지 않는다.
//! 로그인 정보는 Claude Code만 다루며, 이 프로그램은 화면에 나올 글자만 받는다.

use crate::model::{Limit, Source};
use crate::paths;
use crate::store::Store;
use anyhow::Result;
use chrono::{Datelike, Duration as Days, Local, NaiveDate, NaiveTime, TimeZone};
use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(45);

/// 남은 사용량을 가져오지 못한 이유. 화면에 그대로 표시된다.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    NotInstalled,
    NotLoggedIn,
    /// API 키나 클라우드 계정이라 요금제 한도가 없음
    NoPlan,
    /// 반복하면 토큰을 쓸 수 있어 자동 조회를 멈춰야 함
    TooOld,
    Failed(String),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Problem::NotInstalled => "Claude Code를 찾지 못해 남은 사용량을 확인할 수 없습니다.",
            Problem::NotLoggedIn => {
                "남은 사용량을 보려면 Claude Code에 한 번 로그인해야 합니다. 데스크톱 앱 로그인과는 별개입니다."
            }
            Problem::NoPlan => "Claude Code가 구독 계정이 아닌 API 키로 연결되어 있어 표시할 한도가 없습니다.",
            Problem::TooOld => "설치된 Claude Code가 오래되어 남은 사용량을 확인할 수 없습니다. 업데이트해 주세요.",
            Problem::Failed(why) => return write!(f, "남은 사용량을 확인하지 못했습니다: {why}"),
        })
    }
}
impl std::error::Error for Problem {}

fn failed(e: impl std::fmt::Display) -> Problem {
    Problem::Failed(e.to_string())
}

#[derive(Deserialize)]
struct Output {
    result: String,
    #[serde(default)]
    num_turns: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthStatus {
    logged_in: bool,
    auth_method: Option<String>,
}

pub fn refresh(store: &Store) -> Result<(), Problem> {
    let (claude, out) = first_working(|claude| {
        let text = run(usage_command(claude))?;
        serde_json::from_str::<Output>(&text)
            .map_err(|_| Problem::Failed("응답을 이해하지 못했습니다".into()))
    })?;
    if out.num_turns > 0 {
        // 아주 오래된 버전이 /usage를 일반 질문으로 처리한 경우
        return Err(Problem::TooOld);
    }
    // 조회가 막히면 Claude Code는 한 시간 안에 저장해 둔 값을 대신 보여준다. 새 값으로 기록하면 안 된다.
    if out.result.to_lowercase().contains("last-known usage") {
        return Err(Problem::Failed("Claude가 잠시 조회를 막았습니다. 잠시 뒤 다시 시도합니다".into()));
    }
    let limits = parse(&out.result, Local::now().timestamp());
    if limits.is_empty() {
        return Err(why_no_limits(&claude));
    }
    store.set_limits(Source::ClaudeCode, "", &limits).map_err(failed)
}

fn why_no_limits(claude: &Path) -> Problem {
    let mut cmd = Command::new(claude);
    cmd.args(["auth", "status"]);
    match run(cmd).ok().and_then(|t| serde_json::from_str::<AuthStatus>(&t).ok()) {
        Some(s) if !s.logged_in => Problem::NotLoggedIn,
        Some(s) if s.auth_method.as_deref() != Some("claude.ai") => Problem::NoPlan,
        Some(_) => Problem::Failed("Claude가 한도 정보를 보내지 않았습니다. 잠시 뒤 다시 시도합니다".into()),
        None => Problem::TooOld,
    }
}

/// Claude Code의 로그인 절차를 시작하고 끝날 때까지 기다린다. 브라우저가 열린다.
pub fn login() -> Result<(), Problem> {
    let (claude, _) = first_working(|claude| {
        let mut cmd = Command::new(claude);
        cmd.arg("--version");
        // 손상된 실행 파일은 다른 프로그램의 버전을 출력한다.
        run(cmd).and_then(|v| match v.contains("Claude Code") {
            true => Ok(()),
            false => Err(Problem::Failed("실행 파일이 손상되었습니다".into())),
        })
    })?;
    let mut cmd = Command::new(claude);
    cmd.args(["auth", "login"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        cmd.creation_flags(CREATE_NEW_CONSOLE);
    }
    match cmd.status().map_err(failed)?.success() {
        true => Ok(()),
        false => Err(Problem::Failed("로그인이 완료되지 않았습니다".into())),
    }
}

/// 찾은 실행 파일을 차례로 시도해 처음 성공한 것을 쓴다.
fn first_working<T>(f: impl Fn(&Path) -> Result<T, Problem>) -> Result<(PathBuf, T), Problem> {
    let mut problem = Problem::NotInstalled;
    for claude in find_claude() {
        match f(&claude) {
            Ok(v) => return Ok((claude, v)),
            Err(e) if problem == Problem::NotInstalled => problem = e,
            Err(_) => {}
        }
    }
    Err(problem)
}

fn find_claude() -> Vec<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let home = paths::home();
    let mut dirs: Vec<PathBuf> =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    // 바탕화면에서 실행하면 PATH에 빠져 있을 수 있는 기본 설치 위치들
    dirs.extend([
        home.join(".local/bin"),
        home.join("AppData/Roaming/npm"),
        home.join("AppData/Local/Microsoft/WinGet/Links"),
        home.join(".claude/local"),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
    ]);
    // WindowsApps의 claude.exe는 CLI가 아니라 데스크톱 앱을 여는 바로가기다.
    dirs.retain(|d| d.is_absolute() && !d.ends_with("WindowsApps"));
    dirs.extend(desktop_bundles(&home));
    let mut found: Vec<PathBuf> =
        dirs.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).filter(|p| p.is_file()).collect();
    found.dedup();
    found
}

/// Claude 데스크톱 앱이 내려받아 둔 Claude Code. 최신 버전부터 돌려준다.
fn desktop_bundles(home: &Path) -> Vec<PathBuf> {
    let version = |d: &Path| -> Option<Vec<u32>> {
        d.file_name()?.to_str()?.split('.').map(|n| n.parse().ok()).collect()
    };
    let mut found: Vec<(Vec<u32>, PathBuf)> = paths::claude_app_dirs(home)
        .iter()
        .filter_map(|d| std::fs::read_dir(d.join("claude-code")).ok())
        .flat_map(|rd| rd.flatten().map(|e| e.path()))
        .filter_map(|d| Some((version(&d)?, d)))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    // macOS에서는 버전 폴더 안에 앱 형태로 들어 있다.
    found.into_iter().flat_map(|(_, d)| [d.join("claude.app/Contents/MacOS"), d]).collect()
}

fn usage_command(claude: &Path) -> Command {
    let mut cmd = Command::new(claude);
    // 사용자의 훅·MCP 서버를 실행하지 않고, 대화 기록도 남기지 않는다.
    cmd.args(["-p", "/usage", "--output-format", "json", "--no-session-persistence"])
        .args(["--setting-sources=", "--strict-mcp-config"]);
    cmd
}

/// 창을 띄우지 않고 실행해 표준 출력을 돌려준다.
fn run(mut cmd: Command) -> Result<String, Problem> {
    let cwd = paths::data_dir();
    std::fs::create_dir_all(&cwd).map_err(failed)?;
    cmd.current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(failed)?;
    let out = read_all(child.stdout.take());
    let err = read_all(child.stderr.take());
    if !wait(&mut child).map_err(failed)? {
        return Err(Problem::Failed("Claude Code가 응답하지 않습니다".into()));
    }
    let out = out.join().unwrap_or_default();
    if !out.trim().is_empty() {
        return Ok(out);
    }
    let err = err.join().unwrap_or_default();
    let line = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("Claude Code가 아무 응답 없이 종료됨");
    Err(Problem::Failed(line.chars().take(200).collect()))
}

fn read_all(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = pipe {
            let _ = p.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    })
}

/// 제한 시간 안에 끝나면 true. 넘기면 종료시킨다.
fn wait(child: &mut Child) -> std::io::Result<bool> {
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(true)
}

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

    /// Claude Code 2.1.357이 구독 계정에서 실제로 출력한 형식
    #[test]
    fn current_cli_format() {
        let now = at(2026, 12, 24, 12, 55);
        let l = parse(
            "You are currently using your subscription to power your Claude Code usage\n\n\
             Current session: 23% used · 2h of 5h · resets Dec 24, 3:55pm (Asia/Seoul)\n\
             Current week (all models): 41% used · day 4 of 7 · resets Dec 27, 8:55pm (Asia/Seoul)\n\
             Current week (Sonnet only): 5% used · resets Dec 27, 8:55pm (Asia/Seoul)",
            now,
        );
        assert_eq!(l.iter().map(|l| l.used_percent).collect::<Vec<_>>(), [23.0, 41.0, 5.0]);
        assert_eq!(l[0].resets_at, Some(at(2026, 12, 24, 15, 55)));
        assert_eq!(l[2].resets_at, Some(at(2026, 12, 27, 20, 55)));
    }

    #[test]
    fn finds_newest_desktop_bundle() {
        let home = tempfile::tempdir().unwrap();
        let base = home.path().join("AppData/Local/Packages/Claude_x/LocalCache/Roaming/Claude/claude-code");
        for v in ["2.1.9", "2.1.142", "tmp"] {
            std::fs::create_dir_all(base.join(v)).unwrap();
        }
        let found = desktop_bundles(home.path());
        assert_eq!(found[1], base.join("2.1.142"));
        assert_eq!(found[3], base.join("2.1.9"));
        assert_eq!(found.len(), 4);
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
