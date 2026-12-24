//! 에이전트별 로그 파서와 전체 스캔.

pub mod claude;
pub mod cline;
pub mod codex;
pub mod copilot;
pub mod gemini;
pub mod grok;
pub mod hermes;
pub mod kimi;
pub mod opencode;
pub mod pi;
pub mod qwen;

use crate::account::AccountUsage;
use crate::config::Config;
use crate::model::{Event, Limit, Source, Tokens};
use crate::paths;
use crate::store::{FileState, Periods, Store, Usage};
use anyhow::Result;
use rusqlite::{Connection, OpenFlags};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

/// 화면에 보여줄 에이전트 하나의 정보.
#[derive(Clone, Debug)]
pub struct AgentReport {
    pub source: Source,
    pub usage: Usage,
    pub limits: Vec<Limit>,
    /// 원본 로그는 지워졌지만 Claude의 통계 파일에 남아 있던 과거 사용량(추정치)
    pub recovered: Tokens,
    /// 로그인하지 않은 것이 확실할 때만 true
    pub logged_out: bool,
    /// 채팅과 클라우드까지 합쳐 계정 전체에서 쓴 양. Claude만 알 수 있다.
    pub account: Option<AccountUsage>,
    /// `usage`에 합친 Cowork 토큰
    pub cowork: Tokens,
}

impl AgentReport {
    /// 추정 복구분까지 포함한 전체 누적
    pub fn lifetime(&self) -> Tokens {
        let mut t = self.usage.all;
        t += self.recovered;
        t
    }
}

/// 이 PC에 기록이나 데이터 폴더가 있는지
pub fn found(cfg: &Config, source: Source) -> bool {
    !match source {
        Source::ClaudeCode if !paths::cowork_project_dirs(cfg).is_empty() => return true,
        Source::ClaudeCode => paths::claude_dirs(cfg),
        Source::Cowork => paths::cowork_project_dirs(cfg),
        Source::Codex => paths::codex_dirs(cfg),
        Source::Gemini => paths::gemini_dirs(cfg),
        Source::OpenCode => paths::opencode_dirs(cfg),
        Source::Grok => paths::grok_dirs(cfg),
        Source::Hermes => paths::hermes_dirs(cfg),
        Source::Copilot => paths::copilot_dirs(cfg),
        Source::Qwen => paths::qwen_dirs(cfg),
        Source::Kimi => paths::kimi_dirs(cfg),
        Source::Kilo => paths::kilo_dirs(cfg),
        Source::Cline => paths::cline_dirs(cfg),
        Source::Pi => paths::pi_dirs(cfg),
        Source::OpenClaw => paths::openclaw_dirs(cfg),
    }
    .is_empty()
}

/// 처음 실행할 때 연결할 AI: 실제로 쓴 기록이 있고, 로그아웃했거나 숨겨 둔 것이 아닌 AI
pub fn in_use(cfg: &Config, reports: &[AgentReport]) -> Vec<Source> {
    reports
        .iter()
        .filter(|a| a.lifetime().total() > 0 || !a.limits.is_empty())
        .filter(|a| !a.logged_out && !cfg.hidden.iter().any(|id| id == a.source.id()))
        .map(|a| a.source)
        .collect()
}

/// 연결한 에이전트의 새 기록을 장부에 반영한다. 읽지 못한 항목은 건너뛰고 이유를 모아 돌려준다.
pub fn scan(store: &Store, cfg: &Config) -> Vec<String> {
    let mut errors = Vec::new();
    for source in Source::ALL.into_iter().filter(|s| cfg.is_connected(*s)) {
        let scan = match source {
            Source::ClaudeCode => claude::scan,
            Source::Cowork => claude::scan_cowork,
            Source::Codex => codex::scan,
            Source::Gemini => gemini::scan,
            Source::OpenCode => opencode::scan,
            Source::Grok => grok::scan,
            Source::Hermes => hermes::scan,
            Source::Copilot => copilot::scan,
            Source::Qwen => qwen::scan,
            Source::Kimi => kimi::scan,
            Source::Kilo => opencode::scan_kilo,
            Source::Cline => cline::scan,
            Source::Pi => pi::scan,
            Source::OpenClaw => pi::scan_openclaw,
        };
        scan(store, cfg, &mut errors);
    }
    errors
}

pub fn report(store: &Store, cfg: &Config, now: i64) -> Result<Vec<AgentReport>> {
    let periods = Periods::local_now();
    let mut usage = store.usage(periods)?;
    let mut limits = store.limits(now)?;
    let mut out = Vec::new();
    for source in Source::ALL.into_iter().filter(|s| s.card() == *s && cfg.is_connected(*s)) {
        let mut u = usage.remove(&source);
        let mut cowork = Tokens::default();
        if source == Source::ClaudeCode
            && let Some(more) = usage.remove(&Source::Cowork)
        {
            cowork = more.all;
            u.get_or_insert_default().merge(more);
        }
        let l = limits.remove(&source).unwrap_or_default();
        // 직접 연결한 AI는 기록이 아직 없어도 보여준다.
        if cfg.connected.is_none() && !found(cfg, source) && u.is_none() && l.is_empty() {
            continue;
        }
        let recovered = match source {
            Source::ClaudeCode => claude::recovered(store, cfg)?,
            _ => Tokens::default(),
        };
        let logged_out = match source {
            Source::Codex => codex::logged_out(cfg),
            Source::Gemini => gemini::logged_out(cfg),
            // Claude는 Claude Code에 직접 물어보고(claude_limits), OpenCode는 로그인 없이도 쓸 수 있다.
            _ => false,
        };
        let account = store.account_usage(source, periods)?;
        let usage = u.unwrap_or_default();
        out.push(AgentReport { source, usage, limits: l, recovered, logged_out, account, cowork });
    }
    Ok(out)
}

fn env_set(names: &[&str]) -> bool {
    names.iter().any(|n| std::env::var_os(n).is_some_and(|v| !v.is_empty()))
}

/// 파일 하나를 처리하고, 실패하면 오류 목록에 남긴다.
fn guard(path: &Path, errors: &mut Vec<String>, r: Result<()>) {
    if let Err(e) = r {
        errors.push(format!("{}: {e:#}", path.display()));
    }
}

/// 마지막으로 읽은 뒤 바뀐 파일이면 현재 상태(크기·수정 시각)와 이전 상태를 돌려준다.
fn changed(store: &Store, path: &Path) -> Result<Option<(FileState, FileState)>> {
    let md = path.metadata()?;
    let mtime = md.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let now = FileState { size: md.len(), mtime, ..Default::default() };
    let old = store.file_state(&path.to_string_lossy())?.unwrap_or_default();
    if old.size == now.size && old.mtime == now.mtime {
        return Ok(None);
    }
    Ok(Some((now, old)))
}

/// 뒤에 줄이 덧붙기만 하는 JSONL 파일에서 새로 생긴 줄만 읽는다.
fn scan_lines(
    store: &Store,
    source: Source,
    path: &Path,
    parse: impl Fn(&[u8]) -> Option<Event>,
) -> Result<()> {
    let Some((mut now, old)) = changed(store, path)? else { return Ok(()) };
    let start = if now.size >= old.offset { old.offset } else { 0 };
    store.transaction(|store| {
        now.offset = read_lines(path, start, |line| match parse(line) {
            Some(e) => store.add_event(source, &e),
            None => Ok(()),
        })?;
        store.set_file_state(&path.to_string_lossy(), &now)
    })
}

/// 다른 프로그램의 DB는 읽기 전용으로 연다.
fn open_db(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_secs(2))?;
    Ok(db)
}

fn has_table(db: &Connection, name: &str) -> Result<bool> {
    let sql = "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)";
    Ok(db.query_row(sql, [name], |r| r.get(0))?)
}

/// `changed`와 같지만, 새 내용이 먼저 쌓이는 `-wal` 파일도 함께 본다.
fn db_changed(store: &Store, path: &Path) -> Result<Option<(FileState, FileState)>> {
    let mut now = FileState::default();
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    for (file, needed) in [(path, true), (Path::new(&wal), false)] {
        match file.metadata() {
            Ok(md) => {
                let time = md.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                now.size += md.len();
                now.mtime = now.mtime.max(time);
            }
            Err(e) if needed => return Err(e.into()),
            Err(_) => {}
        }
    }
    let old = store.file_state(&path.to_string_lossy())?.unwrap_or_default();
    Ok((old.size != now.size || old.mtime != now.mtime).then_some((now, old)))
}

/// `offset`부터 완성된 줄만 읽고, 다음에 이어 읽을 위치를 돌려준다.
/// 에이전트가 아직 쓰고 있는 마지막 줄은 다음 스캔 때 읽는다.
fn read_lines(path: &Path, offset: u64, mut f: impl FnMut(&[u8]) -> Result<()>) -> Result<u64> {
    let mut file = std::fs::File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    lines(BufReader::with_capacity(1 << 20, file), offset, &mut f)
}

fn lines(mut r: impl BufRead, mut offset: u64, f: &mut impl FnMut(&[u8]) -> Result<()>) -> Result<u64> {
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = r.read_until(b'\n', &mut buf)?;
        if n == 0 || buf.last() != Some(&b'\n') {
            return Ok(offset);
        }
        f(&buf)?;
        offset += n as u64;
    }
}

fn read_zst(path: &Path) -> Result<Vec<u8>> {
    unzstd(BufReader::new(std::fs::File::open(path)?))
}

fn unzstd(data: impl Read) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    ruzstd::decoding::StreamingDecoder::new(data)
        .map_err(|e| anyhow::anyhow!("압축 해제 실패: {e}"))?
        .read_to_end(&mut out)?;
    Ok(out)
}

/// RFC3339 문자열 → 유닉스 초
fn parse_ts(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|t| t.timestamp())
}

fn contains(line: &[u8], needle: &str) -> bool {
    memchr::memmem::find(line, needle.as_bytes()).is_some()
}
