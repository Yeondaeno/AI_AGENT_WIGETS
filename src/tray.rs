//! 작업 표시줄 트레이 아이콘. 창을 닫아도 여기서 다시 열 수 있다. (Windows 전용)

#[cfg_attr(not(windows), allow(dead_code))]
pub enum Action {
    Show,
    /// 가장 큰 보기로 연다
    Expand,
    Quit,
}

#[cfg(windows)]
pub use windows::*;

#[cfg(windows)]
mod windows {
    use super::Action;
    use crate::platform;
    use eframe::egui;
    use std::sync::Arc;
    use std::sync::mpsc::{self, Receiver, Sender};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    pub struct Tray {
        _icon: TrayIcon, // 버리면 아이콘이 사라진다
        actions: Receiver<Action>,
    }

    impl Tray {
        pub fn new(ctx: &egui::Context) -> anyhow::Result<Tray> {
            let (tx, actions) = mpsc::channel();
            let sender = |ctx: &egui::Context, tx: &Sender<Action>| {
                let (ctx, tx) = (ctx.clone(), tx.clone());
                move |a: Action| {
                    let _ = tx.send(a);
                    ctx.request_repaint(); // 숨은 창도 깨워서 처리하게 한다
                }
            };

            let open = MenuItem::new("위젯 열기", true, None);
            let expand = MenuItem::new("크게 보기", true, None);
            let quit = MenuItem::new("종료", true, None);
            let menu = Menu::with_items(&[&open, &expand, &PredefinedMenuItem::separator(), &quit])?;
            let send = sender(ctx, &tx);
            let (expand_id, quit_id) = (expand.id().clone(), quit.id().clone());
            MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
                send(match e.id {
                    id if id == quit_id => Action::Quit,
                    id if id == expand_id => Action::Expand,
                    _ => Action::Show,
                });
            })));
            let send = sender(ctx, &tx);
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = e
                {
                    send(Action::Show);
                }
            }));

            let img = platform::tray_icon();
            let icon = TrayIconBuilder::new()
                .with_tooltip("AI 사용량")
                .with_icon(Icon::from_rgba(img.rgba, img.width, img.height)?)
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build()?;

            let send = sender(ctx, &tx);
            std::thread::spawn(move || {
                let event = show_event();
                // 안전성: 이 스레드가 직접 만든 핸들이고 프로그램이 끝날 때까지 닫지 않는다.
                while !event.is_null() && unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0 {
                    send(Action::Show);
                }
            });
            Ok(Tray { _icon: icon, actions })
        }

        pub fn next_action(&self) -> Option<Action> {
            self.actions.try_recv().ok()
        }
    }

    /// 두 번째로 실행된 프로그램이 이미 떠 있는 위젯에 "창을 보여줘"라고 알리는 신호
    fn show_event() -> HANDLE {
        let name: Vec<u16> = "Local\\ai-usage-widget-show\0".encode_utf16().collect();
        // 안전성: 이름은 0으로 끝나는 UTF-16 문자열이고, 호출하는 동안 살아 있다.
        unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) }
    }

    pub fn show_running_widget() {
        let event = show_event();
        if !event.is_null() {
            // 안전성: 방금 만든 유효한 핸들이다. 첫 호출은 떠 있는 위젯이 창을 앞으로 가져오게 허락한다.
            unsafe {
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(event);
            }
        }
    }
}

#[cfg(not(windows))]
pub struct Tray;

#[cfg(not(windows))]
impl Tray {
    pub fn new(_: &eframe::egui::Context) -> anyhow::Result<Tray> {
        anyhow::bail!("Windows에서만 지원합니다")
    }

    pub fn next_action(&self) -> Option<Action> {
        None
    }
}

#[cfg(not(windows))]
pub fn show_running_widget() {}
