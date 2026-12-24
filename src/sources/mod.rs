//! 에이전트별 로그 파서와 전체 스캔.

pub mod claude;
pub mod codex;
pub mod gemini;
pub mod opencode;

use crate::config::Config;
use crate::model::{Limit, Source, Tokens};
use crate::paths;
use crate::store::{FileState, Periods, Store, Usage};
use anyhow::Result;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;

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
}

impl AgentReport {
    /// 추정 복구분까지 포함한 전체 누적
    pub fn lifetime(&self) -> Tokens {
        let mut t = self.usage.all;
        t += self.recovered;
        t
    }
}

/// 모든 에이전트의 새 기록을 장부에 반영한다. 읽지 못한 항목은 건너뛰고 이유를 모아 돌려준다.
pub fn scan(store: &Store, cfg: &Config) -> Vec<String> {
    let mut errors = Vec::new();
    claude::scan(store, cfg, &mut errors);
    codex::scan(store, cfg, &mut errors);
    gemini::scan(store, cfg, &mut errors);
    opencode::scan(store, cfg, &mut errors);
    errors
}

pub fn report(store: &Store, cfg: &Config, now: i64) -> Result<Vec<AgentReport>> {
    let mut usage = store.usage(Periods::local_now())?;
    let mut limits = store.limits(now)?;
    let mut out = Vec::new();
    for source in Source::ALL {
        let installed = match source {
            Source::ClaudeCode => !paths::claude_dirs(cfg).is_empty(),
            Source::Cowork => false,
            Source::Codex => !paths::codex_dirs(cfg).is_empty(),
            Source::Gemini => !paths::gemini_dirs(cfg).is_empty(),
            Source::OpenCode => !paths::opencode_dirs(cfg).is_empty(),
        };
        let u = usage.remove(&source);
        let l = limits.remove(&source).unwrap_or_default();
        if !installed && u.is_none() && l.is_empty() {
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
        out.push(AgentReport { source, usage: u.unwrap_or_default(), limits: l, recovered, logged_out });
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
    let mut out = Vec::new();
    ruzstd::decoding::StreamingDecoder::new(BufReader::new(std::fs::File::open(path)?))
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
