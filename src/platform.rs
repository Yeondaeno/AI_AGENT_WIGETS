//! 운영체제별 처리: 한글 글꼴, 아이콘, 자동 실행, 투명한 창.

use eframe::egui;
use std::sync::Arc;

/// 굵은 글꼴의 이름
pub const BOLD: &str = "bold";

/// 프로그램에 넣어 둔 한글 글꼴을 쓴다. 어느 PC에서나 같은 모양으로 보이고 숫자 폭이 일정하다.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |family: egui::FontFamily, name: &str, data: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(data)));
        let mut list = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
        list.insert(0, name.into());
        fonts.families.insert(family, list);
    };
    add(egui::FontFamily::Name(BOLD.into()), BOLD, include_bytes!("../assets/WidgetSans-SemiBold.otf"));
    add(egui::FontFamily::Proportional, "regular", include_bytes!("../assets/WidgetSans-Regular.otf"));
    ctx.set_fonts(fonts);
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

pub fn png(bytes: &[u8]) -> egui::IconData {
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

/// 유리 모양을 직접 그리므로 Windows가 덧씌우는 그림자, 둥근 모서리, 테두리를 끈다.
#[cfg(windows)]
pub fn plain_frame(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DwmSetWindowAttribute,
    };
    // 테두리 없는 창의 그림자는 네모난 창 모양이라 둥근 모서리 틈이 채워진 것처럼 보이고,
    // 창 맨 위에 제목 표시줄 색의 선도 남긴다. egui가 항상 켜므로 창을 만든 뒤에 끈다.
    if let Some(window) = cc.winit_window() {
        winit::platform::windows::WindowExtWindows::set_undecorated_shadow(&**window, false);
    }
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

/// 창이 있는 모니터에서 작업 표시줄을 뺀 영역(실제 픽셀)
#[cfg(windows)]
pub fn work_area(window: &winit::window::Window) -> Option<egui::Rect> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    let RawWindowHandle::Win32(h) = window.window_handle().ok()?.as_raw() else { return None };
    // 안전성: hwnd는 이 프로그램의 유효한 창이고, info는 크기를 채운 지역 변수다.
    let r = unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let monitor = MonitorFromWindow(h.hwnd.get() as _, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        info.rcWork
    };
    let at = |x: i32, y: i32| egui::pos2(x as f32, y as f32);
    Some(egui::Rect::from_min_max(at(r.left, r.top), at(r.right, r.bottom)))
}

#[cfg(not(windows))]
pub fn work_area(window: &winit::window::Window) -> Option<egui::Rect> {
    let m = window.current_monitor()?;
    let (pos, size) = (m.position(), m.size());
    let size = egui::vec2(size.width as f32, size.height as f32);
    Some(egui::Rect::from_min_size(egui::pos2(pos.x as f32, pos.y as f32), size))
}

/// 창 뒤에 Windows가 깔아 두는 화면을 투명하게 지운다. 숨겼다 다시 열거나 크기를 바꾸면
/// 이 화면이 흰색으로 남아 유리 너머로 비친다.
#[cfg(windows)]
pub fn clear_behind(frame: &eframe::Frame) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, FillRect, GetDC, GetStockObject, ReleaseDC};
    let Ok(handle) = frame.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    let (hwnd, all) = (h.hwnd.get() as _, RECT { left: 0, top: 0, right: 8192, bottom: 8192 });
    // 안전성: hwnd는 이 프로그램의 유효한 창이고, 받은 DC는 바로 돌려준다.
    // 검은 붓은 투명도까지 0으로 채우므로 투명한 창에서는 완전히 비어 보인다.
    unsafe {
        let dc = GetDC(hwnd);
        if !dc.is_null() {
            FillRect(dc, &all, GetStockObject(BLACK_BRUSH));
            ReleaseDC(hwnd, dc);
        }
    }
}

#[cfg(not(windows))]
pub fn clear_behind(_: &eframe::Frame) {}
