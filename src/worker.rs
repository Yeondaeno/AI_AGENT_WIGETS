//! 화면이 멈추지 않도록 로그 스캔과 Claude 조회를 별도 스레드에서 처리한다.

use ai_usage::claude_limits::{self, Problem};
use ai_usage::config::Config;
use ai_usage::model::Source;
use ai_usage::sources::{self, AgentReport};
use ai_usage::{paths, store::Store};
use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Default)]
pub struct Snapshot {
    /// 첫 스캔이 끝나기 전에는 None
    pub agents: Option<Vec<AgentReport>>,
    pub scanning: bool,
    pub errors: Vec<String>,
    /// Claude 남은 사용량을 가져오지 못한 이유
    pub claude_problem: Option<Problem>,
    /// 로그인 창이 열려 있는 동안 true
    pub logging_in: bool,
}

pub struct Worker {
    shared: Arc<Mutex<Snapshot>>,
    scan: Sender<()>,
    claude: Sender<()>,
    claude_paused: Arc<AtomicBool>,
}

impl Worker {
    pub fn start(cfg: &Config, ctx: egui::Context) -> Worker {
        let shared = Arc::new(Mutex::new(Snapshot { scanning: true, ..Default::default() }));
        let (scan, scan_rx) = mpsc::channel();
        let (claude, claude_rx) = mpsc::channel();
        let claude_paused = Arc::new(AtomicBool::new(cfg.is_hidden(Source::ClaudeCode)));
        {
            let (cfg, ctx, shared) = (cfg.clone(), ctx.clone(), shared.clone());
            std::thread::spawn(move || scan_loop(cfg, ctx, shared, scan_rx));
        }
        {
            let (cfg, scan, shared, paused) =
                (cfg.clone(), scan.clone(), shared.clone(), claude_paused.clone());
            std::thread::spawn(move || claude_loop(cfg, shared, claude_rx, scan, paused));
        }
        Worker { shared, scan, claude, claude_paused }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared.lock().unwrap().clone()
    }

    pub fn refresh(&self) {
        let _ = self.scan.send(());
        let _ = self.claude.send(());
    }

    /// Claude를 화면에서 숨긴 동안에는 남은 사용량을 묻지 않는다.
    pub fn pause_claude(&self, pause: bool) {
        self.claude_paused.store(pause, Ordering::Relaxed);
        if !pause {
            let _ = self.claude.send(());
        }
    }
}

impl Worker {
    /// 로그인 절차를 별도 스레드에서 진행하고, 끝나면 남은 사용량을 다시 확인한다.
    pub fn login(&self, ctx: egui::Context) {
        if std::mem::replace(&mut self.shared.lock().unwrap().logging_in, true) {
            return;
        }
        let (shared, claude) = (self.shared.clone(), self.claude.clone());
        std::thread::spawn(move || {
            let result = claude_limits::login();
            {
                let mut s = shared.lock().unwrap();
                s.logging_in = false;
                s.claude_problem = result.err().or(s.claude_problem.take());
            }
            let _ = claude.send(());
            ctx.request_repaint();
        });
    }
}

fn open_store() -> anyhow::Result<Store> {
    Store::open(&paths::data_dir().join("usage.db"))
}

/// 다음 신호나 제한 시간까지 기다린다. 위젯이 종료되면 false.
fn wait(rx: &Receiver<()>, time: Duration) -> bool {
    match rx.recv_timeout(time) {
        Ok(()) => {
            while rx.try_recv().is_ok() {} // 연속 클릭은 한 번으로 합친다
            true
        }
        Err(RecvTimeoutError::Timeout) => true,
        Err(RecvTimeoutError::Disconnected) => false,
    }
}

fn scan_loop(cfg: Config, ctx: egui::Context, shared: Arc<Mutex<Snapshot>>, rx: Receiver<()>) {
    let mut store = None;
    loop {
        shared.lock().unwrap().scanning = true;
        ctx.request_repaint();
        let result = (|| {
            if store.is_none() {
                store = Some(open_store()?);
            }
            let store = store.as_ref().expect("바로 위에서 열었음");
            let errors = sources::scan(store, &cfg);
            let agents = sources::report(store, &cfg, chrono::Local::now().timestamp())?;
            anyhow::Ok((agents, errors))
        })();
        {
            let mut s = shared.lock().unwrap();
            s.scanning = false;
            match result {
                Ok((agents, errors)) => {
                    s.agents = Some(agents);
                    s.errors = errors;
                }
                Err(e) => s.errors = vec![format!("{e:#}")],
            }
        }
        ctx.request_repaint();
        if !wait(&rx, Duration::from_secs(cfg.scan_seconds.max(5))) {
            return;
        }
    }
}

fn claude_loop(
    cfg: Config,
    shared: Arc<Mutex<Snapshot>>,
    rx: Receiver<()>,
    scan: Sender<()>,
    paused: Arc<AtomicBool>,
) {
    if !cfg.query_claude_usage || paths::claude_dirs(&cfg).is_empty() {
        return;
    }
    let base = Duration::from_secs(cfg.claude_query_minutes.max(1) * 60);
    let mut delay = base;
    loop {
        if paused.load(Ordering::Relaxed) {
            if !wait(&rx, base) {
                return;
            }
            continue;
        }
        let result =
            open_store().map_err(|e| Problem::Failed(e.to_string())).and_then(|s| claude_limits::refresh(&s));
        let stop = result == Err(Problem::TooOld);
        // 계속 실패하면 간격을 두 배씩, 최대 1시간까지 늘린다.
        delay = match result {
            Ok(()) => base,
            Err(_) => (delay * 2).min(Duration::from_secs(3600)).max(base),
        };
        shared.lock().unwrap().claude_problem = result.err();
        let _ = scan.send(());
        if stop || !wait(&rx, delay) {
            return;
        }
    }
}
