//! Claude Code(CLI·데스크톱 Code 탭·IDE)와 Cowork.
//!
//! 위치: `~/.claude/projects/**/*.jsonl`. 한 줄이 메시지 하나다.

use super::{changed, contains, guard, parse_ts, read_lines};
use crate::config::Config;
use crate::model::{Event, Source, Tokens};
use crate::paths;
use crate::store::{Store, local_midnight};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    uuid: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<UsageJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct UsageJson {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
}

/// 대화 기록에 없는 요청(자동 요약 등)을 모아 보여줄 때의 모델 이름
pub const HIDDEN_REQUESTS: &str = "대화 요약 등 부가 요청";

/// Claude Code가 차례가 끝날 때마다 남기는 합계. 대화에 나오지 않는 요청까지 들어 있다.
/// 대화를 이어하거나 분기하면 `startTime`을 그대로 물려받아 계속 더하고, `/clear`하면 새로 시작한다.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CostState {
    #[serde(rename = "type")]
    kind: String,
    start_time: i64,
    model_usage: HashMap<String, StatsModel>,
}

/// 파일 하나를 읽은 상태. 다음에 이어 읽을 때 쓴다.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct FileSum {
    /// 읽은 데까지의 마지막 내용. 달라졌다면 파일이 새로 쓰인 것이다.
    tail: String,
    /// `CostState::start_time`
    start: Option<i64>,
    /// 대화에 나온 응답의 합계 (입력, 캐시 읽기, 캐시 저장, 출력)
    seen: [u64; 4],
    /// 마지막 응답의 키와 토큰. 응답 하나가 여러 줄에 나뉘어 적힌다.
    last: (String, [u64; 4]),
    last_ts: i64,
}

impl FileSum {
    fn add(&mut self, e: &Event) {
        if self.last.0 != e.key {
            self.last = (e.key.clone(), [0; 4]);
        }
        for ((sum, old), new) in self.seen.iter_mut().zip(&mut self.last.1).zip(parts(&e.tokens)) {
            *sum += new.saturating_sub(*old);
            *old = new.max(*old);
        }
        self.last_ts = e.ts;
    }
}

/// 합계가 적힌 시점 하나
struct Point {
    start: i64,
    ts: i64,
    /// 합계에서 같은 파일에 나온 응답을 뺀 나머지
    unseen: [u64; 4],
}

fn parts(t: &Tokens) -> [u64; 4] {
    [t.input, t.cache_read, t.cache_write, t.output]
}

fn tokens([input, cache_read, cache_write, output]: [u64; 4]) -> Tokens {
    Tokens { input, cache_read, cache_write, output }
}

fn each(a: [u64; 4], b: [u64; 4], f: impl Fn(u64, u64) -> u64) -> [u64; 4] {
    std::array::from_fn(|i| f(a[i], b[i]))
}

pub fn scan(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    let dirs = paths::claude_dirs(cfg).iter().map(|d| d.join("projects")).collect();
    scan_projects(store, Source::ClaudeCode, dirs, errors);
}

pub fn scan_cowork(store: &Store, cfg: &Config, errors: &mut Vec<String>) {
    scan_projects(store, Source::Cowork, paths::cowork_project_dirs(cfg), errors);
}

fn scan_projects(store: &Store, source: Source, dirs: Vec<PathBuf>, errors: &mut Vec<String>) {
    let files: Vec<_> = dirs.iter().flat_map(|d| paths::files_with_suffix(d, &[".jsonl"])).collect();
    let mut points = Vec::new();
    for path in &files {
        guard(path, errors, scan_file(store, source, path, &mut points));
    }
    if let (false, Some(dir)) = (points.is_empty(), dirs.first()) {
        guard(dir, errors, store.transaction(|store| add_hidden(store, source, &dirs, &points)));
    }
}

fn scan_file(store: &Store, source: Source, path: &Path, points: &mut Vec<Point>) -> Result<()> {
    let Some((mut now, old)) = changed(store, path)? else { return Ok(()) };
    // 파일이 새로 쓰였거나 예전 버전이 읽은 것이면 처음부터 읽는다. 키가 같으면 중복되지 않는다.
    let saved = serde_json::from_str::<FileSum>(&old.parser).ok();
    let (start, mut sum) = match saved {
        Some(s) if now.size >= old.offset && s.tail == tail(path, old.offset)? => (old.offset, s),
        _ => (0, FileSum::default()),
    };
    let mut found = Vec::new();
    store.transaction(|store| {
        now.offset = read_lines(path, start, |line| {
            if let Some(e) = parse_line(line) {
                store.add_event(source, &e)?;
                sum.add(&e);
            } else if let Some(c) = parse_cost(line).filter(|_| sum.last_ts > 0) {
                sum.start = Some(c.start_time);
                let cost =
                    c.model_usage.values().fold([0; 4], |all, m| each(all, parts(&m.into()), |a, b| a + b));
                found.push(Point {
                    start: c.start_time,
                    ts: sum.last_ts,
                    unseen: each(cost, sum.seen, u64::saturating_sub),
                });
            }
            Ok(())
        })?;
        sum.tail = tail(path, now.offset)?;
        now.parser = serde_json::to_string(&sum)?;
        store.set_file_state(&path.to_string_lossy(), &now)
    })?;
    points.append(&mut found);
    Ok(())
}

/// `offset` 바로 앞 내용의 지문
fn tail(path: &Path, offset: u64) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let from = offset.saturating_sub(256);
    file.seek(SeekFrom::Start(from))?;
    let mut buf = Vec::new();
    file.take(offset - from).read_to_end(&mut buf)?;
    Ok(format!("{:x}", xxhash_rust::xxh3::xxh3_64(&buf)))
}

fn parse_cost(line: &[u8]) -> Option<CostState> {
    if !contains(line, "\"cost-state\"") {
        return None;
    }
    serde_json::from_slice::<CostState>(line).ok().filter(|c| c.kind == "cost-state")
}

/// Claude Code가 적은 합계에서 대화 기록에 나온 만큼을 뺀 나머지를 장부에 더한다.
/// 분기한 대화가 있으면 적게 잡힐 수는 있어도 두 번 세지는 않는다.
fn add_hidden(store: &Store, source: Source, dirs: &[PathBuf], points: &[Point]) -> Result<()> {
    // 하위 에이전트의 기록은 `<대화>/subagents/…`에 따로 있지만 합계에는 들어 있다.
    // 원본이 지워진 대화도 빠지지 않도록 읽었던 파일을 모두 본다.
    let mut sums = Vec::new();
    for dir in dirs {
        for (path, state) in store.parser_states(&dir.to_string_lossy())? {
            if let Ok(sum) = serde_json::from_str::<FileSum>(&state) {
                sums.push((PathBuf::from(path).with_extension(""), sum));
            }
        }
    }
    let starts: BTreeSet<i64> = points.iter().map(|p| p.start).collect();
    for start in starts {
        let family: Vec<&Path> =
            sums.iter().filter(|(_, s)| s.start == Some(start)).map(|(p, _)| p.as_path()).collect();
        let agents = sums
            .iter()
            .filter(|(p, _)| family.iter().any(|f| p != f && p.starts_with(f)))
            .fold([0; 4], |all, (_, s)| each(all, s.seen, |a, b| a + b));
        let id = format!("{}#hidden#{start}", source.id());
        let mut state = store.file_state(&id)?.unwrap_or_default();
        let mut given: [u64; 4] = serde_json::from_str(&state.parser).unwrap_or_default();
        let list = || points.iter().filter(|p| p.start == start);
        let most = list().fold([0; 4], |max, p| each(max, p.unseen, u64::max));
        let mut left = each(each(most, agents, u64::saturating_sub), given, u64::saturating_sub);
        // 합계가 적힌 시점마다 늘어난 만큼씩 나누어, 쓴 날짜에 맞게 기록한다.
        let mut before = given;
        for (i, p) in list().enumerate() {
            let grown = each(p.unseen, before, u64::saturating_sub);
            before = each(before, p.unseen, u64::max);
            let last = i + 1 == list().count();
            let part = if last { left } else { each(grown, left, u64::min) };
            if part == [0; 4] {
                continue;
            }
            left = each(left, part, |a, b| a - b);
            given = each(given, part, |a, b| a + b);
            let key = format!("hidden:{start}:{given:?}");
            store.add_event(
                source,
                &Event { key, ts: p.ts, model: HIDDEN_REQUESTS.into(), tokens: tokens(part) },
            )?;
        }
        state.parser = serde_json::to_string(&given)?;
        store.set_file_state(&id, &state)?;
    }
    Ok(())
}

pub fn parse_line(line: &[u8]) -> Option<Event> {
    if !contains(line, "\"usage\"") || !contains(line, "\"assistant\"") {
        return None;
    }
    let l: Line = serde_json::from_slice(line).ok()?;
    if l.kind.as_deref() != Some("assistant") {
        return None;
    }
    let m = l.message?;
    let u = m.usage?;
    // 이어하기·분기·하위 에이전트로 같은 응답이 여러 파일에 복사될 수 있다.
    let key = match (&m.id, &l.request_id) {
        (Some(id), req) => format!("{id}:{}", req.as_deref().unwrap_or("")),
        (None, _) => l.uuid?,
    };
    Some(Event {
        key,
        ts: parse_ts(l.timestamp.as_deref()?)?,
        model: m.model.unwrap_or_else(|| "unknown".into()),
        tokens: Tokens {
            input: u.input_tokens.unwrap_or(0),
            cache_read: u.cache_read_input_tokens.unwrap_or(0),
            cache_write: u.cache_creation_input_tokens.unwrap_or(0),
            output: u.output_tokens.unwrap_or(0),
        },
    })
}

/// `stats-cache.json`: Claude Code가 `/usage` 통계용으로 보관하는 누적 합계.
/// 30일이 지나 지워진 로그의 합계도 여기에는 남아 있다.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatsCache {
    last_computed_date: Option<String>,
    #[serde(default)]
    model_usage: HashMap<String, StatsModel>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct StatsModel {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
}

impl From<&StatsModel> for Tokens {
    fn from(m: &StatsModel) -> Tokens {
        Tokens {
            input: m.input_tokens,
            cache_read: m.cache_read_input_tokens,
            cache_write: m.cache_creation_input_tokens,
            output: m.output_tokens,
        }
    }
}

/// 통계 파일의 합계에서 장부에 이미 있는 같은 기간의 사용량을 뺀 나머지.
pub fn recovered(store: &Store, cfg: &Config) -> Result<Tokens> {
    let mut stats = Tokens::default();
    let mut until = None;
    for dir in paths::claude_dirs(cfg) {
        let Ok(text) = std::fs::read_to_string(dir.join("stats-cache.json")) else { continue };
        let Ok(s) = serde_json::from_str::<StatsCache>(&text) else { continue };
        let Some(date) = s
            .last_computed_date
            .and_then(|d| chrono::NaiveDate::parse_from_str(d.get(..10)?, "%Y-%m-%d").ok())
        else {
            continue;
        };
        // 날짜 경계가 애매하면 적게 잡히는 쪽(더 늦은 시각까지 빼기)을 택한다.
        until = until.max(Some(local_midnight(date + chrono::Days::new(2))));
        for m in s.model_usage.values() {
            stats += m.into();
        }
    }
    match until {
        Some(t) => Ok(stats.saturating_sub(store.total_before(Source::ClaudeCode, t)?)),
        None => Ok(Tokens::default()),
    }
}
