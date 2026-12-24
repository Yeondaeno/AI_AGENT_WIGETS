//! 모든 에이전트를 같은 기준으로 비교하기 위한 공통 자료형.

use std::ops::AddAssign;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    ClaudeCode,
    Cowork,
    Codex,
    Gemini,
    OpenCode,
    Grok,
    Hermes,
    Copilot,
    Qwen,
    Kimi,
    Kilo,
    Cline,
    Pi,
    OpenClaw,
}

impl Source {
    /// 화면에 나오는 순서
    pub const ALL: [Source; 14] = [
        Source::ClaudeCode,
        Source::Cowork,
        Source::Codex,
        Source::Gemini,
        Source::OpenCode,
        Source::Grok,
        Source::Hermes,
        Source::Copilot,
        Source::Qwen,
        Source::Kimi,
        Source::Kilo,
        Source::Cline,
        Source::Pi,
        Source::OpenClaw,
    ];

    /// DB에 저장되는 값이므로 바꾸면 기존 기록과 연결이 끊긴다.
    pub fn id(self) -> &'static str {
        match self {
            Source::ClaudeCode => "claude",
            Source::Cowork => "cowork",
            Source::Codex => "codex",
            Source::Gemini => "gemini",
            Source::OpenCode => "opencode",
            Source::Grok => "grok",
            Source::Hermes => "hermes",
            Source::Copilot => "copilot",
            Source::Qwen => "qwen",
            Source::Kimi => "kimi",
            Source::Kilo => "kilo",
            Source::Cline => "cline",
            Source::Pi => "pi",
            Source::OpenClaw => "openclaw",
        }
    }

    pub fn from_id(id: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|s| s.id() == id)
    }

    /// 화면에서 함께 보여줄 AI. Cowork는 Claude와 한도를 나눠 쓰므로 Claude 카드에 합친다.
    pub fn card(self) -> Source {
        match self {
            Source::Cowork => Source::ClaudeCode,
            s => s,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Source::ClaudeCode => "Claude",
            Source::Cowork => "Claude Cowork",
            Source::Codex => "ChatGPT",
            Source::Gemini => "Gemini CLI",
            Source::OpenCode => "OpenCode",
            Source::Grok => "Grok",
            Source::Hermes => "Hermes Agent",
            Source::Copilot => "GitHub Copilot CLI",
            Source::Qwen => "Qwen Code",
            Source::Kimi => "Kimi Code",
            Source::Kilo => "Kilo Code",
            Source::Cline => "Cline",
            Source::Pi => "Pi",
            Source::OpenClaw => "OpenClaw",
        }
    }

    /// 요금제의 남은 사용량까지 알 수 있는 AI. 나머지는 쓴 토큰만 PC에 기록한다.
    pub fn has_limits(self) -> bool {
        matches!(self, Source::ClaudeCode | Source::Codex)
    }
}

/// 네 항목은 서로 겹치지 않는다. 즉 단순 합이 전체 토큰 수다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    /// 캐시되지 않은 입력
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// 추론(thinking) 토큰을 포함한 출력
    pub output: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.cache_read + self.cache_write + self.output
    }

    pub fn without_cache_read(&self) -> u64 {
        self.total() - self.cache_read
    }

    pub fn saturating_sub(self, o: Tokens) -> Tokens {
        Tokens {
            input: self.input.saturating_sub(o.input),
            cache_read: self.cache_read.saturating_sub(o.cache_read),
            cache_write: self.cache_write.saturating_sub(o.cache_write),
            output: self.output.saturating_sub(o.output),
        }
    }
}

impl AddAssign for Tokens {
    fn add_assign(&mut self, o: Tokens) {
        self.input += o.input;
        self.cache_read += o.cache_read;
        self.cache_write += o.cache_write;
        self.output += o.output;
    }
}

/// 토큰을 사용한 응답 하나.
#[derive(Clone, Debug)]
pub struct Event {
    /// 같은 응답이 여러 파일에 복사돼도 한 번만 세기 위한 고유 키
    pub key: String,
    pub ts: i64,
    pub model: String,
    pub tokens: Tokens,
}

/// 요금제 한도 한 칸(예: 5시간, 주간).
#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    pub id: String,
    pub label: String,
    pub used_percent: f64,
    pub resets_at: Option<i64>,
    /// 이 값을 확인한 시각
    pub observed_at: i64,
}

impl Limit {
    /// 확인한 뒤 초기화 시각이 지났다면 한도는 다시 가득 찬 상태다.
    pub fn is_reset(&self, now: i64) -> bool {
        self.resets_at.is_some_and(|t| t <= now)
    }

    pub fn remaining_percent(&self, now: i64) -> f64 {
        if self.is_reset(now) { 100.0 } else { (100.0 - self.used_percent).clamp(0.0, 100.0) }
    }
}
