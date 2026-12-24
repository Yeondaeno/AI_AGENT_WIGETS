//! 실제 폴더 구조를 임시 홈에 만들어 전체 과정을 확인한다.

use ai_usage::config::Config;
use ai_usage::model::{Source, Tokens};
use ai_usage::sources::{self, AgentReport};
use ai_usage::store::Store;
use std::fs;
use std::io::Write;
use std::path::Path;

struct Env {
    dir: tempfile::TempDir,
    cfg: Config,
    store: Store,
}

impl Env {
    fn new() -> Env {
        let dir = tempfile::tempdir().unwrap();
        // 테스트를 실행하는 PC의 실제 기록이 섞이지 않게 기본 홈을 없는 폴더로 돌린다.
        unsafe {
            std::env::set_var("AI_USAGE_HOME", "/nonexistent-ai-usage-home");
            let dirs = ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "OPENCODE_DATA_DIR", "XDG_DATA_HOME"];
            let keys = ["OPENAI_API_KEY", "CODEX_API_KEY", "GEMINI_API_KEY", "GOOGLE_API_KEY"];
            for v in dirs.iter().chain(&keys) {
                std::env::remove_var(v);
            }
        }
        let store = Store::open(&dir.path().join("data/usage.db")).unwrap();
        let cfg = Config {
            extra_homes: vec![dir.path().join("home").to_string_lossy().into_owned()],
            ..Config::default()
        };
        Env { dir, cfg, store }
    }

    fn write(&self, rel: &str, text: &str) {
        let p = self.dir.path().join("home").join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn append(&self, rel: &str, text: &str) {
        let p = self.dir.path().join("home").join(rel);
        fs::OpenOptions::new().append(true).open(p).unwrap().write_all(text.as_bytes()).unwrap();
    }

    fn scan(&self) -> Vec<AgentReport> {
        let errors = sources::scan(&self.store, &self.cfg);
        assert!(errors.is_empty(), "{errors:?}");
        sources::report(&self.store, &self.cfg, chrono::Utc::now().timestamp()).unwrap()
    }

    fn get(&self, s: Source) -> AgentReport {
        self.scan().into_iter().find(|a| a.source == s).expect("에이전트가 보여야 함")
    }
}

fn t(input: u64, cache_read: u64, cache_write: u64, output: u64) -> Tokens {
    Tokens { input, cache_read, cache_write, output }
}

fn claude(id: &str, ts: &str, output: u64) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{ts}","requestId":"req_{id}","uuid":"u","message":{{"id":"{id}","model":"m","usage":{{"input_tokens":10,"cache_creation_input_tokens":20,"cache_read_input_tokens":300,"output_tokens":{output}}}}}}}"#
    ) + "\n"
}

#[test]
fn claude_counts_each_response_once() {
    let e = Env::new();
    let f = ".claude/projects/p/s1.jsonl";
    // 응답 하나가 두 줄로 나뉘고, 다른 세션 파일에도 복사된 상황
    e.write(f, &(claude("a", "2026-01-01T00:00:00Z", 5) + &claude("a", "2026-01-01T00:00:01Z", 50)));
    e.write(".claude/projects/p/s2/subagents/x.jsonl", &claude("a", "2026-01-01T00:00:00Z", 50));
    assert_eq!(e.get(Source::ClaudeCode).usage.all, t(10, 300, 20, 50));

    // 쓰는 중인 줄은 완성된 뒤에 센다
    let line = claude("b", "2026-01-01T00:01:00Z", 7);
    e.append(f, &line[..40]);
    assert_eq!(e.get(Source::ClaudeCode).usage.all.output, 50);
    e.append(f, &line[40..]);
    assert_eq!(e.get(Source::ClaudeCode).usage.all, t(20, 600, 40, 57));
}

#[test]
fn history_survives_log_deletion() {
    let e = Env::new();
    e.write(".claude/projects/p/s1.jsonl", &claude("a", "2025-01-01T00:00:00Z", 5));
    e.scan();
    fs::remove_dir_all(e.dir.path().join("home/.claude/projects")).unwrap();
    let r = e.get(Source::ClaudeCode);
    assert_eq!(r.usage.all, t(10, 300, 20, 5));
    assert_eq!(r.usage.month.total(), 0);
}

#[test]
fn stats_cache_fills_only_the_missing_part() {
    let e = Env::new();
    e.write(".claude/projects/p/s1.jsonl", &claude("a", "2026-01-01T00:00:00Z", 5));
    e.write(
        ".claude/stats-cache.json",
        r#"{"version":3,"lastComputedDate":"2026-01-02","modelUsage":{"m":{"inputTokens":110,"outputTokens":1005,"cacheReadInputTokens":300,"cacheCreationInputTokens":0,"costUSD":0}}}"#,
    );
    let r = e.get(Source::ClaudeCode);
    assert_eq!(r.recovered, t(100, 0, 0, 1000));
    assert_eq!(r.lifetime(), t(110, 300, 20, 1005));
}

#[test]
fn cowork_sessions_are_separate() {
    let e = Env::new();
    e.write(
        "AppData/Roaming/Claude/local-agent-mode-sessions/o/u/s/.claude/projects/p/x.jsonl",
        &claude("c", "2026-01-01T00:00:00Z", 5),
    );
    assert_eq!(e.get(Source::Cowork).usage.all.output, 5);
}

fn meta(id: &str, parent: Option<&str>) -> String {
    let fork = parent.map_or(String::new(), |p| format!(r#","forked_from_id":"{p}""#));
    format!(r#"{{"timestamp":"2026-01-01T00:00:00Z","type":"session_meta","payload":{{"id":"{id}"{fork}}}}}"#)
        + "\n"
}

/// 누적(total)과 직전 응답(last) 사용량을 담은 Codex 기록
fn codex(ts: &str, total: [u64; 3], last: [u64; 3], used: f64) -> String {
    let u = |[i, c, o]: [u64; 3]| {
        format!(
            r#"{{"input_tokens":{i},"cached_input_tokens":{c},"output_tokens":{o},"reasoning_output_tokens":1,"total_tokens":{}}}"#,
            i + o
        )
    };
    format!(
        r#"{{"timestamp":"{ts}","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{},"last_token_usage":{}}},"rate_limits":{{"limit_id":"codex","primary":{{"used_percent":{used},"window_minutes":300,"resets_at":4102444800}},"secondary":{{"used_percent":10.0,"window_minutes":10080,"resets_at":1}}}}}}}}"#,
        u(total),
        u(last)
    ) + "\n"
}

#[test]
fn codex_totals_forks_and_limits() {
    let e = Env::new();
    let now = chrono::Utc::now();
    let ts = |min: i64| (now - chrono::Duration::minutes(min)).to_rfc3339();
    let a = codex(&ts(30), [100, 80, 10], [100, 80, 10], 20.0);
    let b = codex(&ts(20), [300, 200, 30], [200, 120, 20], 30.0);
    let parent = ".codex/sessions/2026/01/01/rollout-2026-01-01T00-00-00-p.jsonl";
    // 마지막 기록이 한 번 더 반복된 상황
    e.write(parent, &(meta("p", None) + &a + &b + &b));
    let r = e.get(Source::Codex);
    assert_eq!(r.usage.all, t(100, 200, 0, 30));

    // 분기된 대화: 이전 기록이 새 시각으로 복사되고 새 응답 하나가 추가됨
    let child = meta("c", Some("p"))
        + &meta("p", None)
        + &codex(&ts(10), [100, 80, 10], [100, 80, 10], 20.0)
        + &codex(&ts(10), [300, 200, 30], [200, 120, 20], 30.0)
        + &codex(&ts(5), [400, 200, 35], [100, 0, 5], 42.0);
    e.write(".codex/sessions/2026/01/02/rollout-2026-01-02T00-00-00-c.jsonl", &child);
    let r = e.get(Source::Codex);
    assert_eq!(r.usage.all, t(200, 200, 0, 35));

    // 보관함으로 옮겨져도 그대로
    let home = e.dir.path().join("home");
    fs::create_dir_all(home.join(".codex/archived_sessions")).unwrap();
    fs::rename(home.join(parent), home.join(".codex/archived_sessions/rollout-2026-01-01T00-00-00-p.jsonl"))
        .unwrap();
    let r = e.get(Source::Codex);
    assert_eq!(r.usage.all, t(200, 200, 0, 35));

    let now = now.timestamp();
    assert_eq!(r.limits.len(), 2);
    assert_eq!((r.limits[0].label.as_str(), r.limits[0].remaining_percent(now)), ("5시간", 58.0));
    // 초기화 시각이 지난 한도는 다시 100%
    assert_eq!((r.limits[1].label.as_str(), r.limits[1].remaining_percent(now)), ("주간", 100.0));
}

#[test]
fn codex_resumes_from_saved_state() {
    let e = Env::new();
    let f = ".codex/sessions/rollout-1-p.jsonl";
    e.write(f, &(meta("p", None) + &codex("2026-01-01T00:00:00Z", [100, 0, 10], [100, 0, 10], 1.0)));
    e.scan();
    e.append(f, &codex("2026-01-01T00:01:00Z", [150, 0, 20], [50, 0, 10], 1.0));
    assert_eq!(e.get(Source::Codex).usage.all, t(150, 0, 0, 20));
}

#[test]
fn gemini_both_formats() {
    let e = Env::new();
    let msg = |id: &str| {
        format!(
            r#"{{"id":"{id}","timestamp":"2026-01-01T00:00:00.000Z","type":"gemini","model":"g","tokens":{{"input":100,"output":10,"cached":60,"thoughts":5,"tool":2,"total":117}}}}"#
        )
    };
    e.write(
        ".gemini/tmp/h/chats/session-old.json",
        &format!(
            "{{\n\"sessionId\":\"s1\",\n\"messages\":[{{\"id\":\"u\",\"type\":\"user\"}},{}]}}",
            msg("1")
        ),
    );
    e.write(
        ".gemini/tmp/h/chats/session-new.jsonl",
        &format!(
            "{{\"sessionId\":\"s2\"}}\n{}\n{}\n{{\"$set\":{{\"messages\":[{}]}}}}\n",
            msg("1"),
            msg("1"),
            msg("1")
        ),
    );
    assert_eq!(e.get(Source::Gemini).usage.all, t(84, 120, 0, 30));
}

#[test]
fn opencode_database() {
    let e = Env::new();
    let dir = e.dir.path().join("home/.local/share/opencode");
    fs::create_dir_all(&dir).unwrap();
    let db = rusqlite::Connection::open(dir.join("opencode.db")).unwrap();
    let data = |created: u64, done: &str, provider: &str| {
        format!(
            r#"{{"role":"assistant","modelID":"x","providerID":"{provider}","time":{{"created":{created}{done}}},"tokens":{{"input":5,"output":6,"reasoning":1,"cache":{{"read":7,"write":8}}}}}}"#
        )
    };
    let done = r#","completed":2"#;
    let table = |name: &str| {
        db.execute_batch(&format!(
            "CREATE TABLE {name}(id TEXT, session_id TEXT, time_created INT, time_updated INT, data TEXT)"
        ))
        .unwrap()
    };
    let add = |name: &str, id: &str, upd: i64, d: String| {
        db.execute(&format!("INSERT INTO {name} VALUES(?1,'s',1,?2,?3)"), rusqlite::params![id, upd, d])
            .unwrap()
    };
    table("message");
    add("message", "a", 1, data(1000, done, "openai"));
    add("message", "b", 2, data(2000, "", "openai")); // 진행 중
    add("message", "c", 3, data(3000, done, "claude-agent")); // Claude 쪽에서 셈
    assert_eq!(e.get(Source::OpenCode).usage.all, t(5, 7, 8, 7));
    // 2.x로 이전되면서 복사된 행과 새 행
    table("session_message");
    add("session_message", "a2", 4, data(1000, done, "openai"));
    add("session_message", "d", 5, data(4000, done, "openai"));
    assert_eq!(e.get(Source::OpenCode).usage.all, t(10, 14, 16, 14));
}

#[test]
fn nothing_installed_shows_nothing() {
    let e = Env::new();
    assert!(e.scan().is_empty());
    assert!(!Path::new("/nonexistent-ai-usage-home").exists());
}

#[test]
fn detects_logged_out_only_when_certain() {
    let e = Env::new();
    e.write(".codex/config.toml", "model = \"m\"\n");
    e.write(".gemini/tmp/x/logs.json", "[]");
    assert!(e.get(Source::Codex).logged_out);
    assert!(e.get(Source::Gemini).logged_out);
    // 로그인 정보를 운영체제 보관함에 두는 설정이면 알 수 없으므로 숨기지 않는다.
    e.write(".codex/config.toml", "cli_auth_credentials_store = \"keyring\"\n");
    e.write(".gemini/settings.json", r#"{"security":{"auth":{"selectedType":"oauth-personal"}}}"#);
    assert!(!e.get(Source::Codex).logged_out);
    assert!(!e.get(Source::Gemini).logged_out);
    e.write(".codex/config.toml", "");
    e.write(".codex/auth.json", "{}");
    assert!(!e.get(Source::Codex).logged_out);
}
