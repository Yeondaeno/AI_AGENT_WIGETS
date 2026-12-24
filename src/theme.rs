//! 라이트와 다크 테마의 색. 테마를 바꾸면 두 색 사이를 부드럽게 지나간다.

use crate::motion::{SMOOTH, spring};
use crate::platform;
use ai_usage::config::Theme;
use eframe::egui::{self, Color32, Context, CornerRadius, Id, Stroke, ThemePreference, Ui, vec2};

#[derive(Clone, Copy)]
pub struct Palette {
    pub text: Color32,
    pub muted: Color32,
    pub line: Color32,
    /// 강조색. 남은 사용량과 켜진 스위치에만 쓴다.
    pub accent: Color32,
    pub amber: Color32,
    pub red: Color32,
    /// 주의가 필요한 글. 게이지의 노란색은 밝은 배경에서 읽기 어려워 따로 둔다.
    pub warning: Color32,
    /// 선택한 항목을 받치는 판
    pub thumb: Color32,
    popup: Color32,
}

const DARK: Palette = Palette {
    text: Color32::from_rgb(238, 240, 245),
    muted: Color32::from_rgb(170, 177, 193),
    line: Color32::from_rgba_premultiplied(20, 21, 23, 20),
    accent: Color32::from_rgb(72, 201, 160),
    amber: Color32::from_rgb(232, 178, 92),
    red: Color32::from_rgb(232, 104, 104),
    warning: Color32::from_rgb(232, 178, 92),
    thumb: Color32::from_rgb(68, 76, 94),
    popup: Color32::from_rgb(26, 30, 40),
};

const LIGHT: Palette = Palette {
    text: Color32::from_rgb(20, 26, 38),
    muted: Color32::from_rgb(68, 77, 95),
    line: Color32::from_rgba_premultiplied(2, 3, 4, 24),
    accent: Color32::from_rgb(10, 122, 92),
    amber: Color32::from_rgb(178, 104, 6),
    red: Color32::from_rgb(200, 44, 52),
    warning: Color32::from_rgb(120, 72, 4),
    thumb: Color32::WHITE,
    popup: Color32::from_rgb(252, 253, 255),
};

impl Palette {
    fn mix(self, to: Palette, t: f32) -> Palette {
        let m = |a: Color32, b: Color32| a.lerp_to_gamma(b, t);
        Palette {
            text: m(self.text, to.text),
            muted: m(self.muted, to.muted),
            line: m(self.line, to.line),
            accent: m(self.accent, to.accent),
            amber: m(self.amber, to.amber),
            red: m(self.red, to.red),
            warning: m(self.warning, to.warning),
            thumb: m(self.thumb, to.thumb),
            popup: m(self.popup, to.popup),
        }
    }
}

/// 지금 화면에 쓸 색
pub fn colors(ui: &Ui) -> Palette {
    of(ui.ctx())
}

pub fn of(ctx: &Context) -> Palette {
    ctx.data(|d| d.get_temp(Id::NULL)).unwrap_or(DARK)
}

/// 프레임마다 한 번 불러 색을 정한다. 밝은 정도(0 = 다크, 1 = 라이트)를 돌려준다.
pub fn update(ctx: &Context, theme: Theme) -> f32 {
    ctx.set_theme(match theme {
        Theme::System => ThemePreference::System,
        Theme::Light => ThemePreference::Light,
        Theme::Dark => ThemePreference::Dark,
    });
    let target = if ctx.theme() == egui::Theme::Light { 1.0 } else { 0.0 };
    let t = spring(ctx, Id::unique("theme"), target, target, SMOOTH).clamp(0.0, 1.0);
    let applied = Id::unique("theme-applied");
    if ctx.data(|d| d.get_temp::<f32>(applied)) != Some(t) {
        let palette = DARK.mix(LIGHT, t);
        ctx.data_mut(|d| {
            d.insert_temp(applied, t);
            d.insert_temp(Id::NULL, palette);
        });
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            ctx.style_mut_of(theme, |s| style(s, palette));
        }
    }
    t
}

/// egui가 직접 그리는 버튼과 말풍선의 모양
fn style(s: &mut egui::Style, c: Palette) {
    s.interaction.selectable_labels = false; // 글자 위를 잡고도 창을 옮길 수 있게
    s.spacing.item_spacing = vec2(8.0, 8.0);
    s.spacing.interact_size.y = 20.0;
    s.animation_time = if platform::animations_enabled() { 0.18 } else { 0.0 };
    let shade = |a: f32| c.text.gamma_multiply(a);
    let v = &mut s.visuals;
    v.override_text_color = Some(c.text);
    v.window_fill = c.popup;
    v.window_stroke = Stroke::new(1.0, shade(0.12));
    v.menu_corner_radius = CornerRadius::same(8);
    v.selection.bg_fill = c.accent;
    let w = &mut v.widgets;
    let states = [(&mut w.inactive, 0.08, 0.10), (&mut w.hovered, 0.14, 0.16), (&mut w.active, 0.11, 0.16)];
    for (state, fill, edge) in states {
        state.bg_fill = shade(fill);
        state.weak_bg_fill = shade(fill);
        state.bg_stroke = Stroke::new(1.0, shade(edge));
        state.fg_stroke = Stroke::new(1.5, c.text);
        state.corner_radius = CornerRadius::same(8);
    }
}
