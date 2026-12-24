//! 바탕화면 위젯.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod glass;
mod icons;
mod motion;
mod place;
mod platform;
mod theme;
mod tray;
mod ui;
mod worker;

use ai_usage::{config::Config, paths};
use eframe::egui;

fn main() -> anyhow::Result<()> {
    let dir = paths::data_dir();
    std::fs::create_dir_all(&dir)?;
    // 이미 떠 있으면 그 창을 보여주고 종료한다. 잠금은 프로그램이 끝나면 자동으로 풀린다.
    let lock = std::fs::File::create(dir.join("widget.lock"))?;
    if let Err(std::fs::TryLockError::WouldBlock) = lock.try_lock() {
        tray::show_running_widget();
        return Ok(());
    }

    let (cfg, warning) = Config::load();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("AI 사용량")
        .with_app_id("ai-usage-widget")
        .with_inner_size([ui::width(&cfg), 220.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_min_inner_size([40.0, 24.0]) // Windows의 기본 최소 너비보다 작게 줄일 수 있도록
        .with_resizable(false)
        // 최소화할 수 있는 창이면 바탕 화면 보기(Win+D)를 할 때 고정한 위젯까지 사라진다.
        .with_minimize_button(false)
        .with_icon(platform::icon());
    if cfg.always_on_top {
        viewport = viewport.with_always_on_top();
    }
    let options = eframe::NativeOptions {
        viewport,
        wgpu_options: platform::graphics(),
        persistence_path: Some(dir.join("window.ron")), // 창 위치 기억
        ..Default::default()
    };
    eframe::run_native(
        "ai-usage-widget",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, cfg, warning)))),
    )
    .map_err(|e| anyhow::anyhow!("창을 열지 못했습니다: {e}"))
}
