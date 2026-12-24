//! 창을 놓는 자리와 앞뒤 순서. (Windows 전용)
//!
//! - 작업 표시줄과 겹치면 바로 위로 올린다. 표시줄도 '항상 위' 창이라, 겹쳐 두면 누르는 순간 위젯을 덮는다.
//! - 고정하지 않으면 다른 프로그램을 쓸 때 그 창 뒤로 물러나고, 브라우저·AI 앱·바탕 화면에서는 위에 보인다.

#![cfg_attr(not(windows), allow(dead_code))]

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// 앞에 온 창에 따라 위젯을 둘 자리
#[derive(Debug, PartialEq)]
enum Order {
    Above,
    Behind,
    /// 작업 표시줄이나 시작 메뉴처럼 잠깐 거쳐 가는 창
    Keep,
}

#[rustfmt::skip]
const STAY_ABOVE: &[&str] = &[
    // 브라우저
    "chrome", "msedge", "whale", "firefox", "brave", "opera", "vivaldi", "arc", "chromium", "zen", "comet",
    "dia", "librewolf", "waterfox", "iexplore",
    // AI 앱
    "claude", "chatgpt", "chatgpt atlas", "codex", "cursor", "gemini", "antigravity", "copilot",
    "m365copilot", "opencode", "grok", "perplexity", "kimi", "qwen",
];

/// `exe`는 실행 파일 이름, `class`는 창 종류 이름
fn order(exe: &str, class: &str) -> Order {
    let exe = exe.to_lowercase();
    let exe = exe.strip_suffix(".exe").unwrap_or(&exe);
    match (exe, class) {
        ("explorer", "Progman" | "WorkerW") => Order::Above,
        ("explorer", "CabinetWClass" | "ExploreWClass") => Order::Behind,
        ("explorer" | "searchhost" | "searchapp" | "startmenuexperiencehost" | "shellexperiencehost", _) => {
            Order::Keep
        }
        ("" | "lockapp" | "ai-usage-widget", _) => Order::Keep,
        _ if STAY_ABOVE.contains(&exe) => Order::Above,
        _ => Order::Behind,
    }
}

/// 작업 표시줄이 있는 쪽으로만 넘치지 않게 옮긴 왼쪽 위 좌표. 다른 쪽은 화면 밖으로 걸쳐 두어도 된다.
fn off_taskbar(w: Area, monitor: Area, work: Area) -> (i32, i32) {
    let axis = |start: i32, end: i32, screen: (i32, i32), free: (i32, i32)| {
        let mut at = start;
        if free.1 < screen.1 {
            at = at.min(free.1 - (end - start));
        }
        if free.0 > screen.0 {
            at = at.max(free.0);
        }
        at
    };
    (
        axis(w.left, w.right, (monitor.left, monitor.right), (work.left, work.right)),
        axis(w.top, w.bottom, (monitor.top, monitor.bottom), (work.top, work.bottom)),
    )
}

#[cfg(windows)]
pub use windows::*;

#[cfg(windows)]
mod windows {
    use super::{Area, Order, off_taskbar, order};
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering::Relaxed};
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EVENT_SYSTEM_FOREGROUND, GA_ROOTOWNER, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetWindowLongW,
        GetWindowRect, GetWindowThreadProcessId, HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, IsWindowVisible,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WINDOWPOS, WINEVENT_OUTOFCONTEXT,
        WM_DISPLAYCHANGE, WM_SETTINGCHANGE, WM_WINDOWPOSCHANGING, WS_EX_TOPMOST,
    };

    static WIDGET: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
    static PINNED: AtomicBool = AtomicBool::new(true);

    pub fn set_pinned(on: bool) {
        PINNED.store(on, Relaxed);
    }

    /// 창을 만든 스레드에서 한 번만 부른다.
    pub fn watch(cc: &eframe::CreationContext<'_>, pinned: bool) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = cc.window_handle() else { return };
        let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
        let hwnd = h.hwnd.get() as HWND;
        WIDGET.store(hwnd, Relaxed);
        set_pinned(pinned);
        // 안전성: hwnd는 이 스레드가 만든 유효한 창이고, 두 함수는 프로그램이 끝날 때까지 살아 있다.
        unsafe {
            SetWindowSubclass(hwnd, Some(on_message), 1, 0);
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                std::ptr::null_mut(),
                Some(on_foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            settle(hwnd);
        }
    }

    /// 제자리에 다시 놓는다. 표시줄과 겹치면 `on_message`가 자리를 고친다.
    unsafe fn settle(hwnd: HWND) {
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            if IsIconic(hwnd) == 0 && GetWindowRect(hwnd, &mut r) != 0 {
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                SetWindowPos(hwnd, std::ptr::null_mut(), r.left, r.top, 0, 0, flags);
            }
        }
    }

    unsafe extern "system" fn on_message(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        unsafe {
            match msg {
                WM_WINDOWPOSCHANGING => keep_off_taskbar(hwnd, &mut *(lparam as *mut WINDOWPOS)),
                // 표시줄의 크기나 위치, 해상도가 바뀐 경우
                WM_SETTINGCHANGE | WM_DISPLAYCHANGE => settle(hwnd),
                _ => {}
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
    }

    unsafe fn keep_off_taskbar(hwnd: HWND, pos: &mut WINDOWPOS) {
        const NOTHING: u32 = SWP_NOMOVE | SWP_NOSIZE;
        unsafe {
            let mut now: RECT = std::mem::zeroed();
            // 최소화한 창은 화면 밖 먼 곳에 있다.
            if pos.flags & NOTHING == NOTHING || IsIconic(hwnd) != 0 || GetWindowRect(hwnd, &mut now) == 0 {
                return;
            }
            let (x, y) = if pos.flags & SWP_NOMOVE != 0 { (now.left, now.top) } else { (pos.x, pos.y) };
            let (w, h) = match pos.flags & SWP_NOSIZE != 0 {
                true => (now.right - now.left, now.bottom - now.top),
                false => (pos.cx, pos.cy),
            };
            let to = RECT { left: x, top: y, right: x + w, bottom: y + h };
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            if y <= -32000 || GetMonitorInfoW(MonitorFromRect(&to, MONITOR_DEFAULTTONEAREST), &mut info) == 0
            {
                return;
            }
            let area = |r: RECT| Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
            let fixed = off_taskbar(area(to), area(info.rcMonitor), area(info.rcWork));
            if fixed != (x, y) {
                (pos.x, pos.y) = fixed;
                pos.flags &= !SWP_NOMOVE;
            }
        }
    }

    unsafe extern "system" fn on_foreground(
        _: HWINEVENTHOOK,
        _: u32,
        front: HWND,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        let widget = WIDGET.load(Relaxed);
        // 안전성: 창 핸들이 이미 사라졌더라도 이 함수들은 실패만 돌려준다.
        unsafe {
            // 대화 상자가 앞에 왔으면 그 주인 창 뒤로 가야 둘 다 가리지 않는다.
            let front = GetAncestor(front, GA_ROOTOWNER);
            if front.is_null() || front == widget || IsWindowVisible(widget) == 0 || IsIconic(widget) != 0 {
                return;
            }
            let topmost = |h| GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            let after = if PINNED.load(Relaxed) {
                HWND_TOPMOST // 다른 '항상 위' 창에 덮였을 수 있으므로 다시 맨 위로
            } else {
                match order(&exe_name(front), &class_name(front)) {
                    Order::Above => HWND_TOPMOST,
                    Order::Keep => return,
                    Order::Behind if topmost(front) => HWND_NOTOPMOST,
                    Order::Behind => front,
                }
            };
            SetWindowPos(widget, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    unsafe fn class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 128];
        let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    /// 창을 띄운 프로그램의 실행 파일 이름. 알 수 없으면 빈 글자
    unsafe fn exe_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return String::new();
            }
            let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(process);
            ok
        };
        let path = String::from_utf16_lossy(&buf[..if ok != 0 { len as usize } else { 0 }]);
        path.rsplit('\\').next().unwrap_or_default().to_owned()
    }
}

#[cfg(not(windows))]
pub fn set_pinned(_: bool) {}

#[cfg(not(windows))]
pub fn watch(_: &eframe::CreationContext<'_>, _: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    const fn area(left: i32, top: i32, right: i32, bottom: i32) -> Area {
        Area { left, top, right, bottom }
    }

    #[test]
    fn stays_just_off_the_taskbar() {
        let screen = area(0, 0, 1920, 1080);
        let work = area(0, 0, 1920, 1032);
        // 표시줄에 걸치면 바로 위로, 겹치지 않으면 그대로
        assert_eq!(off_taskbar(area(100, 1040, 300, 1076), screen, work), (100, 996));
        assert_eq!(off_taskbar(area(100, 500, 300, 536), screen, work), (100, 500));
        // 표시줄이 없는 쪽으로는 걸쳐 둘 수 있다.
        assert_eq!(off_taskbar(area(1800, -10, 2000, 26), screen, work), (1800, -10));
        // 왼쪽 표시줄, 숨긴 표시줄
        assert_eq!(off_taskbar(area(5, 50, 205, 86), screen, area(60, 0, 1920, 1080)), (60, 50));
        assert_eq!(off_taskbar(area(5, 1060, 205, 1096), screen, screen), (5, 1060));
    }

    #[test]
    fn steps_back_for_other_programs() {
        assert_eq!(order("EXCEL.EXE", "XLMAIN"), Order::Behind);
        assert_eq!(order("explorer.exe", "CabinetWClass"), Order::Behind);
        assert_eq!(order("msedge.exe", "Chrome_WidgetWin_1"), Order::Above);
        assert_eq!(order("Claude.exe", "Chrome_WidgetWin_1"), Order::Above);
        assert_eq!(order("explorer.exe", "Progman"), Order::Above);
        assert_eq!(order("explorer.exe", "Shell_TrayWnd"), Order::Keep);
        assert_eq!(order("", ""), Order::Keep);
    }
}
