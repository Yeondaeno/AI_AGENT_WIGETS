//! 위젯 화면.

use crate::{platform, worker::Snapshot, worker::Worker};
use ai_usage::claude_limits::Problem;
use ai_usage::config::Config;
use ai_usage::model::{Limit, Source, Tokens};
use ai_usage::sources::AgentReport;
use ai_usage::{format, paths, statusline};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Ui, UiBuilder, Vec2,
    ViewportCommand,
};
use std::collections::HashSet;
use std::time::Duration;

pub const WIDTH: f32 = 320.0;
const MAX_HEIGHT: f32 = 760.0;

const BG: Color32 = Color32::from_rgb(27, 29, 35);
const CARD: Color32 = Color32::from_rgb(38, 41, 49);
const TRACK: Color32 = Color32::from_rgb(58, 62, 72);
const TEXT: Color32 = Color32::from_rgb(236, 238, 242);
const MUTED: Color32 = Color32::from_rgb(160, 166, 178);
const GREEN: Color32 = Color32::from_rgb(74, 201, 126);
const AMBER: Color32 = Color32::from_rgb(240, 180, 65);
const RED: Color32 = Color32::from_rgb(240, 98, 92);

pub struct App {
    cfg: Config,
    worker: Worker,
    expanded: HashSet<Source>,
    show_settings: bool,
    autostart: bool,
    claude_connected: bool,
    /// 설정 변경 결과나 오류 안내
    notice: Option<String>,
    height: f32,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, cfg: Config, warning: Option<String>) -> App {
        let ctx = &cc.egui_ctx;
        let has_font = platform::install_korean_font(ctx);
        platform::round_corners(cc);
        ctx.set_theme(egui::Theme::Dark);
        ctx.global_style_mut(|s| {
            s.visuals.override_text_color = Some(TEXT);
            s.visuals.widgets.inactive.bg_fill = TRACK;
            s.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, MUTED); // 체크박스 테두리
            s.visuals.widgets.inactive.fg_stroke = Stroke::new(2.0, GREEN);
            s.interaction.selectable_labels = false; // 글자 위를 잡고도 창을 옮길 수 있게
            s.spacing.item_spacing = Vec2::new(6.0, 4.0);
        });
        let font_notice = (!has_font).then(|| "Korean font not found: install Noto Sans CJK".to_string());
        App {
            worker: Worker::start(&cfg, ctx.clone()),
            cfg,
            expanded: HashSet::new(),
            show_settings: false,
            autostart: platform::autostart_enabled(),
            claude_connected: statusline::is_connected(),
            notice: warning.or(font_notice),
            height: 0.0,
        }
    }

    fn save_config(&mut self) {
        if let Err(e) = self.cfg.save() {
            self.notice = Some(format!("설정을 저장하지 못했습니다: {e}"));
        }
    }

    fn header(&mut self, ui: &mut Ui, snap: &Snapshot) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("AI 사용량").size(15.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if icon_button(ui, Icon::Close, "닫기", false) {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                if icon_button(ui, Icon::Minimize, "최소화", false) {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                if icon_button(ui, Icon::Settings, "설정", self.show_settings) {
                    self.show_settings = !self.show_settings;
                }
                if icon_button(ui, Icon::Pin, "항상 위에 표시", self.cfg.always_on_top) {
                    self.cfg.always_on_top = !self.cfg.always_on_top;
                    let level = match self.cfg.always_on_top {
                        true => egui::WindowLevel::AlwaysOnTop,
                        false => egui::WindowLevel::Normal,
                    };
                    ui.ctx().send_viewport_cmd(ViewportCommand::WindowLevel(level));
                    self.save_config();
                }
                if snap.scanning {
                    ui.add_sized([24.0, 22.0], egui::Spinner::new().size(13.0).color(MUTED));
                } else if icon_button(ui, Icon::Refresh, "지금 새로고침", false) {
                    self.worker.refresh();
                }
            });
        });
    }

    fn settings(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            let mut on = self.autostart;
            if ui.checkbox(&mut on, "컴퓨터를 켜면 자동 실행").changed() {
                match platform::set_autostart(on) {
                    Ok(()) => self.autostart = on,
                    Err(e) => self.notice = Some(format!("자동 실행 설정 실패: {e}")),
                }
            }
            let mut on = self.claude_connected;
            let hint = "Claude Code 설정 파일(~/.claude/settings.json)에 상태줄을 등록합니다.\n\
                        터미널에서 Claude Code를 쓰는 동안 남은 사용량이 바로 갱신됩니다.\n\
                        기존 설정은 settings.json.ai-usage-backup으로 백업합니다.";
            if ui.checkbox(&mut on, "Claude Code 상태줄 연동").on_hover_text(hint).changed() {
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
            ui.label(RichText::new("데이터 폴더 위치").size(11.0).color(MUTED)).on_hover_text(hint);
        });
    }

    fn agent(&mut self, ui: &mut Ui, a: &AgentReport, snap: &Snapshot, now: i64) {
        let open = self.expanded.contains(&a.source);
        // 카드 전체를 누를 수 있지만, 안에 있는 버튼이 우선한다.
        let clickable = UiBuilder::new().id_salt(a.source.id()).sense(Sense::click());
        let r = ui.scope_builder(clickable, |ui| {
            card(ui, |ui| self.agent_card(ui, a, snap, open, now));
        });
        let r = r.response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() && !self.expanded.remove(&a.source) {
            self.expanded.insert(a.source);
        }
    }

    fn agent_card(&self, ui: &mut Ui, a: &AgentReport, snap: &Snapshot, open: bool, now: i64) {
        ui.horizontal(|ui| {
            dot(ui, accent(a.source));
            ui.label(RichText::new(a.source.name()).size(13.5).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                chevron(ui, open);
                if let Some(l) = a.limits.iter().max_by_key(|l| l.observed_at) {
                    let age = format!("{} 기준", format::ago(now - l.observed_at));
                    ui.label(RichText::new(age).size(10.5).color(MUTED));
                }
            });
        });
        for l in &a.limits {
            limit_row(ui, l, now);
        }
        if a.source == Source::ClaudeCode {
            // 값이 최근 것이면 일시적인 실패는 알리지 않는다.
            let fresh = a.limits.iter().any(|l| now - l.observed_at < 1800);
            if !fresh {
                self.claude_status(ui, snap);
            }
        } else if a.limits.is_empty() {
            let (text, why) = no_limit_reason(a.source);
            ui.label(RichText::new(text).size(11.0).color(MUTED)).on_hover_text(why);
        }
        ui.add_space(2.0);
        ui.columns(3, |c| {
            stat(&mut c[0], "오늘", a.usage.today);
            stat(&mut c[1], "최근 7일", a.usage.week);
            stat(&mut c[2], "전체 누적", a.lifetime());
        });
        if open {
            details(ui, a);
        }
    }

    /// Claude의 남은 사용량이 없는 이유와 해결 버튼
    fn claude_status(&self, ui: &mut Ui, snap: &Snapshot) {
        let small = |t: String, c: Color32| RichText::new(t).size(11.0).color(c);
        if snap.logging_in {
            ui.label(small("열린 창과 브라우저에서 로그인을 마쳐 주세요.".into(), AMBER));
            return;
        }
        let Some(p) = &snap.claude_problem else {
            ui.label(small("남은 사용량을 확인하는 중입니다.".into(), MUTED));
            return;
        };
        ui.label(small(p.to_string(), AMBER));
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

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let now = chrono::Local::now().timestamp();
        let snap = self.worker.snapshot();
        let ctx = ui.ctx().clone();
        // 남은 시간 표시를 위해 가끔만 다시 그린다. 평소 CPU를 거의 쓰지 않는다.
        ctx.request_repaint_after(Duration::from_secs(20));

        // 빈 곳을 끌면 창이 움직인다. 버튼과 카드가 위에 놓이도록 가장 먼저 등록한다.
        let bg = ui.interact(ui.max_rect(), ui.scope_id().with("drag"), Sense::drag());
        if bg.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        let frame = Frame::new().fill(BG).inner_margin(Margin::same(10));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            self.header(ui, &snap);
            ui.add_space(2.0);
            let out = egui::ScrollArea::vertical().show(ui, |ui| {
                if self.show_settings {
                    self.settings(ui);
                }
                if let Some(n) = self.notice.clone() {
                    let r = card(ui, |ui| ui.label(RichText::new(n).size(11.5).color(AMBER)));
                    let r = ui.interact(r.rect, ui.scope_id().with("notice"), Sense::click());
                    if r.on_hover_text("누르면 사라집니다").clicked() {
                        self.notice = None;
                    }
                }
                match &snap.agents {
                    None if snap.scanning => {
                        ui.label(RichText::new("지난 기록을 읽는 중입니다. 처음에는 조금 걸릴 수 있습니다.").color(MUTED));
                    }
                    None => {}
                    Some(list) if list.is_empty() => {
                        ui.label(RichText::new("이 PC에서 Claude Code, Codex, Gemini CLI, OpenCode의 기록을 찾지 못했습니다.").color(MUTED));
                    }
                    Some(list) => {
                        for a in list {
                            self.agent(ui, a, &snap, now);
                        }
                        if list.len() > 1 {
                            footer(ui, list);
                        }
                    }
                }
                if !snap.errors.is_empty() {
                    ui.label(RichText::new(format!("읽지 못한 항목 {}개", snap.errors.len())).size(11.0).color(AMBER))
                        .on_hover_text(snap.errors.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
                }
            });
            // 내용에 맞춰 창 높이를 조절한다.
            let want = (out.inner_rect.top() + out.content_size.y + 10.0).ceil().min(MAX_HEIGHT);
            if (want - self.height).abs() > 1.0 {
                self.height = want;
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(WIDTH, want)));
            }
        });
    }
}

fn accent(s: Source) -> Color32 {
    match s {
        Source::ClaudeCode => Color32::from_rgb(217, 119, 87),
        Source::Cowork => Color32::from_rgb(232, 168, 124),
        Source::Codex => Color32::from_rgb(120, 200, 190),
        Source::Gemini => Color32::from_rgb(104, 151, 245),
        Source::OpenCode => Color32::from_rgb(178, 148, 240),
    }
}

fn no_limit_reason(s: Source) -> (&'static str, &'static str) {
    match s {
        Source::ClaudeCode | Source::Cowork => (
            "한도는 Claude Code와 함께 씁니다",
            "Claude 구독 한도는 Code와 Cowork가 나눠 씁니다. 위쪽 Claude Code의 남은 사용량을 보세요.",
        ),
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
    }
}

/// 글꼴에 따라 특수문자가 빠질 수 있어 아이콘은 직접 그린다.
enum Icon {
    Close,
    Minimize,
    Settings,
    Pin,
    Refresh,
}

fn icon_button(ui: &mut Ui, icon: Icon, hint: &str, active: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(24.0, 22.0), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, 5.0, TRACK);
    }
    let color = if active { GREEN } else { MUTED };
    let s = Stroke::new(1.5, color);
    let at = |x: f32, y: f32| rect.center() + Vec2::new(x, y);
    let p = ui.painter();
    match icon {
        Icon::Close => {
            p.line_segment([at(-4.0, -4.0), at(4.0, 4.0)], s);
            p.line_segment([at(-4.0, 4.0), at(4.0, -4.0)], s);
        }
        Icon::Minimize => {
            p.line_segment([at(-4.5, 0.0), at(4.5, 0.0)], s);
        }
        Icon::Settings => {
            for (y, knob) in [(-3.5, 2.0), (3.5, -2.0)] {
                p.line_segment([at(-5.5, y), at(5.5, y)], s);
                p.circle_filled(at(knob, y), 2.6, color);
            }
        }
        Icon::Pin => {
            p.circle_filled(at(0.0, -3.0), 3.4, color);
            p.line_segment([at(0.0, 0.0), at(0.0, 6.0)], s);
        }
        Icon::Refresh => {
            let arc = |deg: f32| {
                let a = deg.to_radians();
                at(5.0 * a.cos(), 5.0 * a.sin())
            };
            p.line((0..=14).map(|i| arc(-20.0 + 20.0 * i as f32)).collect(), s);
            let tip = arc(260.0);
            p.line_segment([tip, tip + Vec2::new(-3.8, -1.6)], s);
            p.line_segment([tip, tip + Vec2::new(-2.0, 3.6)], s);
        }
    }
    r.on_hover_text(hint).clicked()
}

fn chevron(ui: &mut Ui, open: bool) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), Sense::hover());
    let (c, y) = (r.center(), if open { -2.0 } else { 2.0 });
    let points = vec![c + Vec2::new(-3.5, -y), c + Vec2::new(0.0, y), c + Vec2::new(3.5, -y)];
    ui.painter().line(points, Stroke::new(1.4, MUTED));
}

fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::Response {
    Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .response
}

fn dot(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 4.5, color);
}

fn limit_row(ui: &mut Ui, l: &Limit, now: i64) {
    let left = l.remaining_percent(now);
    let color = match left {
        x if x <= 10.0 => RED,
        x if x <= 30.0 => AMBER,
        _ => GREEN,
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(&l.label).size(11.5).color(MUTED));
        ui.label(
            RichText::new(format!("{} 남음", format::percent_left(left))).size(12.5).strong().color(color),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let text = match l.resets_at {
                Some(_) if l.is_reset(now) => "초기화됨".to_string(),
                Some(t) => format!("{} 후 초기화", format::duration(t - now)),
                None => String::new(),
            };
            ui.label(RichText::new(text).size(10.5).color(MUTED));
        });
    });
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(r, 3.0, TRACK);
    if left > 0.0 {
        let mut fill = r;
        fill.set_width((r.width() * left as f32 / 100.0).max(6.0));
        ui.painter().rect_filled(fill, 3.0, color);
    }
}

fn stat(ui: &mut Ui, name: &str, t: Tokens) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(RichText::new(name).size(10.5).color(MUTED));
        ui.label(RichText::new(format::tokens(t.total())).size(13.5).strong())
            .on_hover_text(format!("{} 토큰", format::commas(t.total())));
    });
}

fn row(ui: &mut Ui, name: &str, value: u64) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).size(11.0).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(format::tokens(value)).size(11.0));
        });
    });
}

fn details(ui: &mut Ui, a: &AgentReport) {
    let t = a.lifetime();
    let line = |ui: &mut Ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 7.0), Sense::hover());
        ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, TRACK));
    };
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
    if a.recovered.total() > 0 {
        row(ui, "삭제된 로그 (추정)", a.recovered.total());
    }
    if let Some(first) = a.usage.first_ts.and_then(|t| chrono::DateTime::from_timestamp(t, 0)) {
        let d = first.with_timezone(&chrono::Local).format("%Y-%m-%d");
        ui.label(RichText::new(format!("가장 오래된 기록: {d}")).size(10.5).color(MUTED));
    }
}

fn footer(ui: &mut Ui, list: &[AgentReport]) {
    let (mut today, mut all) = (Tokens::default(), Tokens::default());
    for a in list {
        today += a.usage.today;
        all += a.lifetime();
    }
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.label(RichText::new("합계").size(11.5).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(10.0);
            let text =
                format!("오늘 {}  ·  누적 {}", format::tokens(today.total()), format::tokens(all.total()));
            ui.label(RichText::new(text).size(12.0).strong());
        });
    });
}
