//! 사용 기록 장부(SQLite).
//!
//! Claude Code는 30일, Gemini CLI도 기본 30일이 지나면 원본 로그를 지운다.
//! 한 번 읽은 기록은 이 장부에 남기 때문에 원본이 지워져도 누적량이 줄지 않는다.

use crate::account::{self, AccountUsage, Reading, SESSION, WEEKLY};
use crate::model::{Event, Limit, Source, Tokens};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;
use xxhash_rust::xxh3::xxh3_128;

pub struct Store {
    pub(crate) conn: Connection,
}

/// 파일을 어디까지 읽었는지. 다음 번에는 추가된 부분만 읽는다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileState {
    pub size: u64,
    pub mtime: i64,
    pub offset: u64,
    /// 파서가 이어 읽을 때 필요한 상태(JSON)
    pub parser: String,
}

#[derive(Clone, Debug, Default)]
pub struct ModelUsage {
    pub model: String,
    pub all: Tokens,
}

#[derive(Clone, Debug, Default)]
pub struct Usage {
    pub today: Tokens,
    pub week: Tokens,
    pub month: Tokens,
    pub all: Tokens,
    pub first_ts: Option<i64>,
    pub models: Vec<ModelUsage>,
}

impl Usage {
    pub fn merge(&mut self, o: Usage) {
        self.today += o.today;
        self.week += o.week;
        self.month += o.month;
        self.all += o.all;
        self.first_ts = self.first_ts.into_iter().chain(o.first_ts).min();
        for m in o.models {
            match self.models.iter_mut().find(|n| n.model == m.model) {
                Some(n) => n.all += m.all,
                None => self.models.push(m),
            }
        }
        self.models.sort_by_key(|m| std::cmp::Reverse(m.all.total()));
    }
}

/// 기간별 합계의 시작 시각.
#[derive(Clone, Copy, Debug)]
pub struct Periods {
    pub today: i64,
    pub week: i64,
    pub month: i64,
}

impl Periods {
    /// 오늘 0시(현지 시간), 오늘 포함 최근 7일, 30일
    pub fn local_now() -> Periods {
        let today = chrono::Local::now().date_naive();
        let start = |days| local_midnight(today - chrono::Days::new(days));
        Periods { today: start(0), week: start(6), month: start(29) }
    }
}

pub fn local_midnight(d: chrono::NaiveDate) -> i64 {
    let t = d.and_hms_opt(0, 0, 0).expect("자정은 항상 유효");
    // 서머타임으로 자정이 없는 지역에서는 UTC 기준으로 대신한다.
    t.and_local_timezone(chrono::Local).earliest().map_or_else(|| t.and_utc().timestamp(), |t| t.timestamp())
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path).with_context(|| format!("{} 열기 실패", path.display()))?;
        // 위젯과 상태줄 프로그램이 동시에 쓸 수 있다.
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS events(
                source TEXT NOT NULL, key BLOB NOT NULL, ts INTEGER NOT NULL, model TEXT NOT NULL,
                input INTEGER NOT NULL, cache_read INTEGER NOT NULL,
                cache_write INTEGER NOT NULL, output INTEGER NOT NULL,
                PRIMARY KEY(source, key)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS files(
                path TEXT PRIMARY KEY, size INTEGER NOT NULL, mtime INTEGER NOT NULL,
                offset INTEGER NOT NULL, parser TEXT NOT NULL) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS codex_roots(thread TEXT PRIMARY KEY, root TEXT NOT NULL) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS limits(
                source TEXT NOT NULL, id TEXT NOT NULL, label TEXT NOT NULL, used REAL NOT NULL,
                resets_at INTEGER, observed_at INTEGER NOT NULL, pos INTEGER NOT NULL,
                PRIMARY KEY(source, id)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS limit_log(
                source TEXT NOT NULL, id TEXT NOT NULL, ts INTEGER NOT NULL,
                used REAL NOT NULL, resets_at INTEGER,
                PRIMARY KEY(source, id, ts)) WITHOUT ROWID;",
        )?;
        Ok(Store { conn })
    }

    /// 묶음 저장. 중간에 실패하면 통째로 취소되어 다음 번에 다시 읽는다.
    pub fn transaction<T>(&self, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        let tx = self.conn.unchecked_transaction()?;
        let out = f(self)?;
        tx.commit()?;
        Ok(out)
    }

    /// 같은 키가 다시 오면 더하지 않고 큰 값으로 맞춘다.
    /// (Claude Code는 응답 하나를 여러 줄로 나눠 쓰며 출력 토큰이 점점 커질 수 있다.)
    pub fn add_event(&self, source: Source, e: &Event) -> Result<()> {
        if e.tokens.total() == 0 {
            return Ok(());
        }
        let key = xxh3_128(e.key.as_bytes()).to_be_bytes();
        let t = &e.tokens;
        self.conn
            .prepare_cached(
                "INSERT INTO events VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
                 ON CONFLICT(source,key) DO UPDATE SET
                    ts=MIN(ts,excluded.ts), input=MAX(input,excluded.input),
                    cache_read=MAX(cache_read,excluded.cache_read),
                    cache_write=MAX(cache_write,excluded.cache_write),
                    output=MAX(output,excluded.output)",
            )?
            .execute(params![
                source.id(),
                &key[..],
                e.ts,
                e.model,
                t.input as i64,
                t.cache_read as i64,
                t.cache_write as i64,
                t.output as i64
            ])?;
        Ok(())
    }

    pub fn file_state(&self, path: &str) -> Result<Option<FileState>> {
        Ok(self
            .conn
            .prepare_cached("SELECT size,mtime,offset,parser FROM files WHERE path=?1")?
            .query_row([path], |r| {
                Ok(FileState {
                    size: r.get::<_, i64>(0)? as u64,
                    mtime: r.get(1)?,
                    offset: r.get::<_, i64>(2)? as u64,
                    parser: r.get(3)?,
                })
            })
            .optional()?)
    }

    /// `dir` 아래에서 읽었던 파일들의 경로와 파서 상태
    pub fn parser_states(&self, dir: &str) -> Result<Vec<(String, String)>> {
        let mut st =
            self.conn.prepare_cached("SELECT path,parser FROM files WHERE substr(path,1,length(?1))=?1")?;
        let rows = st.query_map([dir], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn set_file_state(&self, path: &str, s: &FileState) -> Result<()> {
        self.conn.prepare_cached("INSERT OR REPLACE INTO files VALUES(?1,?2,?3,?4,?5)")?.execute(params![
            path,
            s.size as i64,
            s.mtime,
            s.offset as i64,
            s.parser
        ])?;
        Ok(())
    }

    /// Codex 대화를 분기(fork)하면 이전 기록이 새 파일로 복사된다.
    /// 최초 대화의 ID를 공통 키로 써서 복사본을 두 번 세지 않는다.
    pub fn codex_root(&self, thread: &str, parent: Option<&str>) -> Result<String> {
        let lookup = |id: &str| -> Result<Option<String>> {
            Ok(self
                .conn
                .prepare_cached("SELECT root FROM codex_roots WHERE thread=?1")?
                .query_row([id], |r| r.get(0))
                .optional()?)
        };
        if let Some(root) = lookup(thread)? {
            return Ok(root);
        }
        let root = match parent {
            Some(p) => lookup(p)?.unwrap_or_else(|| p.to_string()),
            None => thread.to_string(),
        };
        self.conn.execute("INSERT INTO codex_roots VALUES(?1,?2)", [thread, &root])?;
        Ok(root)
    }

    /// `prefix`로 시작하는 한도 묶음을 새 값으로 교체한다. 더 오래된 관측값이면 무시한다.
    pub fn set_limits(&self, source: Source, prefix: &str, limits: &[Limit]) -> Result<()> {
        let Some(observed) = limits.iter().map(|l| l.observed_at).max() else {
            return Ok(());
        };
        let len = prefix.chars().count() as i64;
        let newest: Option<i64> = self.conn.query_row(
            "SELECT MAX(observed_at) FROM limits WHERE source=?1 AND substr(id,1,?3)=?2",
            params![source.id(), prefix, len],
            |r| r.get(0),
        )?;
        if newest.is_some_and(|n| n > observed) {
            return Ok(());
        }
        self.conn.execute(
            "DELETE FROM limits WHERE source=?1 AND substr(id,1,?3)=?2",
            params![source.id(), prefix, len],
        )?;
        for (pos, l) in limits.iter().enumerate() {
            self.put_limit(source, l, pos as i64)?;
        }
        Ok(())
    }

    /// 다른 한도는 그대로 두고 한 칸만 갱신한다.
    pub fn put_limit(&self, source: Source, l: &Limit, pos: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO limits VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(source,id) DO UPDATE SET label=excluded.label, used=excluded.used,
                resets_at=excluded.resets_at, observed_at=excluded.observed_at, pos=excluded.pos
             WHERE excluded.observed_at >= observed_at",
            params![source.id(), l.id, l.label, l.used_percent, l.resets_at, l.observed_at, pos],
        )?;
        if source == Source::ClaudeCode && [WEEKLY, SESSION].contains(&l.id.as_str()) {
            self.log_limit(source, l)?;
        }
        Ok(())
    }

    /// 사용률의 변화를 남긴다. 값이 그대로인 동안은 처음과 마지막 시각만 둔다.
    fn log_limit(&self, source: Source, l: &Limit) -> Result<()> {
        let last = self.limit_log(source, &l.id, "DESC LIMIT 2")?;
        if last.first().is_some_and(|p| p.ts >= l.observed_at) {
            return Ok(());
        }
        let new = Reading { ts: l.observed_at, used: l.used_percent, resets_at: l.resets_at };
        if let [a, b] = last[..]
            && [a, b].iter().all(|p| (p.used, p.resets_at) == (new.used, new.resets_at))
        {
            self.conn.execute(
                "DELETE FROM limit_log WHERE source=?1 AND id=?2 AND ts=?3",
                params![source.id(), l.id, a.ts],
            )?;
        }
        self.conn.execute(
            "INSERT INTO limit_log VALUES(?1,?2,?3,?4,?5)",
            params![source.id(), l.id, new.ts, new.used, new.resets_at],
        )?;
        self.conn.execute("DELETE FROM limit_log WHERE ts < ?1", [l.observed_at - 15 * 86400])?;
        Ok(())
    }

    fn limit_log(&self, source: Source, id: &str, order: &str) -> Result<Vec<Reading>> {
        let sql =
            format!("SELECT ts,used,resets_at FROM limit_log WHERE source=?1 AND id=?2 ORDER BY ts {order}");
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st.query_map([source.id(), id], |r| {
            Ok(Reading { ts: r.get(0)?, used: r.get(1)?, resets_at: r.get(2)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 계정 전체에서 쓴 양. 확인한 적이 없으면 None
    pub fn account_usage(&self, source: Source, p: Periods) -> Result<Option<AccountUsage>> {
        let log = |id| self.limit_log(source, id, "ASC");
        Ok(account::usage(&log(WEEKLY)?, &log(SESSION)?, p.today, p.week))
    }

    /// 35일 넘게 갱신되지 않은 한도는 의미가 없으므로 제외한다.
    pub fn limits(&self, now: i64) -> Result<BTreeMap<Source, Vec<Limit>>> {
        let mut out: BTreeMap<Source, Vec<Limit>> = BTreeMap::new();
        let mut st = self.conn.prepare_cached(
            "SELECT source,id,label,used,resets_at,observed_at FROM limits
             WHERE observed_at > ?1 ORDER BY source, pos, id",
        )?;
        let rows = st.query_map([now - 35 * 86400], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Limit {
                    id: r.get(1)?,
                    label: r.get(2)?,
                    used_percent: r.get(3)?,
                    resets_at: r.get(4)?,
                    observed_at: r.get(5)?,
                },
            ))
        })?;
        for row in rows {
            let (src, limit) = row?;
            if let Some(src) = Source::from_id(&src) {
                out.entry(src).or_default().push(limit);
            }
        }
        Ok(out)
    }

    pub fn usage(&self, p: Periods) -> Result<BTreeMap<Source, Usage>> {
        let mut st = self.conn.prepare_cached(
            "SELECT source, model,
                CASE WHEN ts>=?1 THEN 0 WHEN ts>=?2 THEN 1 WHEN ts>=?3 THEN 2 ELSE 3 END AS bucket,
                MIN(ts), SUM(input), SUM(cache_read), SUM(cache_write), SUM(output)
             FROM events GROUP BY source, model, bucket",
        )?;
        let rows = st.query_map([p.today, p.week, p.month], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                Tokens {
                    input: r.get::<_, i64>(4)? as u64,
                    cache_read: r.get::<_, i64>(5)? as u64,
                    cache_write: r.get::<_, i64>(6)? as u64,
                    output: r.get::<_, i64>(7)? as u64,
                },
            ))
        })?;
        let mut out: BTreeMap<Source, Usage> = BTreeMap::new();
        for row in rows {
            let (src, model, bucket, first, t) = row?;
            let Some(src) = Source::from_id(&src) else { continue };
            let u = out.entry(src).or_default();
            if bucket <= 0 {
                u.today += t;
            }
            if bucket <= 1 {
                u.week += t;
            }
            if bucket <= 2 {
                u.month += t;
            }
            u.all += t;
            u.first_ts = Some(u.first_ts.map_or(first, |f| f.min(first)));
            match u.models.iter_mut().find(|m| m.model == model) {
                Some(m) => m.all += t,
                None => u.models.push(ModelUsage { model, all: t }),
            }
        }
        for u in out.values_mut() {
            u.models.sort_by_key(|m| std::cmp::Reverse(m.all.total()));
        }
        Ok(out)
    }

    /// `before` 이전에 장부에 기록된 합계
    pub fn total_before(&self, source: Source, before: i64) -> Result<Tokens> {
        Ok(self.conn.query_row(
            "SELECT IFNULL(SUM(input),0), IFNULL(SUM(cache_read),0),
                    IFNULL(SUM(cache_write),0), IFNULL(SUM(output),0)
             FROM events WHERE source=?1 AND ts<?2",
            params![source.id(), before],
            |r| {
                Ok(Tokens {
                    input: r.get::<_, i64>(0)? as u64,
                    cache_read: r.get::<_, i64>(1)? as u64,
                    cache_write: r.get::<_, i64>(2)? as u64,
                    output: r.get::<_, i64>(3)? as u64,
                })
            },
        )?)
    }
}
