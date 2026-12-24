//! 운영체제별 처리: 한글 글꼴, 아이콘, 자동 실행, 둥근 모서리.

use eframe::egui;
use std::sync::Arc;

/// 운영체제에 설치된 한글 글꼴을 사용한다. egui 기본 글꼴에는 한글이 없다.
pub fn install_korean_font(ctx: &egui::Context) -> bool {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let candidates = [
        format!(r"{win}\Fonts\malgun.ttf"),
        "/System/Library/Fonts/AppleSDGothicNeo.ttc".into(),
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc".into(),
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc".into(),
        "/usr/share/fonts/truetype/nanum/NanumGothic.ttf".into(),
    ];
    let custom = std::env::var("AI_USAGE_FONT").ok();
    let Some(data) = custom.iter().chain(&candidates).find_map(|p| std::fs::read(p).ok()) else {
        return false;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("korean".into(), Arc::new(egui::FontData::from_owned(data)));
    for list in fonts.families.values_mut() {
        list.insert(0, "korean".into());
    }
    ctx.set_fonts(fonts);
    true
}

/// 작업 표시줄 아이콘: 어두운 배경 위에 막대 세 개
pub fn icon() -> egui::IconData {
    const N: u32 = 64;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let bar = [(12, 30), (27, 14), (42, 38)]
                .iter()
                .any(|&(left, top)| (left..left + 10).contains(&x) && (top..52).contains(&y));
            rgba.extend(if bar { [74, 201, 126, 255] } else { [27, 29, 35, 255] });
        }
    }
    egui::IconData { rgba, width: N, height: N }
}

fn auto_launch() -> anyhow::Result<auto_launch::AutoLaunch> {
    let exe = std::env::current_exe()?.to_string_lossy().into_owned();
    Ok(auto_launch::AutoLaunchBuilder::new()
        .set_app_name("ai-usage-widget")
        .set_app_path(&exe)
        .set_windows_enable_mode(auto_launch::WindowsEnableMode::CurrentUser)
        .build()?)
}

pub fn autostart_enabled() -> bool {
    auto_launch().and_then(|a| Ok(a.is_enabled()?)).unwrap_or(false)
}

pub fn set_autostart(on: bool) -> anyhow::Result<()> {
    let a = auto_launch()?;
    if on {
        a.enable()?
    } else {
        a.disable()?
    }
    Ok(())
}

/// Windows 11에서 창 모서리를 둥글게 한다. 이전 버전에서는 무시된다.
#[cfg(windows)]
pub fn round_corners(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    let Ok(handle) = cc.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    let pref = DWMWCP_ROUND;
    // 안전성: hwnd는 방금 받은 유효한 창이고, 포인터와 크기는 같은 지역 변수를 가리킨다.
    unsafe {
        DwmSetWindowAttribute(
            h.hwnd.get() as _,
            DWMWA_WINDOW_CORNER_PREFERENCE as _,
            (&raw const pref).cast(),
            size_of_val(&pref) as u32,
        );
    }
}

#[cfg(not(windows))]
pub fn round_corners(_: &eframe::CreationContext<'_>) {}
