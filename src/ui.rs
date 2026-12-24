//! 위젯 화면.

use crate::glass::{self, Look, Scene};
use crate::icons::{self, Icon};
use crate::motion::{self, GENTLE, QUICK, SMOOTH, spring};
use crate::theme::{self, Palette};
use crate::tray::{Action, Tray};
use crate::{place, platform, worker::Snapshot, worker::Worker};
use ai_usage::account::AccountUsage;
use ai_usage::claude_limits::Problem;
use ai_usage::config::{Config, Theme};
use ai_usage::model::{Limit, Source, Tokens};
use ai_usage::sources::{self, AgentReport};
use ai_usage::{format, paths, statusline};
use eframe::egui::{
    self, Align, Color32, Frame, Id, Layout, Margin, Rect, Response, RichText, Sense, Shape, Stroke, Ui,
    UiBuilder, Vec2, ViewportCommand, emath::TSTransform, pos2, vec2,
};
use std::collections::HashSet;
use std::time::Duration;

const WIDTH: f32 = 328.0;
const COMPACT_WIDTH: f32 = 224.0;
const MAX_HEIGHT: f32 = 760.0;
const MARGIN: f32 = 12.0;
const WINDOW_RADIUS: f32 = 24.0;
/// 위쪽 버튼 하나의 크기
const BUTTON: Vec2 = Vec2::new(26.0, 24.0);

/// 글자 크기는 세 가지만 쓴다.
const SMALL: f32 = 12.0;
const BODY: f32 = 13.0;
const TITLE: f32 = 15.0;

/// 보기의 종류
#[derive(Clone, Copy, PartialEq)]
enum View {
    Full,
    Compact,
    Mini,
}

/// 처음 창을 띄울 때의 너비
pub fn width(cfg: &Config) -> f32 {
    if cfg.compact { COMPACT_WIDTH } else { WIDTH }
}

pub struct App {
    cfg: Config,
    worker: Worker,
    expanded: HashSet<Source>,
    show_settings: bool,
    /// 연결할 AI를 고르는 화면이 열려 있는지
    show_connections: bool,
    autostart: bool,
    claude_connected: bool,
    /// 설정 변경 결과나 오류 안내
    notice: Option<String>,
    last_notice: String,
    /// 마지막으로 요청한 창 크기
    size: Vec2,
    /// 화면 아래로 넘치지 않게 위로 올렸다면 (지금 높이, 원래 높이)
    lifted: Option<(f32, f32)>,
    /// 내용이 이보다 길면 스크롤한다.
    max_height: f32,
    /// 트레이 아이콘을 만들지 못하면 None. 이때는 닫기 버튼이 프로그램을 끝낸다.
    tray: Option<Tray>,
    quitting: bool,
    logo: egui::TextureHandle,
    /// 화면을 새로 펼칠 때마다 늘어난다. 등장 애니메이션이 다시 시작된다.
    scene_no: u32,
    /// 보기를 바꾸는 중이면 사라진 정도(0~1)
    leaving: Option<(f32, View)>,
    /// 아주 작은 보기를 누르고 있는 정도
    pressed: f32,
    refreshes: u32,
    /// 새로고침을 누른 시각. 끝나면 None
    refreshing: Option<f64>,
    /// 새로고침이 끝난 시각
    refreshed_at: f64,
    /// 0이면 다크, 1이면 라이트
    light: f32,
    scrolled: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, cfg: Config, warning: Option<String>) -> App {
        let ctx = &cc.egui_ctx;
        platform::install_fonts(ctx);
        platform::plain_frame(cc);
        place::watch(cc, cfg.always_on_top);
        if let Some(state) = &cc.wgpu_render_state {
            glass::init(state);
        }
        theme::update(ctx, cfg.theme);
        icons::load_logos(ctx);
        App {
            worker: Worker::start(&cfg, ctx.clone()),
            tray: Tray::new(ctx).ok(),
            quitting: false,
            cfg,
            expanded: HashSet::new(),
            show_settings: false,
            show_connections: false,
            autostart: platform::autostart_enabled(),
            claude_connected: statusline::is_connected(),
            notice: warning,
            last_notice: String::new(),
            size: Vec2::ZERO,
            lifted: None,
            max_height: MAX_HEIGHT,
            logo: icons::texture(ctx, "app", &platform::icon()),
            scene_no: 0,
            leaving: None,
            pressed: 0.0,
            refreshes: 0,
            refreshing: None,
            refreshed_at: f64::NEG_INFINITY,
            light: 0.0,
            scrolled: false,
        }
    }

    fn save_config(&mut self) {
        if let Err(e) = self.cfg.save() {
            self.notice = Some(format!("설정을 저장하지 못했습니다: {e}"));
        }
    }

    fn header(&mut self, ui: &mut Ui, g: &mut Scene) {
        let pal = theme::colors(ui);
        let compact = self.cfg.compact;
        let close = if self.tray.is_some() { "닫기 (트레이에 남아 있음)" } else { "닫기" };
        // 오른쪽부터 차례로
        let mut buttons = vec![(Icon::Close, close, false), (Icon::Minimize, "최소화", false)];
        if !compact {
            buttons.push((Icon::Settings, "설정", self.show_settings));
        }
        buttons.push(match compact {
            true => (Icon::List, "자세히 보기", false),
            false => (Icon::Donut, "도넛으로 작게 보기", false),
        });
        buttons.push((Icon::Shrink, "아주 작게 보기 (누르면 돌아옴)", false));
        buttons.push((
            Icon::Pin,
            "항상 위에 표시\n끄면 브라우저와 AI 앱을 쓸 때만 위에 보입니다",
            self.cfg.always_on_top,
        ));
        buttons.push((Icon::Refresh, "지금 새로고침", false));

        let size = vec2(ui.available_width(), BUTTON.y + 4.0);
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        let capsule_size = vec2(BUTTON.x * buttons.len() as f32 + 6.0, row.height());
        let capsule = Rect::from_min_size(pos2(row.right() - capsule_size.x, row.top()), capsule_size);
        g.pill(capsule, pal.text, 0.05, 1.0);

        let logo = Rect::from_min_size(pos2(row.left() + 4.0, row.center().y - 10.0), Vec2::splat(20.0));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(self.logo.id(), logo, uv, Color32::WHITE);
        if !compact {
            let font = egui::FontId::new(TITLE, bold());
            let at = pos2(logo.right() + 8.0, row.center().y);
            ui.painter().text(at, egui::Align2::LEFT_CENTER, "AI 사용량", font, pal.text);
        }

        let rects: Vec<Rect> = (0..buttons.len())
            .map(|i| {
                let right = capsule.right() - 3.0 - BUTTON.x * i as f32;
                Rect::from_min_size(pos2(right - BUTTON.x, capsule.top() + 2.0), BUTTON)
            })
            .collect();
        let responses: Vec<Response> = buttons
            .iter()
            .zip(&rects)
            .map(|(b, r)| ui.interact(*r, ui.scope_id().with(b.1), Sense::click()).on_hover_text(b.1))
            .collect();
        self.highlight(ui, g, &rects, &responses);

        let mut clicked = None;
        for (i, r) in responses.iter().enumerate() {
            let (icon, _, active) = buttons[i];
            focus_ring(ui, r, rects[i], 8.0);
            let press = if r.is_pointer_button_down_on() { 1.0 } else { 0.0 };
            let press = spring(ui.ctx(), r.id.with("press"), 0.0, press, QUICK);
            let size = 13.0 * (1.0 - 0.08 * press);
            let color = match active {
                true => pal.accent,
                false if r.hovered() => pal.text,
                false => pal.muted,
            };
            let (p, center) = (ui.painter(), rects[i].center());
            match icon {
                Icon::Refresh => {
                    let (turn, done) = self.refresh_state(ui.ctx(), r.id);
                    icons::refresh(p, center, size, turn, color.gamma_multiply(1.0 - done));
                    icons::paint(p, center, size, Icon::Check, pal.accent.gamma_multiply(done));
                }
                Icon::Pin => {
                    let on = if active { 1.0 } else { 0.0 };
                    icons::pin(p, center, size, spring(ui.ctx(), r.id.with("lean"), on, on, QUICK), color);
                }
                _ => icons::paint(p, center, size, icon, color),
            }
            if r.clicked() {
                clicked = Some(icon);
            }
        }
        if let Some(icon) = clicked {
            self.press(ui.ctx(), icon);
        }
    }

    /// 새로고침 아이콘의 각도(바퀴)와 완료 표시의 진하기. 읽는 동안 돌고, 끝나면 잠깐 체크로 바뀐다.
    fn refresh_state(&mut self, ctx: &egui::Context, id: Id) -> (f32, f32) {
        let snap = self.worker.snapshot();
        let now = ctx.input(|i| i.time);
        // 누른 직후에는 아직 읽기가 시작되지 않았을 수 있다.
        if self.refreshing.is_some_and(|at| now - at > 0.6 && !snap.scanning) {
            self.refreshing = None;
            self.refreshed_at = now;
        }
        let busy = self.refreshing.is_some() || (snap.scanning && snap.agents.is_none());
        let turn = spring(ctx, id.with("turn"), 0.0, self.refreshes as f32, GENTLE);
        if busy {
            if self.refreshes as f32 - turn < 0.4 {
                self.refreshes += 1;
            }
            ctx.request_repaint();
        }
        let show = now - self.refreshed_at < 1.2;
        if show {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        (turn.fract(), spring(ctx, id.with("done"), 0.0, if show { 1.0 } else { 0.0 }, QUICK).clamp(0.0, 1.0))
    }

    /// 마우스를 따라 버튼 사이를 물방울처럼 옮겨 다니는 하이라이트
    fn highlight(&self, ui: &Ui, g: &mut Scene, rects: &[Rect], responses: &[Response]) {
        let pal = theme::colors(ui);
        let ctx = ui.ctx();
        let id = ui.scope_id().with("highlight");
        let hovered = responses.iter().position(|r| r.hovered());
        let show = spring(ctx, id.with("show"), 0.0, if hovered.is_some() { 1.0 } else { 0.0 }, SMOOTH);
        // 사라지는 동안에는 마지막 자리에 머문다.
        let last: f32 = ctx.data(|d| d.get_temp(id)).unwrap_or(rects[0].center().x);
        let target = hovered.map_or(last, |i| rects[i].center().x);
        ctx.data_mut(|d| d.insert_temp(id, target));
        if show <= 0.01 {
            // 다음에 나타날 때 먼 곳에서 날아오지 않게 한다.
            ctx.data_mut(|d| d.remove_temp::<f32>(id));
            motion::reset(ctx, id.with("x"));
            return;
        }
        let x = spring(ctx, id.with("x"), target, target, QUICK);
        let stretch = ((target - x).abs() * 0.45).min(16.0);
        let size = vec2(BUTTON.x + stretch, BUTTON.y - stretch * 0.25);
        g.pill(Rect::from_center_size(pos2(x, rects[0].center().y), size), pal.text, 0.13, show);
    }

    fn press(&mut self, ctx: &egui::Context, icon: Icon) {
        match icon {
            Icon::Close => ctx.send_viewport_cmd(ViewportCommand::Close),
            Icon::Minimize => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            Icon::Settings => {
                self.show_settings = !self.show_settings;
                self.show_connections = false;
            }
            Icon::Donut => self.switch_view(View::Compact),
            Icon::List => self.switch_view(View::Full),
            Icon::Shrink => self.switch_view(View::Mini),
            Icon::Pin => {
                self.cfg.always_on_top = !self.cfg.always_on_top;
                let level = match self.cfg.always_on_top {
                    true => egui::WindowLevel::AlwaysOnTop,
                    false => egui::WindowLevel::Normal,
                };
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
                place::set_pinned(self.cfg.always_on_top);
                self.save_config();
            }
            Icon::Refresh => {
                self.refreshes += 1;
                self.refreshing = Some(ctx.input(|i| i.time));
                self.worker.refresh();
            }
            _ => {}
        }
    }

    /// 지금 화면을 흐리게 지운 뒤 다른 보기로 바꾼다.
    fn switch_view(&mut self, to: View) {
        self.leaving.get_or_insert((0.0, to));
    }

    /// 화면이 사라지는 중이면 진행시키고, 내용의 불투명도를 돌려준다.
    fn fade(&mut self, ctx: &egui::Context) -> f32 {
        let Some((t, to)) = &mut self.leaving else { return 1.0 };
        *t += ctx.input(|i| i.stable_dt).min(1.0 / 30.0) / 0.13;
        ctx.request_repaint();
        if *t < 1.0 && motion::enabled(ctx) {
            return 1.0 - *t;
        }
        let to = *to;
        self.leaving = None;
        self.scene_no += 1;
        self.show(to);
        1.0
    }

    fn show(&mut self, view: View) {
        self.cfg.mini = view == View::Mini;
        self.refreshing = None;
        if !self.cfg.mini {
            self.cfg.compact = view == View::Compact;
        }
        self.save_config();
    }

    /// 처음 실행하면 이 PC에서 쓰고 있는 AI를 연결해 둔다.
    fn connect_first(&mut self, snap: &Snapshot) {
        let (None, Some(agents)) = (&self.cfg.connected, &snap.agents) else { return };
        let used = sources::in_use(&self.cfg, agents);
        if !used.is_empty() {
            self.cfg.connected = Some(used.iter().map(|s| s.id().into()).collect());
            self.connections_changed();
        }
    }

    fn connections_changed(&mut self) {
        self.save_config();
        self.worker.set_config(&self.cfg);
    }

    fn is_visible(&self, s: Source) -> bool {
        self.cfg.connected.is_some() && self.cfg.is_connected(s)
    }

    /// 연결할 AI를 고르는 화면
    fn connections(&mut self, ui: &mut Ui, g: &mut Scene, snap: &Snapshot) {
        let pal = theme::colors(ui);
        ui.horizontal(|ui| {
            ui.set_height(24.0);
            ui.label(RichText::new("AI 연결").size(BODY).family(bold()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("완료").clicked() {
                    self.show_connections = false;
                }
            });
        });
        let hint = "연결한 AI만 화면에 나옵니다. 끊어도 지금까지 쌓인 토큰 기록은 남습니다.";
        ui.label(RichText::new(hint).size(SMALL).color(pal.muted));
        let (here, absent): (Vec<_>, Vec<_>) = Source::ALL
            .into_iter()
            .filter(|s| s.card() == *s)
            .partition(|s| snap.found.contains(s) || has_history(snap, *s));
        for (title, list) in [("이 PC에서 찾음", here), ("이 PC에서 찾지 못함", absent)] {
            if list.is_empty() {
                continue;
            }
            line(ui);
            ui.label(RichText::new(title).size(SMALL).color(pal.muted));
            for s in list {
                let mut on = self.is_visible(s);
                let note = if s.has_limits() { "남은 사용량도 표시" } else { "" };
                if toggle(ui, g, &mut on, Some(s), s.name(), note).changed() {
                    self.cfg.set_connected(s, on);
                    self.connections_changed();
                }
            }
        }
        line(ui);
        ui.label(RichText::new("연결할 수 없음").size(SMALL).color(pal.muted));
        ui.horizontal(|ui| {
            ui.set_height(24.0);
            icons::agent(ui, icons::CURSOR);
            ui.label(RichText::new("Cursor").size(BODY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("웹에서 보기").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab("https://cursor.com/dashboard?tab=usage"));
                }
            });
        });
        let why = "사용량을 PC에 남기지 않아 웹에서만 볼 수 있습니다.";
        ui.label(RichText::new(why).size(SMALL).color(pal.muted));
    }

    fn open_connections(&mut self) {
        self.show_connections = true;
        self.show_settings = false;
        if self.cfg.compact {
            self.switch_view(View::Full);
        }
    }

    fn settings(&mut self, ui: &mut Ui, g: &mut Scene) {
        let pal = theme::colors(ui);
        ui.horizontal(|ui| {
            ui.set_height(24.0);
            ui.label(RichText::new("AI 연결").size(BODY));
            let count = Source::ALL.into_iter().filter(|s| s.card() == *s && self.is_visible(*s)).count();
            ui.label(RichText::new(format!("{count}개")).size(SMALL).color(pal.muted));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("고르기").clicked() {
                    self.open_connections();
                }
            });
        });
        line(ui);
        ui.horizontal(|ui| {
            ui.set_height(24.0);
            ui.label(RichText::new("화면 테마").size(BODY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let choices = [(Theme::System, "자동"), (Theme::Light, "라이트"), (Theme::Dark, "다크")];
                if segmented(ui, g, &mut self.cfg.theme, &choices) {
                    self.save_config();
                }
            });
        });
        ui.horizontal(|ui| {
            ui.set_height(24.0);
            ui.label(RichText::new("유리 투명도").size(BODY));
            let percent = format!("{:.0}%", self.cfg.transparency * 100.0);
            ui.label(RichText::new(percent).size(SMALL).color(pal.muted));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if slider(ui, g, &mut self.cfg.transparency, 0.45) {
                    self.save_config();
                }
            });
        });
        let mut on = self.autostart;
        if toggle(ui, g, &mut on, None, "컴퓨터를 켜면 자동 실행", "").changed() {
            match platform::set_autostart(on) {
                Ok(()) => self.autostart = on,
                Err(e) => self.notice = Some(format!("자동 실행 설정 실패: {e}")),
            }
        }
        let mut on = self.claude_connected;
        let hint = "Claude Code 설정 파일(~/.claude/settings.json)에 상태줄을 등록합니다.\n\
                    터미널에서 Claude Code를 쓰는 동안 남은 사용량이 바로 갱신됩니다.\n\
                    기존 설정은 settings.json.ai-usage-backup으로 백업합니다.";
        if toggle(ui, g, &mut on, None, "Claude Code 상태줄 연동", "").on_hover_text(hint).changed() {
            let r = if on { statusline::connect() } else { statusline::disconnect() };
            self.notice = Some(match r {
                Ok(()) => {
                    self.claude_connected = on;
                    "적용했습니다. Claude Code를 다시 시작하세요.".into()
                }
                Err(e) => format!("{e:#}"),
            });
        }
        let hint = format!("기록과 설정이 저장된 위치:\n{}", paths::data_dir().display());
        ui.label(RichText::new("데이터 폴더 위치").size(SMALL).color(pal.muted)).on_hover_text(hint);
    }

    fn agent(&mut self, ui: &mut Ui, g: &mut Scene, a: &AgentReport, snap: &Snapshot, now: i64) {
        let open = self.expanded.contains(&a.source);
        let r = card(ui, g, a.source.id(), true, |ui, g| self.agent_card(ui, g, a, snap, open, now));
        if r.clicked() && !self.expanded.remove(&a.source) {
            self.expanded.insert(a.source);
        }
    }

    fn agent_card(&self, ui: &mut Ui, g: &mut Scene, a: &AgentReport, snap: &Snapshot, open: bool, now: i64) {
        let pal = theme::colors(ui);
        ui.horizontal(|ui| {
            icons::agent(ui, a.source.id());
            let name = ui.label(RichText::new(a.source.name()).size(BODY).family(bold()));
            match a.source {
                Source::ClaudeCode => name.on_hover_text(
                    "채팅, 클라우드 세션, Claude Code, Cowork가 함께 쓰는 한도입니다.",
                ),
                Source::Codex => name.on_hover_text(
                    "이 PC의 Codex(CLI, 앱, IDE) 기록을 읽습니다.\nChatGPT 웹이나 앱에서 나눈 대화의 토큰은 PC에 기록이 없어 빠집니다.",
                ),
                _ => name,
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                chevron(ui, open);
                if let Some(l) = a.limits.iter().max_by_key(|l| l.observed_at) {
                    let age = format!("{} 기준", format::ago(now - l.observed_at));
                    ui.label(RichText::new(age).size(SMALL).color(pal.muted));
                }
            });
        });
        for l in &a.limits {
            ui.add_space(4.0);
            limit_row(ui, g, self.fill_id(a.source, l), l, now);
        }
        if a.source == Source::ClaudeCode {
            if !has_fresh_limits(a, now) {
                self.claude_status(ui, snap);
            }
        } else if a.limits.is_empty() {
            let (text, why) = no_limit_reason(a);
            ui.label(RichText::new(text).size(SMALL).color(pal.muted)).on_hover_text(why);
        }
        ui.add_space(8.0);
        if let Some(u) = &a.account {
            account_usage(ui, u);
            ui.add_space(6.0);
        }
        if a.source == Source::ClaudeCode {
            let why = "Claude Code와 Cowork가 이 PC에 남긴 기록입니다.\n채팅과 클라우드 세션은 토큰 수를 PC에 남기지 않아, 위의 전체 사용량(%)에만 들어갑니다.";
            ui.label(RichText::new("이 PC에 기록된 토큰").size(SMALL).color(pal.muted)).on_hover_text(why);
        }
        ui.columns(3, |c| {
            stat(&mut c[0], Icon::Sun, "오늘", a.usage.today);
            stat(&mut c[1], Icon::Calendar, "최근 7일", a.usage.week);
            stat(&mut c[2], Icon::Bars, "전체 누적", a.lifetime());
        });
        reveal(ui, g, "details", open, |ui, _| details(ui, a));
    }

    /// 그래프가 차오르는 애니메이션의 이름. 보기를 바꾸면 처음부터 다시 차오른다.
    fn fill_id(&self, s: Source, l: &Limit) -> Id {
        Id::unique(("fill", self.scene_no, s.id(), &l.id))
    }

    /// 작게 보기의 카드. 누르면 자세히 보기로 바뀐다.
    fn agent_compact(&mut self, ui: &mut Ui, g: &mut Scene, a: &AgentReport, snap: &Snapshot, now: i64) {
        let pal = theme::colors(ui);
        let r = card(ui, g, a.source.id(), true, |ui, g| {
            ui.horizontal(|ui| {
                icons::agent(ui, a.source.id());
                ui.label(RichText::new(a.source.name()).size(BODY).family(bold()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (today, what) = match &a.account {
                        Some(u) => {
                            (format::percent_used(u.today), "오늘 Claude 전체에서 쓴 양 (주간 한도 기준)")
                        }
                        None => (format::tokens(a.usage.today.total()), "오늘 쓴 토큰"),
                    };
                    ui.label(RichText::new(today).size(SMALL).color(pal.muted)).on_hover_text(what);
                    icons::small(ui, Icon::Sun, pal.muted);
                });
            });
            for row in a.limits.chunks(3) {
                ui.add_space(4.0);
                ui.columns(row.len().max(2), |c| {
                    for (ui, l) in c.iter_mut().zip(row) {
                        limit_donut(ui, g, self.fill_id(a.source, l), l, now);
                    }
                });
            }
            if a.source == Source::ClaudeCode && !has_fresh_limits(a, now) {
                let text = match &snap.claude_problem {
                    _ if snap.logging_in => "로그인 중",
                    Some(Problem::NotLoggedIn) => "로그인 필요",
                    Some(_) => "확인 필요",
                    None => "확인하는 중",
                };
                ui.label(RichText::new(text).size(SMALL).color(pal.warning));
            }
        });
        if r.clicked() {
            self.switch_view(View::Full);
        }
    }

    /// Claude의 남은 사용량이 없는 이유와 해결 버튼
    fn claude_status(&self, ui: &mut Ui, snap: &Snapshot) {
        let pal = theme::colors(ui);
        let small = |t: String, c: Color32| RichText::new(t).size(SMALL).color(c);
        if snap.logging_in {
            ui.label(small("열린 창과 브라우저에서 로그인을 마쳐 주세요.".into(), pal.warning));
            return;
        }
        let Some(p) = &snap.claude_problem else {
            ui.label(small("남은 사용량을 확인하는 중입니다.".into(), pal.muted));
            return;
        };
        ui.label(small(p.to_string(), pal.warning));
        match p {
            Problem::NotLoggedIn if ui.button("Claude Code 로그인").clicked() => {
                self.worker.login(ui.ctx().clone());
            }
            Problem::NotInstalled | Problem::TooOld if ui.button("설치 안내 열기").clicked() => {
                ui.ctx().open_url(egui::OpenUrl::new_tab("https://code.claude.com/docs/ko/setup"));
            }
            _ => {}
        }
    }
}

impl App {
    /// 창 크기를 바꾼다. 화면 오른쪽이나 아래쪽에 둔 창은 그쪽 가장자리를 고정해 화면 밖으로 나가지 않게 한다.
    /// 높이만 늘어 화면 아래로 넘칠 때는 잠시 위로 올렸다가, 줄어들면 원래 자리로 되돌린다.
    fn resize(&mut self, ctx: &egui::Context, frame: &eframe::Frame, want: Vec2) {
        let old = std::mem::replace(&mut self.size, want);
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(want));
        if old == Vec2::ZERO {
            return;
        }
        let Some(w) = frame.winit_window() else { return };
        let (Some(area), Ok(pos)) = (platform::work_area(w), w.outer_position()) else { return };
        let scale = ctx.pixels_per_point();
        let (area, pos) = (area / scale, pos2(pos.x as f32, pos.y as f32) / scale);
        let fit = |pos: f32, new: f32, start: f32, end: f32| pos.min(end - new).max(start);
        let to = if old.x == want.x {
            let home = self.lifted.filter(|(now, _)| (now - pos.y).abs() < 2.0).map_or(pos.y, |l| l.1);
            let y = fit(home, want.y, area.top(), area.bottom());
            self.lifted = (y != home).then_some((y, home));
            pos2(pos.x, y)
        } else {
            self.lifted = None;
            let axis = |pos: f32, old: f32, new: f32, start: f32, end: f32| {
                let far_side = pos + old / 2.0 > (start + end) / 2.0;
                fit(if far_side { pos + old - new } else { pos }, new, start, end)
            };
            pos2(
                axis(pos.x, old.x, want.x, area.left(), area.right()),
                axis(pos.y, old.y, want.y, area.top(), area.bottom()),
            )
        };
        if to != pos {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(to));
        }
    }
}

impl eframe::App for App {
    /// 창이 숨어 있을 때도 불린다.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Some(action) = self.tray.as_ref().and_then(Tray::next_action) {
            match action {
                Action::Show | Action::Expand => {
                    if matches!(action, Action::Expand) {
                        self.show(View::Full);
                    }
                    self.scene_no += 1;
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                Action::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
            ctx.request_repaint();
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && self.tray.is_some() && !self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
    }

    /// 유리 바깥은 완전히 투명하게 둔다.
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        platform::clear_behind(frame);
        let ctx = ui.ctx().clone();
        self.connect_first(&self.worker.snapshot());
        // 남은 시간 표시를 위해 가끔만 다시 그린다. 움직이는 것이 없으면 CPU를 거의 쓰지 않는다.
        ctx.request_repaint_after(Duration::from_secs(20));
        self.light = theme::update(&ctx, self.cfg.theme);
        let fade = self.fade(&ctx);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_settings = false;
            self.show_connections = false;
        }

        // 빈 곳을 끌면 창이 움직인다. 버튼과 카드가 위에 놓이도록 가장 먼저 등록한다.
        let bg = ui.interact(ui.max_rect(), ui.scope_id().with("drag"), Sense::DRAG);
        if bg.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        let mut g = Scene::default();
        g.alpha = fade;
        let glass = ui.painter().add(Shape::Noop); // 유리는 맨 아래에 그리지만 모양은 마지막에 정해진다
        let screen = frame.winit_window().and_then(|w| platform::work_area(w));
        self.max_height =
            screen.map_or(MAX_HEIGHT, |r| (r.height() / ctx.pixels_per_point()).min(MAX_HEIGHT));
        // 창 크기가 바뀌는 중에도 배치가 흔들리지 않도록 창과 상관없는 크기로 배치한다.
        let area = Rect::from_min_size(
            pos2(MARGIN, MARGIN),
            vec2(width(&self.cfg) - 2.0 * MARGIN, self.max_height - 2.0 * MARGIN),
        );
        let natural = ui
            .scope_builder(UiBuilder::new().max_rect(area), |ui| {
                ui.multiply_opacity(fade);
                match self.cfg.mini {
                    true => self.mini(ui, &mut g),
                    false => vec2(width(&self.cfg), self.content(ui, &mut g)),
                }
            })
            .inner;

        // 내용이 늘어날 때는 창을 먼저 키우고, 줄어들 때는 유리가 다 줄어든 뒤 창을 줄인다.
        let target = (natural.y + g.growing).ceil().min(self.max_height);
        let id = Id::unique(("body", self.scene_no));
        let height = spring(&ctx, id, natural.y, natural.y, SMOOTH).max(natural.y).min(self.max_height);
        let settled = (height - target).abs() < 1.0;
        let want = vec2(natural.x.ceil(), target);
        if want.x != self.size.x || want.y > self.size.y + 1.0 || (settled && want.y < self.size.y - 1.0) {
            self.resize(&ctx, frame, want);
        }
        let body = vec2(want.x, if settled { self.size.y } else { height });
        ui.painter().set(glass, self.glass(ui, g, body));
    }
}

impl App {
    /// 가장 작은 보기. AI마다 가장 적게 남은 한도 하나를 링과 퍼센트로 보여주고, 필요한 창 크기를 돌려준다.
    fn mini(&mut self, ui: &mut Ui, g: &mut Scene) -> Vec2 {
        let pal = theme::colors(ui);
        const HEIGHT: f32 = 36.0;
        const RING: f32 = 24.0;
        let now = chrono::Local::now().timestamp();
        let snap = self.worker.snapshot();
        let all = Rect::from_min_size(egui::Pos2::ZERO, vec2(self.size.x.max(HEIGHT), HEIGHT));
        // 끌면 옮겨지고, 누르면 원래 크기로 돌아간다.
        let r = ui.interact(all, ui.scope_id().with("mini"), Sense::click_and_drag());
        if r.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if r.clicked() {
            self.switch_view(if self.cfg.compact { View::Compact } else { View::Full });
        }
        // 마우스를 올리면 로고가 '크게 보기' 표시로 바뀐다.
        let hover = spring(ui.ctx(), r.id.with("hover"), 0.0, if r.hovered() { 1.0 } else { 0.0 }, QUICK);
        let down = if r.is_pointer_button_down_on() { 1.0 } else { 0.0 };
        self.pressed = spring(ui.ctx(), r.id.with("press"), 0.0, down, QUICK);
        focus_ring(ui, &r, all.shrink(3.0), HEIGHT / 2.0);
        r.on_hover_cursor(egui::CursorIcon::PointingHand);

        let mut items = Vec::new();
        for a in snap.agents.iter().flatten().filter(|a| self.is_visible(a.source)) {
            let left = |l: &Limit| l.remaining_percent(now);
            let least = a.limits.iter().map(left).min_by(f64::total_cmp);
            // 남은 사용량을 알려주지 않는 AI는 뺀다. Claude는 로그인하면 나오므로 자리를 남긴다.
            if least.is_some() || a.source == Source::ClaudeCode {
                items.push((Some(a.source), least));
            }
        }
        if items.is_empty() {
            items.push((None, None));
        }

        let painter = ui.painter();
        let mut x = 6.0;
        for (source, left) in items {
            let ring = Rect::from_min_size(pos2(x, (HEIGHT - RING) / 2.0), Vec2::splat(RING));
            let id = Id::unique(("mini", self.scene_no, source.map(Source::id)));
            let fill = spring(ui.ctx(), id, 0.0, left.unwrap_or(0.0) as f32 / 100.0, GENTLE);
            g.ring(ring, level_color(pal, left.unwrap_or(100.0)), fill);
            let logo = Rect::from_center_size(ring.center(), Vec2::splat(12.0));
            match source {
                Some(s) => icons::logo(painter, s.id(), logo, 1.0 - hover),
                None => icons::paint(
                    painter,
                    logo.center(),
                    10.0,
                    Icon::Bars,
                    pal.muted.gamma_multiply(1.0 - hover),
                ),
            }
            if hover > 0.0 {
                icons::paint(painter, logo.center(), 10.0, Icon::Expand, pal.text.gamma_multiply(hover));
            }
            let text = left.map_or("–".into(), |l| rolling_percent(ui, id, l));
            let font = egui::FontId::new(BODY, bold());
            let at = pos2(ring.right() + 6.0, HEIGHT / 2.0);
            x = painter.text(at, egui::Align2::LEFT_CENTER, text, font, pal.text).right() + 10.0;
        }
        vec2(x + 2.0, HEIGHT)
    }

    /// 버튼과 카드를 배치하고 필요한 창 높이를 돌려준다.
    fn content(&mut self, ui: &mut Ui, g: &mut Scene) -> f32 {
        let pal = theme::colors(ui);
        let now = chrono::Local::now().timestamp();
        let snap = self.worker.snapshot();
        self.header(ui, g);
        ui.add_space(MARGIN - 8.0);
        let top = ui.cursor().top();
        // 넘치는 내용은 창 아래쪽에서 서서히 흐려진다.
        g.clip = (if self.scrolled { top } else { 0.0 }, self.max_height - MARGIN + 6.0);
        // 스크롤 막대가 카드를 가리지 않도록 오른쪽 여백까지 넓힌다.
        let mut area = ui.available_rect_before_wrap();
        let width = area.width();
        area.max.x += MARGIN - 3.0;
        let mut wide = ui.new_child(UiBuilder::new().max_rect(area));
        let out = egui::ScrollArea::vertical().auto_shrink([false, true]).show(&mut wide, |ui| {
            ui.set_max_width(width);
            let no = self.scene_no;
            let open = self.show_settings && !self.cfg.compact;
            reveal(ui, g, "settings", open, |ui, g| {
                card(ui, g, "settings", false, |ui, g| self.settings(ui, g));
            });
            let choosing = self.show_connections && !self.cfg.compact;
            reveal(ui, g, "connections", choosing, |ui, g| {
                card(ui, g, "connections", false, |ui, g| self.connections(ui, g, &snap));
            });
            // 사라지는 동안에도 마지막 안내를 보여준다.
            if let Some(n) = &self.notice {
                self.last_notice.clone_from(n);
            }
            reveal(ui, g, "notice", self.notice.is_some(), |ui, g| {
                let r = card(ui, g, "notice", true, |ui, _| {
                    ui.label(RichText::new(&self.last_notice).size(SMALL).color(pal.warning));
                });
                if r.on_hover_text("누르면 사라집니다").clicked() {
                    self.notice = None;
                }
            });
            let text = |ui: &mut Ui, t: &str| ui.label(RichText::new(t).color(pal.muted));
            match &snap.agents {
                None if snap.scanning => {
                    text(ui, "지난 기록을 읽는 중입니다. 처음에는 조금 걸릴 수 있습니다.");
                }
                None => {}
                Some(list) => {
                    let shown: Vec<_> = list.iter().filter(|a| self.is_visible(a.source)).collect();
                    for (i, a) in list.iter().enumerate() {
                        // 연결하거나 끊으면 펼쳐지고 접힌다.
                        reveal(ui, g, a.source.id(), self.is_visible(a.source) && !choosing, |ui, g| {
                            appear(ui, g, Id::unique((no, a.source.id())), i, |ui, g| {
                                match self.cfg.compact {
                                    true => self.agent_compact(ui, g, a, &snap, now),
                                    false => self.agent(ui, g, a, &snap, now),
                                }
                            });
                        });
                    }
                    if !choosing {
                        if shown.is_empty() {
                            text(ui, "연결한 AI가 없습니다. 쓰고 있는 AI를 골라 연결하세요.");
                        } else if shown.len() > 1 && !self.cfg.compact {
                            appear(ui, g, Id::unique((no, "footer")), shown.len(), |ui, _| {
                                footer(ui, &shown)
                            });
                        }
                        // 작게 보기에서는 자리를 아끼려고 비어 있을 때만 보여준다.
                        if shown.is_empty() || !self.cfg.compact {
                            ui.vertical_centered(|ui| {
                                if ui.button("AI 연결하기").clicked() {
                                    self.open_connections();
                                }
                            });
                        }
                    }
                }
            }
            if !snap.errors.is_empty() {
                let text = format!("읽지 못한 항목 {}개", snap.errors.len());
                let list = snap.errors.iter().take(8).cloned().collect::<Vec<_>>().join("\n");
                ui.label(RichText::new(text).size(SMALL).color(pal.warning)).on_hover_text(list);
            }
        });
        self.scrolled = out.state.unclamped_offset().y > 0.5;
        out.inner_rect.top() + out.content_size.y + MARGIN
    }

    /// 모아 둔 유리 조각에 마우스 위치를 더해 그릴 준비를 한다.
    fn glass(&mut self, ui: &Ui, g: Scene, body: Vec2) -> Shape {
        let ctx = ui.ctx();
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let near = spring(ctx, Id::unique("near"), 0.0, if pointer.is_some() { 1.0 } else { 0.0 }, SMOOTH);
        let id = Id::unique("pointer");
        let last: Vec2 = ctx.data(|d| d.get_temp(id)).unwrap_or(body / 2.0);
        let target = pointer.map_or(last, |p| p.to_vec2());
        ctx.data_mut(|d| d.insert_temp(id, target));
        let follow = |axis: &str, v: f32| spring(ctx, id.with(axis), v, v, QUICK);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, ui.ctx().content_rect().size());
        let look = Look {
            size: body,
            body: Rect::from_min_size(egui::Pos2::ZERO, body).shrink(if self.cfg.mini {
                self.pressed
            } else {
                0.0
            }),
            radius: WINDOW_RADIUS.min(body.y / 2.0),
            pointer: vec2(follow("x", target.x), follow("y", target.y)),
            pointer_glow: near.clamp(0.0, 1.0),
            light: self.light,
            opacity: 1.0 - self.cfg.transparency.clamp(0.0, 0.45),
        };
        g.into_shape(screen, look)
    }
}

fn bold() -> egui::FontFamily {
    egui::FontFamily::Name(platform::BOLD.into())
}

/// 키보드로 고른 항목을 둘러싸는 선
fn focus_ring(ui: &Ui, r: &Response, rect: Rect, radius: f32) {
    if r.gained_focus() {
        ui.scroll_to_rect(rect, None);
    }
    let t = spring(ui.ctx(), r.id.with("focus"), 0.0, if r.has_focus() { 1.0 } else { 0.0 }, QUICK);
    if t > 0.01 {
        let color = theme::colors(ui).accent.gamma_multiply(t);
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.5, color), egui::StrokeKind::Outside);
    }
}

/// 내용을 유리 카드에 담는다. 마우스를 올리면 살짝 떠오르고 누르면 눌린다.
fn card(
    ui: &mut Ui,
    g: &mut Scene,
    name: &str,
    clickable: bool,
    add: impl FnOnce(&mut Ui, &mut Scene),
) -> Response {
    let index = g.reserve_card();
    // 카드 전체를 누를 수 있지만, 안에 있는 버튼이 우선한다.
    let sense = if clickable { Sense::click() } else { Sense::hover() };
    let r = ui.scope_builder(UiBuilder::new().id_salt(name).sense(sense), |ui| {
        Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            add(ui, g);
        });
    });
    let r = r.response;
    let to = |on: bool| if on && clickable { 1.0 } else { 0.0 };
    let hover = spring(ui.ctx(), r.id.with("hover"), 0.0, to(r.contains_pointer()), QUICK);
    let press = spring(ui.ctx(), r.id.with("press"), 0.0, to(r.is_pointer_button_down_on()), QUICK);
    g.set_card(index, r.rect.shrink(1.5 * press), hover);
    focus_ring(ui, &r, r.rect, 12.0);
    if clickable { r.on_hover_cursor(egui::CursorIcon::PointingHand) } else { r }
}

/// 처음 나타날 때 순서대로 떠오르며 선명해진다.
fn appear(ui: &mut Ui, g: &mut Scene, id: Id, order: usize, add: impl FnOnce(&mut Ui, &mut Scene)) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let start: f64 = ctx.data_mut(|d| *d.get_temp_mut_or(id.with("start"), now));
    let started = now - start >= order as f64 * 0.045;
    if !started {
        ctx.request_repaint();
    }
    let t = spring(&ctx, id, 0.0, if started { 1.0 } else { 0.0 }, SMOOTH);
    let (alpha, offset) = (g.alpha, g.offset);
    let shift = vec2(0.0, 10.0 * (1.0 - t));
    g.alpha *= t.clamp(0.0, 1.0);
    g.offset += shift;
    ui.with_visual_transform(TSTransform::from_translation(shift), |ui| {
        ui.multiply_opacity(t.clamp(0.0, 1.0));
        add(ui, g);
    });
    (g.alpha, g.offset) = (alpha, offset);
}

/// 부드럽게 펼치고 접는 영역
fn reveal(ui: &mut Ui, g: &mut Scene, name: &str, open: bool, add: impl FnOnce(&mut Ui, &mut Scene)) {
    let ctx = ui.ctx().clone();
    let id = ui.scope_id().with(name);
    let target = if open { 1.0 } else { 0.0 };
    let t = spring(&ctx, id, target, target, SMOOTH).clamp(0.0, 1.0);
    if t <= 0.0 {
        return;
    }
    let origin = ui.cursor().min;
    let known: f32 = ctx.data(|d| d.get_temp(id.with("height"))).unwrap_or(0.0);
    let area = Rect::from_min_size(origin, vec2(ui.available_width(), f32::INFINITY));
    let mut child = ui.new_child(UiBuilder::new().id_salt(name).max_rect(area));
    let (alpha, clip) = (g.alpha, g.clip);
    if t < 1.0 {
        let bottom = origin.y + known * t;
        let visible =
            Rect::from_min_max(pos2(f32::NEG_INFINITY, f32::NEG_INFINITY), pos2(f32::INFINITY, bottom));
        child.shrink_clip_rect(visible);
        child.multiply_opacity(t);
        g.alpha *= t;
        g.clip.1 = g.clip.1.min(bottom + 24.0 * t);
    }
    add(&mut child, g);
    (g.alpha, g.clip) = (alpha, clip);
    let full = child.min_rect().height();
    ctx.data_mut(|d| d.insert_temp(id.with("height"), full));
    // 뒤에 붙는 간격까지 함께 줄여야 접힘이 끝날 때 튀지 않는다.
    let gap = ui.spacing().item_spacing.y;
    let height = ((full + gap) * t - gap).max(0.0);
    ui.advance_cursor_after_rect(Rect::from_min_size(origin, vec2(area.width(), height)));
    g.growing += (full + gap) * (target - t);
}

/// 유리 슬라이더. 놓는 순간 true를 돌려준다.
fn slider(ui: &mut Ui, g: &mut Scene, value: &mut f32, max: f32) -> bool {
    let pal = theme::colors(ui);
    let (r, response) = ui.allocate_exact_size(vec2(130.0, 20.0), Sense::click_and_drag());
    let track = Rect::from_center_size(r.center(), vec2(r.width(), 8.0));
    let (left, length) = (r.left() + 8.0, r.width() - 16.0);
    if let Some(p) = response.interact_pointer_pos() {
        *value = ((p.x - left) / length).clamp(0.0, 1.0) * max;
    }
    if response.has_focus() {
        // 키보드 좌우 화살표로도 움직인다.
        let arrows = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, arrows));
        let presses = |key| ui.input(|i| i.num_presses(key)) as f32;
        let steps = presses(egui::Key::ArrowRight) - presses(egui::Key::ArrowLeft);
        *value = (*value + steps * max / 20.0).clamp(0.0, max);
    }
    let held = if response.is_pointer_button_down_on() { 1.0 } else { 0.0 };
    let grow = spring(ui.ctx(), response.id, 0.0, held, QUICK);
    let part = (*value / max).clamp(0.0, 1.0);
    g.bar(track, pal.muted, part, false);
    let knob = Rect::from_center_size(
        pos2(left + length * part, r.center().y),
        vec2(17.0 + 6.0 * grow, 15.0 + 2.0 * grow),
    );
    paint_knob(ui, knob);
    focus_ring(ui, &response, knob, knob.height() / 2.0);
    let done = response.drag_stopped() || response.clicked() || response.lost_focus();
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
    done
}

/// 여러 개 중 하나를 고른다. 고른 자리로 판이 미끄러진다.
fn segmented<T: Copy + PartialEq>(ui: &mut Ui, g: &mut Scene, value: &mut T, choices: &[(T, &str)]) -> bool {
    let pal = theme::colors(ui);
    const SIZE: Vec2 = Vec2::new(48.0, 24.0);
    let (r, _) = ui.allocate_exact_size(vec2(SIZE.x * choices.len() as f32, SIZE.y), Sense::hover());
    let cell = |i: usize| Rect::from_min_size(r.min + vec2(SIZE.x * i as f32, 0.0), SIZE);
    let mut changed = false;
    let responses: Vec<Response> = choices
        .iter()
        .enumerate()
        .map(|(i, c)| ui.interact(cell(i), ui.scope_id().with(c.1), Sense::click()))
        .collect();
    for (r, (choice, _)) in responses.iter().zip(choices) {
        if r.clicked() && *value != *choice {
            *value = *choice;
            changed = true;
        }
    }
    let chosen = choices.iter().position(|c| c.0 == *value).unwrap_or(0);
    let x = cell(chosen).center().x - r.left();
    let x = r.left() + spring(ui.ctx(), ui.scope_id().with("thumb"), x, x, QUICK);
    g.pill(r, pal.text, 0.08, 1.0);
    g.pill(Rect::from_center_size(pos2(x, r.center().y), SIZE - Vec2::splat(4.0)), pal.thumb, 1.0, 1.0);
    for (i, response) in responses.into_iter().enumerate() {
        focus_ring(ui, &response, cell(i).shrink(2.0), 10.0);
        let color = if i == chosen || response.hovered() { pal.text } else { pal.muted };
        let font = egui::FontId::proportional(SMALL);
        ui.painter().text(cell(i).center(), egui::Align2::CENTER_CENTER, choices[i].1, font, color);
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    changed
}

fn paint_knob(ui: &Ui, knob: Rect) {
    let edge = Stroke::new(1.0, Color32::from_black_alpha(28));
    ui.painter().rect(knob, knob.height() / 2.0, Color32::WHITE, edge, egui::StrokeKind::Outside);
}

/// 유리 스위치가 달린 한 줄
fn toggle(
    ui: &mut Ui,
    g: &mut Scene,
    on: &mut bool,
    agent: Option<Source>,
    name: &str,
    note: &str,
) -> Response {
    let pal = theme::colors(ui);
    let width = ui.available_width();
    let builder = UiBuilder::new().id_salt(name).sense(Sense::click());
    let mut r = ui
        .scope_builder(builder, |ui| {
            ui.horizontal(|ui| {
                ui.set_width(width);
                ui.set_height(24.0);
                if let Some(s) = agent {
                    icons::agent(ui, s.id());
                }
                ui.label(RichText::new(name).size(BODY));
                ui.label(RichText::new(note).size(SMALL).color(pal.muted));
            });
        })
        .response;
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let t = spring(ui.ctx(), r.id.with("knob"), *on as u8 as f32, *on as u8 as f32, QUICK);
    let track = Rect::from_center_size(pos2(r.rect.right() - 17.0, r.rect.center().y), vec2(34.0, 20.0));
    let mix = t.clamp(0.0, 1.0);
    let to = |on: bool| if on { 1.0 } else { 0.0 };
    let hover = spring(ui.ctx(), r.id.with("hover"), 0.0, to(r.hovered()), QUICK);
    let press = spring(ui.ctx(), r.id.with("press"), 0.0, to(r.is_pointer_button_down_on()), QUICK);
    g.pill(track, pal.text, 0.12 + 0.06 * hover, 1.0);
    g.pill(track, pal.accent, 0.88, mix);
    // 누르거나 움직이는 동안 손잡이가 물방울처럼 늘어난다.
    let stretch = (5.0 * (1.0 - (2.0 * mix - 1.0).abs())).max(4.0 * press);
    let knob = Rect::from_center_size(
        pos2(track.left() + 10.0 + 14.0 * t + stretch * (0.5 - mix), track.center().y),
        vec2(15.0 + stretch, 15.0 - stretch * 0.3),
    );
    paint_knob(ui, knob);
    focus_ring(ui, &r, track, 10.0);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 지금은 폴더가 없어도 전에 읽어 둔 기록이 있는지
fn has_history(snap: &Snapshot, s: Source) -> bool {
    snap.agents.iter().flatten().any(|a| a.source == s && a.lifetime().total() > 0)
}

fn no_limit_reason(a: &AgentReport) -> (&'static str, &'static str) {
    match a.source {
        _ if a.lifetime().total() == 0 => {
            ("아직 기록이 없습니다", "이 PC에서 한 번 사용하면 자동으로 나타납니다.")
        }
        Source::Codex => {
            ("남은 사용량 기록 없음", "ChatGPT 구독으로 로그인해 Codex를 한 번 사용하면 표시됩니다.")
        }
        Source::Gemini => (
            "남은 사용량은 제공되지 않음",
            "Gemini CLI는 남은 한도를 PC에 기록하지 않습니다. CLI에서 /stats로 확인하세요.",
        ),
        Source::OpenCode => (
            "남은 사용량은 제공되지 않음",
            "OpenCode는 연결한 AI 서비스마다 한도가 달라 따로 기록하지 않습니다.",
        ),
        _ => ("쓴 토큰만 표시됩니다", "이 AI의 남은 사용량은 아직 확인할 수 없습니다."),
    }
}

fn chevron(ui: &mut Ui, open: bool) {
    let pal = theme::colors(ui);
    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    let t = spring(ui.ctx(), ui.scope_id().with("chevron"), 0.0, if open { 1.0 } else { 0.0 }, QUICK);
    let (c, y) = (r.center(), 2.0 - 4.0 * t);
    let points = vec![c + vec2(-3.5, -y), c + vec2(0.0, y), c + vec2(3.5, -y)];
    ui.painter().line(points, Stroke::new(1.4, pal.muted));
}

/// 값이 최근 것이면 일시적인 실패는 알리지 않는다.
fn has_fresh_limits(a: &AgentReport, now: i64) -> bool {
    a.limits.iter().any(|l| now - l.observed_at < 1800)
}

fn level_color(pal: Palette, left: f64) -> Color32 {
    match left {
        x if x <= 10.0 => pal.red,
        x if x <= 30.0 => pal.amber,
        _ => pal.accent,
    }
}

/// 남은 비율이 바뀌면 숫자도 게이지와 함께 움직인다.
fn rolling_percent(ui: &Ui, id: Id, left: f64) -> String {
    let shown = spring(ui.ctx(), id.with("number"), left as f32, left as f32, GENTLE);
    format::percent_left(if shown == left as f32 { left } else { shown as f64 })
}

fn reset_text(l: &Limit, now: i64) -> String {
    match l.resets_at {
        Some(_) if l.is_reset(now) => "초기화됨".to_string(),
        Some(t) => format!("{} 후 초기화", format::duration(t - now)),
        None => String::new(),
    }
}

fn limit_donut(ui: &mut Ui, g: &mut Scene, id: Id, l: &Limit, now: i64) {
    let pal = theme::colors(ui);
    let left = l.remaining_percent(now);
    let fill = spring(ui.ctx(), id, 0.0, left as f32 / 100.0, GENTLE);
    let r = ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
        g.ring(rect, level_color(pal, left), fill);
        let font = egui::FontId::new(BODY, bold());
        let percent = rolling_percent(ui, id, left);
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, percent, font, pal.text);
        ui.add(egui::Label::new(RichText::new(&l.label).size(SMALL).color(pal.muted)).truncate());
    });
    let (left, reset) = (format::percent_left(left), reset_text(l, now));
    let age = format::ago(now - l.observed_at);
    let hint = format!("{}\n{left} 남음\n{reset}\n{age} 기준", l.label);
    r.response.on_hover_text(hint.replace("\n\n", "\n"));
}

fn limit_row(ui: &mut Ui, g: &mut Scene, id: Id, l: &Limit, now: i64) {
    let pal = theme::colors(ui);
    let left = l.remaining_percent(now);
    let color = level_color(pal, left);
    let percent = rolling_percent(ui, id, left);
    ui.horizontal(|ui| {
        icons::small(ui, if l.label.contains("시간") { Icon::Clock } else { Icon::Calendar }, pal.muted);
        ui.label(RichText::new(&l.label).size(SMALL).color(pal.muted));
        ui.label(RichText::new(format!("{percent} 남음")).size(BODY).family(bold()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(reset_text(l, now)).size(SMALL).color(pal.muted));
        });
    });
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    g.bar(r, color, spring(ui.ctx(), id, 0.0, left as f32 / 100.0, GENTLE), true);
}

/// 채팅과 클라우드까지 합친 Claude 전체 사용량
fn account_usage(ui: &mut Ui, u: &AccountUsage) {
    let pal = theme::colors(ui);
    ui.label(RichText::new("Claude 전체 사용량 (주간 한도 기준)").size(SMALL).color(pal.muted)).on_hover_text(
        "채팅, 클라우드 세션, Claude Code, Cowork를 모두 합친 양입니다.\n주간 한도를 100%로 보고, 사용률이 늘어난 만큼 더합니다.",
    );
    let since = u.today_since.and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|t| {
        let t = t.with_timezone(&chrono::Local).format("%H:%M");
        format!("오늘은 처음 확인한 {t}부터 셉니다.")
    });
    ui.columns(3, |c| {
        let r = stat_text(&mut c[0], Icon::Sun, "오늘", format::percent_used(u.today));
        if let Some(since) = &since {
            r.on_hover_text(since);
        }
        stat_text(&mut c[1], Icon::Calendar, "최근 7일", format::percent_used(u.week));
    });
    if let Some(since) = since {
        ui.label(RichText::new(since).size(SMALL).color(pal.muted));
    }
}

fn stat(ui: &mut Ui, icon: Icon, name: &str, t: Tokens) {
    let total = motion::count(ui.ctx(), ui.scope_id().with(name), t.total());
    stat_text(ui, icon, name, format::tokens(total))
        .on_hover_text(format!("{} 토큰", format::commas(t.total())));
}

fn stat_text(ui: &mut Ui, icon: Icon, name: &str, value: String) -> Response {
    let pal = theme::colors(ui);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            icons::small(ui, icon, pal.muted);
            ui.label(RichText::new(name).size(SMALL).color(pal.muted));
        });
        ui.label(RichText::new(value).size(BODY).family(bold()))
    })
    .inner
}

fn row(ui: &mut Ui, name: &str, value: u64) {
    let pal = theme::colors(ui);
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).size(SMALL).color(pal.muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(format::tokens(value)).size(SMALL));
        });
    });
}

fn line(ui: &mut Ui) {
    let pal = theme::colors(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, pal.line));
}

fn details(ui: &mut Ui, a: &AgentReport) {
    let pal = theme::colors(ui);
    let t = a.lifetime();
    line(ui);
    row(ui, "최근 30일", a.usage.month.total());
    line(ui);
    row(ui, "입력", t.input);
    row(ui, "출력 (추론 포함)", t.output);
    row(ui, "캐시 저장", t.cache_write);
    row(ui, "캐시 재사용", t.cache_read);
    row(ui, "캐시 재사용을 뺀 합계", t.without_cache_read());
    if a.usage.models.iter().any(|m| m.all.total() > 0) {
        line(ui);
        for m in a.usage.models.iter().take(6) {
            row(ui, &m.model, m.all.total());
        }
    }
    if a.recovered.total() > 0 || a.usage.first_ts.is_some() {
        line(ui);
    }
    if a.cowork.total() > 0 {
        row(ui, "이 중 Cowork", a.cowork.total());
    }
    if a.recovered.total() > 0 {
        row(ui, "삭제된 로그 (추정)", a.recovered.total());
    }
    if let Some(first) = a.usage.first_ts.and_then(|t| chrono::DateTime::from_timestamp(t, 0)) {
        let d = first.with_timezone(&chrono::Local).format("%Y-%m-%d");
        ui.label(RichText::new(format!("가장 오래된 기록: {d}")).size(SMALL).color(pal.muted));
    }
}

fn footer(ui: &mut Ui, list: &[&AgentReport]) {
    let pal = theme::colors(ui);
    let (mut today, mut all) = (Tokens::default(), Tokens::default());
    for a in list {
        today += a.usage.today;
        all += a.lifetime();
    }
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(RichText::new("토큰 합계").size(SMALL).color(pal.muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(12.0);
            let count = |name: &str, t: Tokens| {
                format::tokens(motion::count(ui.ctx(), Id::unique(("footer", name)), t.total()))
            };
            let text = format!("오늘 {}  ·  누적 {}", count("today", today), count("all", all));
            ui.label(RichText::new(text).size(BODY).family(bold()));
        });
    });
}
