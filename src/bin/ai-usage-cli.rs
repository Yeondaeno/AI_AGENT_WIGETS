//! 위젯과 같은 정보를 터미널에서 보는 보조 프로그램. Claude Code 상태줄로도 쓰인다.

use ai_usage::{claude_limits, config::Config, format, paths, sources, statusline, store::Store};
use anyhow::{Result, bail};
use std::io::Read;

const HELP: &str = "사용법: ai-usage-cli [명령]
  report             사용량 표 (기본)
  report --json      JSON으로 출력
  claude-limits      Claude의 남은 사용량을 지금 확인
  connect-claude     Claude Code 상태줄에 연동
  disconnect-claude  연동 해제";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let now = chrono::Local::now().timestamp();
    let open = || Store::open(&paths::data_dir().join("usage.db"));
    match args[..] {
        [] | ["report"] => report(&open()?, now, false),
        ["report", "--json"] => report(&open()?, now, true),
        ["claude-limits"] => {
            let store = open()?;
            claude_limits::refresh(&store)?;
            report(&store, now, false)
        }
        ["statusline"] => {
            let mut input = String::new();
            std::io::stdin().read_to_string(&mut input)?;
            println!("{}", statusline::handle(&open()?, &input, now)?);
            Ok(())
        }
        ["connect-claude"] => {
            statusline::connect()?;
            println!("연동했습니다. Claude Code를 다시 시작하면 적용됩니다.");
            Ok(())
        }
        ["disconnect-claude"] => {
            statusline::disconnect()?;
            println!("연동을 해제했습니다.");
            Ok(())
        }
        ["help" | "--help" | "-h"] => {
            println!("{HELP}");
            Ok(())
        }
        _ => bail!("알 수 없는 명령입니다.\n{HELP}"),
    }
}

fn report(store: &Store, now: i64, json: bool) -> Result<()> {
    let (cfg, warning) = Config::load();
    let errors = sources::scan(store, &cfg);
    let agents = sources::report(store, &cfg, now)?;
    if json {
        let t = |t: ai_usage::model::Tokens| {
            serde_json::json!({"input": t.input, "cache_read": t.cache_read,
                "cache_write": t.cache_write, "output": t.output, "total": t.total()})
        };
        let list: Vec<_> = agents
            .iter()
            .map(|a| {
                serde_json::json!({
                    "agent": a.source.id(),
                    "today": t(a.usage.today), "last_7_days": t(a.usage.week),
                    "last_30_days": t(a.usage.month), "all_time": t(a.lifetime()),
                    "all_time_estimated_part": t(a.recovered),
                    "account_usage": a.account.map(|u| serde_json::json!({
                        "today_percent": u.today, "last_7_days_percent": u.week,
                        "today_since": u.today_since, "today_estimated": u.today_estimated,
                    })),
                    "limits": a.limits.iter().map(|l| serde_json::json!({
                        "id": l.id, "label": l.label,
                        "remaining_percent": l.remaining_percent(now),
                        "resets_at": l.resets_at, "observed_at": l.observed_at,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&list)?);
    } else {
        for a in &agents {
            println!("■ {}", a.source.name());
            for l in &a.limits {
                let reset = l
                    .resets_at
                    .filter(|t| *t > now)
                    .map_or(String::new(), |t| format!(", {} 후 초기화", format::duration(t - now)));
                println!(
                    "  {}: {} 남음 ({} 기준{reset})",
                    l.label,
                    format::percent_left(l.remaining_percent(now)),
                    format::ago(now - l.observed_at)
                );
            }
            if let Some(u) = &a.account {
                println!(
                    "  전체 사용량(주간 한도 기준): 오늘 {} | 7일 {}",
                    u.today_text(),
                    format::percent_used(u.week)
                );
            }
            println!(
                "  오늘 {} | 7일 {} | 30일 {} | 전체 {} ({} 토큰)",
                format::tokens(a.usage.today.total()),
                format::tokens(a.usage.week.total()),
                format::tokens(a.usage.month.total()),
                format::tokens(a.lifetime().total()),
                format::commas(a.lifetime().total()),
            );
            if a.recovered.total() > 0 {
                println!("  └ 전체 중 {}은 삭제된 로그의 추정치", format::tokens(a.recovered.total()));
            }
        }
        if agents.is_empty() {
            println!("이 PC에서 지원하는 AI 에이전트의 기록을 찾지 못했습니다.");
        }
    }
    for e in warning.iter().chain(&errors) {
        eprintln!("주의: {e}");
    }
    Ok(())
}
