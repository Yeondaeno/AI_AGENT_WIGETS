//! 에이전트들이 기록을 남기는 위치.

use crate::config::Config;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// 위젯 자신의 데이터 폴더. Windows: `%LOCALAPPDATA%\ai-usage-widget`
pub fn data_dir() -> PathBuf {
    std::env::var_os("AI_USAGE_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| {
        dirs::data_local_dir().unwrap_or_else(|| home().join(".local/share")).join("ai-usage-widget")
    })
}

pub fn home() -> PathBuf {
    std::env::var_os("AI_USAGE_HOME").map(PathBuf::from).or_else(dirs::home_dir).unwrap_or_default()
}

/// 기본 홈 폴더 + 사용자가 설정에 추가한 홈 폴더(WSL, 백업 등).
fn homes(cfg: &Config) -> Vec<PathBuf> {
    std::iter::once(home()).chain(cfg.extra_homes.iter().map(PathBuf::from)).collect()
}

fn env_dirs(var: &str) -> Vec<PathBuf> {
    std::env::var(var)
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// 존재하는 폴더만, 같은 폴더를 가리키는 중복은 빼고 돌려준다.
fn existing(dirs: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for d in dirs {
        let Ok(real) = d.canonicalize() else { continue };
        if real.is_dir() && !seen.contains(&real) {
            seen.push(real);
            out.push(d);
        }
    }
    out
}

pub fn claude_dirs(cfg: &Config) -> Vec<PathBuf> {
    let mut dirs = env_dirs("CLAUDE_CONFIG_DIR");
    for h in homes(cfg) {
        dirs.push(h.join(".claude"));
        dirs.push(h.join(".config/claude"));
    }
    existing(dirs)
}

/// Claude 데스크톱 앱의 데이터 폴더들.
pub fn claude_app_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![
        home.join("AppData/Roaming/Claude"),
        home.join("AppData/Local/Claude-Data"),
        home.join("AppData/Local/Claude-3p"),
        home.join("Library/Application Support/Claude"),
        home.join(".config/Claude"),
    ];
    // Microsoft Store(MSIX) 설치본은 가상화된 위치에 저장한다.
    if let Ok(rd) = std::fs::read_dir(home.join("AppData/Local/Packages")) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("Claude_") {
                dirs.push(e.path().join("LocalCache/Roaming/Claude"));
            }
        }
    }
    existing(dirs)
}

/// Cowork 세션 안에 있는 `.claude/projects` 폴더들.
pub fn cowork_project_dirs(cfg: &Config) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for base in homes(cfg).iter().flat_map(|h| claude_app_dirs(h)) {
        for sub in ["local-agent-mode-sessions", "claude-code-sessions"] {
            find_claude_projects(&base.join(sub), 6, &mut found);
        }
    }
    existing(found)
}

/// 작업 폴더 전체를 뒤지지 않도록, 깊이를 제한하고 `.claude`를 찾으면 멈춘다.
fn find_claude_projects(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let projects = dir.join(".claude/projects");
    if projects.is_dir() {
        out.push(projects);
        return;
    }
    if depth == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) && e.file_name() != "node_modules" {
            find_claude_projects(&e.path(), depth - 1, out);
        }
    }
}

pub fn codex_dirs(cfg: &Config) -> Vec<PathBuf> {
    let mut dirs = env_dirs("CODEX_HOME");
    dirs.extend(homes(cfg).into_iter().map(|h| h.join(".codex")));
    existing(dirs)
}

pub fn gemini_dirs(cfg: &Config) -> Vec<PathBuf> {
    existing(homes(cfg).into_iter().map(|h| h.join(".gemini/tmp")))
}

pub fn opencode_dirs(cfg: &Config) -> Vec<PathBuf> {
    let mut dirs = env_dirs("OPENCODE_DATA_DIR");
    dirs.extend(env_dirs("XDG_DATA_HOME").into_iter().map(|d| d.join("opencode")));
    dirs.extend(homes(cfg).into_iter().map(|h| h.join(".local/share/opencode")));
    existing(dirs)
}

/// 환경 변수로 정한 폴더와, 홈 폴더 아래의 기본 위치들
fn agent_dirs(cfg: &Config, var: &str, places: &[&str]) -> Vec<PathBuf> {
    let mut dirs = env_dirs(var);
    dirs.extend(homes(cfg).iter().flat_map(|h| places.iter().map(|p| h.join(p))));
    existing(dirs)
}

pub fn kilo_dirs(cfg: &Config) -> Vec<PathBuf> {
    let mut dirs = env_dirs("XDG_DATA_HOME").into_iter().map(|d| d.join("kilo")).collect::<Vec<_>>();
    dirs.extend(homes(cfg).into_iter().map(|h| h.join(".local/share/kilo")));
    existing(dirs)
}

pub fn grok_dirs(cfg: &Config) -> Vec<PathBuf> {
    agent_dirs(cfg, "GROK_HOME", &[".grok"])
}

pub fn hermes_dirs(cfg: &Config) -> Vec<PathBuf> {
    agent_dirs(cfg, "HERMES_HOME", &[".hermes", "AppData/Local/hermes"])
}

pub fn copilot_dirs(cfg: &Config) -> Vec<PathBuf> {
    agent_dirs(cfg, "COPILOT_HOME", &[".copilot"])
}

pub fn qwen_dirs(cfg: &Config) -> Vec<PathBuf> {
    agent_dirs(cfg, "QWEN_HOME", &[".qwen"])
}

pub fn kimi_dirs(cfg: &Config) -> Vec<PathBuf> {
    agent_dirs(cfg, "KIMI_CODE_HOME", &[".kimi-code", ".kimi"])
}

pub fn cline_dirs(cfg: &Config) -> Vec<PathBuf> {
    agent_dirs(cfg, "CLINE_DATA_DIR", &[".cline/data"])
}

pub fn pi_dirs(cfg: &Config) -> Vec<PathBuf> {
    agent_dirs(cfg, "PI_CODING_AGENT_DIR", &[".pi/agent"])
}

pub fn openclaw_dirs(cfg: &Config) -> Vec<PathBuf> {
    agent_dirs(cfg, "OPENCLAW_STATE_DIR", &[".openclaw"])
}

/// `dir` 아래에서 확장자가 맞는 파일을 이름순으로 찾는다.
pub fn files_with_suffix(dir: &Path, suffixes: &[&str]) -> Vec<PathBuf> {
    WalkDir::new(dir)
        .sort_by_file_name()
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            let name = e.file_name().to_string_lossy();
            suffixes.iter().any(|s| name.ends_with(s))
        })
        .map(|e| e.into_path())
        .collect()
}
