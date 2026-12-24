//! 실제 폴더 구조를 임시 홈에 만들어 전체 과정을 확인한다.

use ai_usage::config::Config;
use ai_usage::model::{Limit, Source, Tokens};
use ai_usage::sources::{self, AgentReport};
use ai_usage::store::{Periods, Store};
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
            let dirs = [
                "CLAUDE_CONFIG_DIR",
                "CODEX_HOME",
                "OPENCODE_DATA_DIR",
                "XDG_DATA_HOME",
                "GROK_HOME",
                "HERMES_HOME",
                "COPILOT_HOME",
                "QWEN_HOME",
                "KIMI_CODE_HOME",
                "CLINE_DATA_DIR",
                "PI_CODING_AGENT_DIR",
                "OPENCLAW_STATE_DIR",
            ];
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

    fn count(&self, sql: &str) -> i64 {
        let db = rusqlite::Connection::open(self.dir.path().join("data/usage.db")).unwrap();
        db.query_row(sql, [], |r| r.get(0)).unwrap()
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

/// Claude Code가 차례마다 적는 합계 한 줄
fn cost(start: u64, [input, cache_read, cache_write, output]: [u64; 4]) -> String {
    format!(
        r#"{{"type":"cost-state","sessionId":"s","startTime":{start},"modelUsage":{{"claude-opus-5-6[1m]":{{"inputTokens":{input},"outputTokens":{output},"cacheReadInputTokens":{cache_read},"cacheCreationInputTokens":{cache_write}}}}}}}"#
    ) + "\n"
}

#[test]
fn claude_adds_requests_missing_from_the_transcript() {
    let e = Env::new();
    let a = claude("m1", "2026-01-01T03:00:00Z", 50);
    // 하위 에이전트의 응답은 다른 파일에 있지만 합계에는 이미 들어 있다.
    let sub = claude("sub", "2026-01-01T03:01:00Z", 50);
    e.write(".claude/projects/p/s1/subagents/agent-1.jsonl", &sub);
    e.write(".claude/projects/p/s1.jsonl", &a);
    let one = e.get(Source::ClaudeCode).usage.all;
    let both = [one.input, one.cache_read, one.cache_write, one.output];
    // 합계가 기록과 같으면 더할 것이 없다.
    e.append(".claude/projects/p/s1.jsonl", &cost(7, both));
    assert_eq!(e.get(Source::ClaudeCode).usage.all, one);
    // 대화 요약에 쓴 만큼 합계가 더 크면 그 차이만 더하고, 다시 읽어도 그대로다.
    let more = [both[0] + 5, both[1] + 1000, both[2], both[3] + 9];
    e.append(".claude/projects/p/s1.jsonl", &cost(7, more));
    let want = t(one.input + 5, one.cache_read + 1000, one.cache_write, one.output + 9);
    assert_eq!(e.get(Source::ClaudeCode).usage.all, want);
    assert_eq!(e.get(Source::ClaudeCode).usage.all, want);
    // 분기한 대화는 이전 응답과 합계를 물려받는다.
    e.write(".claude/projects/p/fork.jsonl", &(a.clone() + &cost(7, more)));
    assert_eq!(e.get(Source::ClaudeCode).usage.all, want);
    // 처음 설치해 한꺼번에 읽어도 같다.
    let fresh = Store::open(&e.dir.path().join("data/new.db")).unwrap();
    assert!(sources::scan(&fresh, &e.cfg).is_empty());
    let r = sources::report(&fresh, &e.cfg, 0).unwrap();
    assert_eq!(r[0].usage.all, want);
}

#[test]
fn claude_rereads_a_rewritten_transcript() {
    let e = Env::new();
    let path = ".claude/projects/p/s1.jsonl";
    e.write(path, &claude("m1", "2026-01-01T03:00:00Z", 10));
    let one = e.get(Source::ClaudeCode).usage.all.total();
    // 파일이 새로 쓰이며 예전보다 길어지면, 크기만 봐서는 앞쪽의 새 응답을 놓친다.
    let many: String = ["a", "b", "c"].iter().map(|id| claude(id, "2026-01-01T04:00:00Z", 10)).collect();
    e.write(path, &many);
    assert_eq!(e.get(Source::ClaudeCode).usage.all.total(), one * 4);
}

#[test]
fn cowork_joins_the_claude_card() {
    let e = Env::new();
    e.write(
        "AppData/Roaming/Claude/local-agent-mode-sessions/o/u/s/.claude/projects/p/x.jsonl",
        &claude("c", "2026-01-01T00:00:00Z", 5),
    );
    e.write(".claude/projects/p/y.jsonl", &claude("d", "2026-01-02T00:00:00Z", 7));
    let c = e.get(Source::ClaudeCode);
    assert_eq!((c.usage.all.output, c.cowork.output, c.usage.models.len()), (12, 5, 1));
    // 예전에 Cowork만 연결해 둔 설정도 그대로 통한다.
    let mut cfg = Config { connected: Some(vec!["cowork".into()]), ..Default::default() };
    assert!(cfg.is_connected(Source::ClaudeCode));
    cfg.set_connected(Source::ClaudeCode, false);
    assert_eq!(cfg.connected, Some(vec![]));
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

/// 아래 형식은 각 프로그램을 실제로 실행해 얻은 기록에서 가져왔다.
/// 요청 하나가 입력 1000(그중 캐시 300), 출력 50(그중 추론 20)이다.
const ONE: Tokens = Tokens { input: 700, cache_read: 300, cache_write: 0, output: 50 };

#[test]
fn grok_turns() {
    let e = Env::new();
    let f = ".grok/sessions/%2Fw/s1/usage.json";
    let turn = |n: u32| {
        let u = r#""inputTokens":1000,"outputTokens":50,"cachedReadTokens":300,"cacheCreationTokens":0,"reasoningTokens":20,"totalTokens":1050"#;
        format!(
            r#"{{"turnNumber":{n},"endedAt":"2026-01-01T00:00:00.5Z",{u},"primaryModelId":"g","modelUsage":{{"g":{{{u}}}}}}}"#
        )
    };
    let file = |turns: &str| format!(r#"{{"sessionId":"s1","turns":[{turns}]}}"#);
    e.write(f, &file(&turn(1)));
    assert_eq!(e.get(Source::Grok).usage.all, ONE);
    e.write(f, &file(&format!("{},{}", turn(1), turn(2))));
    assert_eq!(e.get(Source::Grok).usage.all, t(1400, 600, 0, 100));
}

#[test]
fn hermes_counts_growth_of_running_totals() {
    let e = Env::new();
    let home = e.dir.path().join("home/AppData/Local/hermes");
    fs::create_dir_all(&home).unwrap();
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE sessions(id TEXT, model TEXT, started_at REAL, ended_at REAL);
         CREATE TABLE session_model_usage(session_id TEXT, model TEXT, task TEXT, input_tokens INT,
            output_tokens INT, cache_read_tokens INT, cache_write_tokens INT, reasoning_tokens INT, last_seen REAL);
         INSERT INTO sessions VALUES('s','h',1000.5,NULL);
         INSERT INTO session_model_usage VALUES('s','h','',700,50,300,0,20,1000.7);",
    )
    .unwrap();
    assert_eq!(e.get(Source::Hermes).usage.all, ONE);
    assert_eq!(e.get(Source::Hermes).usage.today.total(), 0);
    // 같은 대화를 오늘 이어 가면 늘어난 만큼만 오늘 사용량이 된다.
    let now = chrono::Utc::now().timestamp() as f64;
    db.execute("UPDATE session_model_usage SET input_tokens=1400, output_tokens=100, last_seen=?1", [now])
        .unwrap();
    let r = e.get(Source::Hermes);
    assert_eq!(r.usage.all, t(1400, 300, 0, 100));
    assert_eq!(r.usage.today, t(700, 0, 0, 50));
}

#[test]
fn copilot_prefers_request_records_over_totals() {
    let e = Env::new();
    let u = r#""inputTokens":1000,"outputTokens":50,"cacheReadTokens":300,"cacheWriteTokens":0,"reasoningTokens":20"#;
    let record = format!(
        r#"{{"type":"session.usage_record","data":{{"usage":{{"accounting":{{"sourceSessionId":"s","sequence":1}},"model":"m",{u}}}}},"id":"1","timestamp":"2026-01-01T00:00:00Z"}}"#
    ) + "\n";
    let shutdown = format!(
        r#"{{"type":"session.shutdown","data":{{"modelMetrics":{{"m":{{"usage":{{{u}}}}}}}}},"id":"2","timestamp":"2026-01-01T00:01:00Z"}}"#
    ) + "\n";
    e.write(".copilot/session-state/s/events.jsonl", &(record.clone() + &shutdown));
    // 분기한 대화에 복사된 기록
    e.write(".copilot/session-state/fork/events.jsonl", &record);
    assert_eq!(e.get(Source::Copilot).usage.all, ONE);
    // 요청별 기록이 없던 예전 버전
    e.write(".copilot/session-state/old/events.jsonl", &shutdown);
    assert_eq!(e.get(Source::Copilot).usage.all, t(1400, 600, 0, 100));
}

#[test]
fn qwen_does_not_count_the_same_request_twice() {
    let e = Env::new();
    let chat = |id: &str, ts: &str| {
        format!(
            r#"{{"uuid":"{id}","timestamp":"{ts}","type":"assistant","model":"q","usageMetadata":{{"promptTokenCount":1000,"candidatesTokenCount":50,"thoughtsTokenCount":20,"cachedContentTokenCount":300,"totalTokenCount":1050}}}}"#
        ) + "\n"
    };
    e.write(
        ".qwen/projects/p/chats/s.jsonl",
        &(chat("old", "2026-01-01T00:00:00Z") + &chat("new", "2026-02-01T00:00:05Z")),
    );
    e.write(
        ".qwen/usage/token-usage-2026-02.jsonl",
        "{\"id\":\"r\",\"timestamp\":\"2026-02-01T00:00:05Z\",\"model\":\"q\",\"inputTokens\":1000,\"outputTokens\":50,\"cachedTokens\":300,\"thoughtsTokens\":20,\"totalTokens\":1050}\n",
    );
    assert_eq!(e.get(Source::Qwen).usage.all, t(1400, 600, 0, 100));
}

#[test]
fn kimi_new_and_old_versions() {
    let e = Env::new();
    e.write(
        ".kimi-code/sessions/w/session_1/agents/main/wire.jsonl",
        "{\"type\":\"usage.record\",\"model\":\"k\",\"usage\":{\"inputOther\":700,\"output\":50,\"inputCacheRead\":300,\"inputCacheCreation\":0},\"usageScope\":\"turn\",\"time\":1767225600000}\n",
    );
    assert_eq!(e.get(Source::Kimi).usage.all, ONE);
    e.write(
        ".kimi/sessions/w/s/wire.jsonl",
        "{\"timestamp\":1760000000.5,\"message\":{\"type\":\"StatusUpdate\",\"payload\":{\"token_usage\":{\"input_other\":1,\"output\":2,\"input_cache_read\":3,\"input_cache_creation\":4}}}}\n",
    );
    assert_eq!(e.get(Source::Kimi).usage.all, t(701, 303, 4, 52));
}

#[test]
fn cline_messages() {
    let e = Env::new();
    e.write(
        ".cline/data/sessions/s/s.messages.json",
        r#"{"sessionId":"s","messages":[{"id":"u","role":"user","ts":1},{"id":"a","role":"assistant","ts":1767225600000,"modelInfo":{"id":"m"},"metrics":{"inputTokens":1000,"outputTokens":50,"cacheReadTokens":300,"cacheWriteTokens":0}}]}"#,
    );
    assert_eq!(e.get(Source::Cline).usage.all, ONE);
}

#[test]
fn pi_and_openclaw_share_a_format() {
    let e = Env::new();
    let line = r#"{"type":"message","id":"a","timestamp":"2026-01-01T00:00:00Z","message":{"role":"assistant","model":"m","usage":{"input":700,"output":50,"cacheRead":300,"cacheWrite":0},"timestamp":1767225600000}}"#;
    // 분기한 대화에는 같은 응답이 복사된다.
    e.write(".pi/agent/sessions/--w--/1_a.jsonl", &format!("{line}\n"));
    e.write(".pi/agent/sessions/--w--/2_b.jsonl", &format!("{line}\n"));
    assert_eq!(e.get(Source::Pi).usage.all, ONE);

    let dir = e.dir.path().join("home/.openclaw/agents/main/agent");
    fs::create_dir_all(&dir).unwrap();
    let db = rusqlite::Connection::open(dir.join("openclaw-agent.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE transcript_events(session_id TEXT, seq INT, event_json TEXT, created_at INT, event_zstd BLOB)",
    )
    .unwrap();
    db.execute("INSERT INTO transcript_events VALUES('s',1,?1,1767225600000,NULL)", [line]).unwrap();
    assert_eq!(e.get(Source::OpenClaw).usage.all, ONE);
}

#[test]
fn kilo_uses_the_opencode_format() {
    let e = Env::new();
    let dir = e.dir.path().join("home/.local/share/kilo");
    fs::create_dir_all(&dir).unwrap();
    let db = rusqlite::Connection::open(dir.join("kilo.db")).unwrap();
    db.execute_batch(
        r#"CREATE TABLE message(id TEXT, session_id TEXT, time_created INT, time_updated INT, data TEXT);
           INSERT INTO message VALUES('a','s',1,2,'{"role":"assistant","modelID":"m","providerID":"p","time":{"created":1767225600000,"completed":1767225601000},"tokens":{"input":700,"output":30,"reasoning":20,"cache":{"read":300,"write":0}}}');"#,
    )
    .unwrap();
    assert_eq!(e.get(Source::Kilo).usage.all, ONE);
    assert!(e.scan().iter().all(|a| a.source != Source::OpenCode));
}

#[test]
fn only_connected_agents_are_read_and_shown() {
    let mut e = Env::new();
    e.write(".claude/projects/p/s.jsonl", &claude("a", "2026-01-01T00:00:00Z", 5));
    e.write(".codex/config.toml", ""); // 설치만 하고 쓰지 않음
    e.write(".pi/agent/settings.json", "{}");
    // 처음에는 실제로 쓴 AI만 연결한다. 예전 버전에서 숨긴 AI는 뺀다.
    let first = e.scan();
    assert_eq!(first.len(), 3);
    assert_eq!(sources::in_use(&e.cfg, &first), [Source::ClaudeCode]);
    e.cfg.hidden = vec!["claude".into()];
    assert!(sources::in_use(&e.cfg, &first).is_empty());

    // 기록이 없는 AI도 직접 연결하면 보인다.
    e.cfg.set_connected(Source::Grok, true);
    let shown: Vec<_> = e.scan().iter().map(|a| a.source).collect();
    assert_eq!(shown, [Source::Grok]);
    // 끊은 동안 쌓인 기록은 다시 연결할 때 읽는다.
    e.append(".claude/projects/p/s.jsonl", &claude("b", "2026-01-01T00:01:00Z", 7));
    e.scan();
    e.cfg.set_connected(Source::ClaudeCode, true);
    assert_eq!(e.get(Source::ClaudeCode).usage.all.output, 12);
    e.cfg.set_connected(Source::ClaudeCode, false);
    assert!(e.scan().iter().all(|a| a.source != Source::ClaudeCode));
}

/// 사용률을 확인할 때마다 저장하면 오늘과 최근 7일에 쓴 양이 나온다.
#[test]
fn account_usage_comes_from_the_weekly_limit() {
    let e = Env::new();
    let today = Periods::local_now().today;
    let put = |ts: i64, used: f64| {
        let limit = |id: &str, used| Limit {
            id: id.into(),
            label: id.into(),
            used_percent: used,
            resets_at: Some(today + 3 * 86400),
            observed_at: ts,
        };
        let list = [limit("five_hour", 99.0), limit("seven_day", used)];
        e.store.set_limits(Source::ClaudeCode, "", &list).unwrap();
    };
    assert_eq!(e.store.account_usage(Source::ClaudeCode, Periods::local_now()).unwrap(), None);
    // 5분마다 같은 값이 와도 처음과 마지막만 남아 기록이 불어나지 않는다.
    (0..300).for_each(|i| put(today - 90_000 + i * 300, 20.0));
    put(today - 100_000, 1.0); // 늦게 도착한 옛 값
    put(today + 60, 23.0);
    let rows: i64 = e.count("SELECT COUNT(*) FROM limit_log WHERE id='seven_day'");
    assert_eq!(rows, 3);
    let u = e.store.account_usage(Source::ClaudeCode, Periods::local_now()).unwrap().unwrap();
    assert_eq!((u.week, u.today_since), (23.0, None));
    assert!(u.today > 0.0 && u.today <= 3.0);
}
