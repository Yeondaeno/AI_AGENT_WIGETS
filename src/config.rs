//! 사용자 설정(`config.json`).

use crate::model::Source;
use crate::paths;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// 운영체제 설정을 따른다
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub always_on_top: bool,
    /// 도넛 그래프로 작게 보기
    pub compact: bool,
    /// 링과 퍼센트만 보기. 풀면 `compact`에 따라 돌아간다.
    pub mini: bool,
    pub theme: Theme,
    /// 유리가 비치는 정도(0~0.45)
    pub transparency: f32,
    /// 화면에서 숨길 AI. `Source::id` 값
    pub hidden: Vec<String>,
    pub hide_logged_out: bool,
    /// `claude -p /usage` 로 Claude의 남은 사용량을 주기적으로 확인할지 여부
    pub query_claude_usage: bool,
    pub claude_query_minutes: u64,
    pub scan_seconds: u64,
    /// 추가로 읽을 홈 폴더. 예: `\\wsl$\Ubuntu\home\me`
    pub extra_homes: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            always_on_top: true,
            compact: false,
            mini: false,
            theme: Theme::System,
            transparency: 0.12,
            hidden: Vec::new(),
            hide_logged_out: false,
            query_claude_usage: true,
            claude_query_minutes: 5,
            scan_seconds: 30,
            extra_homes: Vec::new(),
        }
    }
}

impl Config {
    pub fn is_hidden(&self, s: Source) -> bool {
        self.hidden.iter().any(|h| h == s.id())
    }

    pub fn set_hidden(&mut self, s: Source, hide: bool) {
        self.hidden.retain(|h| h != s.id());
        if hide {
            self.hidden.push(s.id().into());
        }
    }

    pub fn path() -> PathBuf {
        paths::data_dir().join("config.json")
    }

    /// 파일이 없으면 기본값. 내용이 깨졌으면 기본값과 함께 이유를 돌려준다.
    pub fn load() -> (Config, Option<String>) {
        let Ok(text) = std::fs::read_to_string(Self::path()) else {
            return (Config::default(), None);
        };
        // 메모장이 붙이는 BOM 때문에 읽기가 실패하지 않도록 한다.
        match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
            Ok(c) => (c, None),
            Err(e) => (Config::default(), Some(format!("config.json 형식 오류로 기본 설정 사용: {e}"))),
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        std::fs::create_dir_all(paths::data_dir())?;
        std::fs::write(Self::path(), serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}
