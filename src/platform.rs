//! 운영체제별 처리: 한글 글꼴, 아이콘, 자동 실행, 투명한 창.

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

/// 창과 작업 표시줄 아이콘
pub fn icon() -> egui::IconData {
    png(include_bytes!("../assets/icon-256.png"))
}

/// 작은 크기에서도 또렷하도록 미리 줄여 둔 아이콘
#[cfg(windows)]
pub fn tray_icon() -> egui::IconData {
    png(include_bytes!("../assets/icon-32.png"))
}

fn png(bytes: &[u8]) -> egui::IconData {
    eframe::icon_data::from_png_bytes(bytes).expect("프로그램에 포함된 그림")
}

/// 투명한 창을 그릴 수 있는 그래픽 설정. Windows에서는 DirectX 12의 합성 화면이 필요하다.
pub fn graphics() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::{egui_wgpu::WgpuSetup, wgpu};
    let mut options = eframe::NativeOptions::default().wgpu_options;
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_setup {
        setup.power_preference = wgpu::PowerPreference::LowPower;
        #[cfg(windows)]
        {
            setup.instance_descriptor.backend_options.dx12.presentation_system =
                wgpu::Dx12SwapchainKind::DxgiFromVisual;
            setup.native_adapter_selector = Some(Arc::new(|adapters, surface| {
                // 작은 위젯이므로 전기를 적게 쓰는 내장 그래픽을 먼저 고른다.
                let order = |a: &&wgpu::Adapter| {
                    let info = a.get_info();
                    let kind = match info.device_type {
                        wgpu::DeviceType::IntegratedGpu => 0,
                        wgpu::DeviceType::DiscreteGpu => 1,
                        _ => 2,
                    };
                    (info.backend != wgpu::Backend::Dx12, kind)
                };
                let usable = |a: &&wgpu::Adapter| surface.is_none_or(|s| a.is_surface_supported(s));
                adapters
                    .iter()
                    .filter(usable)
                    .min_by_key(order)
                    .cloned()
                    .ok_or_else(|| "그래픽 장치가 없음".into())
            }));
        }
    }
    options
}

/// 운영체제 설정에서 애니메이션을 켜 두었는지
pub fn animations_enabled() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut on: i32 = 1;
        // 안전성: 이 항목은 BOOL 하나를 돌려주며, 포인터는 살아 있는 지역 변수를 가리킨다.
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
        ok == 0 || on != 0
    }
    #[cfg(not(windows))]
    true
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

/// 유리 모양을 직접 그리므로 Windows 11이 덧씌우는 둥근 모서리와 테두리를 끈다.
#[cfg(windows)]
pub fn plain_frame(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DwmSetWindowAttribute,
    };
    let Ok(handle) = cc.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    let settings =
        [(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND as u32), (DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE)];
    for (name, value) in settings {
        // 안전성: hwnd는 방금 받은 유효한 창이고, 포인터와 크기는 같은 지역 변수를 가리킨다.
        unsafe { DwmSetWindowAttribute(h.hwnd.get() as _, name as _, (&raw const value).cast(), 4) };
    }
}

#[cfg(not(windows))]
pub fn plain_frame(_: &eframe::CreationContext<'_>) {}
