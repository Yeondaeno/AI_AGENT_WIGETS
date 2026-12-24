//! 사용자 설정(`config.json`).

use crate::paths;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub always_on_top: bool,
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
            query_claude_usage: true,
            claude_query_minutes: 5,
            scan_seconds: 30,
            extra_homes: Vec::new(),
        }
    }
}

impl Config {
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
