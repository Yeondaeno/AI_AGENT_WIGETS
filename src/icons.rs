//! 아이콘과 도넛 그래프. 글꼴에 따라 특수문자가 빠질 수 있어 모두 직접 그린다.

use ai_usage::model::Source;
use eframe::egui::{
    Color32, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, emath::Rot2, vec2,
};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
pub enum Icon {
    Close,
    Minimize,
    Settings,
    Pin,
    Refresh,
    /// 도넛으로 작게 보기
    Donut,
    /// 목록으로 크게 보기
    List,
    Clock,
    Calendar,
    Sun,
    Bars,
}

/// `size`는 아이콘의 가로세로 길이.
pub fn paint(p: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    let u = size / 12.0; // 아래 좌표는 -6..6 기준
    let at = |x: f32, y: f32| center + vec2(x, y) * u;
    let s = Stroke::new((1.4 * u).max(1.0), color);
    let line = |a: Pos2, b: Pos2| {
        p.line_segment([a, b], s);
    };
    match icon {
        Icon::Close => {
            line(at(-4.0, -4.0), at(4.0, 4.0));
            line(at(-4.0, 4.0), at(4.0, -4.0));
        }
        Icon::Minimize => line(at(-4.5, 0.0), at(4.5, 0.0)),
        Icon::Settings => {
            for (y, knob) in [(-3.5, 2.0), (3.5, -2.0)] {
                line(at(-5.5, y), at(5.5, y));
                p.circle_filled(at(knob, y), 2.6 * u, color);
            }
        }
        Icon::Pin => {
            p.circle_filled(at(0.0, -3.0), 3.4 * u, color);
            line(at(0.0, 0.0), at(0.0, 6.0));
        }
        Icon::Refresh => refresh(p, center, size, 0.0, color),
        Icon::Donut => {
            p.circle_stroke(center, 4.4 * u, Stroke::new(2.6 * u, color.gamma_multiply(0.4)));
            arc(p, center, 4.4 * u, -0.25, 0.65, Stroke::new(2.6 * u, color));
        }
        Icon::List => {
            for y in [-4.0, 0.0, 4.0] {
                p.circle_filled(at(-4.8, y), 1.1 * u, color);
                line(at(-2.0, y), at(5.5, y));
            }
        }
        Icon::Clock => {
            p.circle_stroke(center, 5.2 * u, s);
            line(at(0.0, 0.0), at(0.0, -3.2));
            line(at(0.0, 0.0), at(2.4, 1.2));
        }
        Icon::Calendar => {
            p.rect_stroke(Rect::from_min_max(at(-5.0, -4.0), at(5.0, 5.4)), 1.5 * u, s, StrokeKind::Middle);
            line(at(-5.0, -0.8), at(5.0, -0.8));
            line(at(-2.4, -5.8), at(-2.4, -3.2));
            line(at(2.4, -5.8), at(2.4, -3.2));
        }
        Icon::Sun => {
            p.circle_filled(center, 2.6 * u, color);
            for i in 0..8 {
                let turn = i as f32 / 8.0;
                line(on_circle(center, 4.3 * u, turn), on_circle(center, 6.0 * u, turn));
            }
        }
        Icon::Bars => {
            for (x, top) in [(-4.0, 1.0), (0.0, -2.0), (4.0, -5.0)] {
                p.rect_filled(Rect::from_min_max(at(x - 1.4, top), at(x + 1.4, 5.5)), 0.6 * u, color);
            }
        }
    }
}

/// 새로고침 아이콘. `turn`바퀴만큼 돌려서 그린다.
pub fn refresh(p: &Painter, center: Pos2, size: f32, turn: f32, color: Color32) {
    let u = size / 12.0;
    let s = Stroke::new((1.4 * u).max(1.0), color);
    arc(p, center, 5.0 * u, turn - 0.055, 0.78, s);
    let tip = on_circle(center, 5.0 * u, turn + 0.725);
    let spin = Rot2::from_angle(turn * TAU);
    for end in [vec2(-3.8, -1.6), vec2(-2.0, 3.6)] {
        p.line_segment([tip, tip + spin * end * u], s);
    }
}

/// 글자와 나란히 놓는 작은 아이콘
pub fn small(ui: &mut Ui, icon: Icon, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    paint(ui.painter(), r.center(), 10.5, icon, color);
}

/// 에이전트를 구분하는 색
pub fn accent(s: Source) -> Color32 {
    match s {
        Source::ClaudeCode => Color32::from_rgb(217, 119, 87),
        Source::Cowork => Color32::from_rgb(232, 168, 124),
        Source::Codex => Color32::from_rgb(120, 200, 190),
        Source::Gemini => Color32::from_rgb(104, 151, 245),
        Source::OpenCode => Color32::from_rgb(178, 148, 240),
    }
}

/// 에이전트 아이콘. 각 회사의 공식 로고가 아니라 구분하기 쉽게 그린 그림이다.
pub fn agent(ui: &mut Ui, source: Source, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let (p, c, u) = (ui.painter(), r.center(), size / 18.0);
    let ink = Color32::from_rgb(27, 29, 35);
    let s = Stroke::new(1.7 * u, ink);
    let at = |x: f32, y: f32| c + vec2(x, y) * u;
    p.rect_filled(r, 5.0 * u, accent(source));
    match source {
        Source::ClaudeCode => {
            for i in 0..10 {
                let turn = i as f32 / 10.0;
                p.line_segment([on_circle(c, 1.2 * u, turn), on_circle(c, 6.0 * u, turn)], s);
            }
        }
        Source::Cowork => {
            let bag = Rect::from_min_max(at(-5.5, -2.5), at(5.5, 5.0));
            p.rect_stroke(bag, 1.5 * u, s, StrokeKind::Middle);
            p.line(vec![at(-2.3, -2.5), at(-2.3, -5.0), at(2.3, -5.0), at(2.3, -2.5)], s);
            p.line_segment([at(-5.5, 1.0), at(5.5, 1.0)], s);
        }
        Source::Codex => {
            // 말풍선 안의 깜빡이는 커서
            let bubble = Rect::from_min_max(at(-6.0, -5.6), at(6.0, 3.2));
            p.rect_stroke(bubble, 3.0 * u, s, StrokeKind::Middle);
            p.line(vec![at(-2.6, 3.2), at(-2.6, 6.2), at(0.8, 3.2)], s);
            p.line(vec![at(-3.0, -3.0), at(-1.0, -1.2), at(-3.0, 0.6)], s);
            p.line_segment([at(0.6, 0.6), at(3.2, 0.6)], s);
        }
        Source::Gemini => {
            for (w, h) in [(2.0, 6.6), (6.6, 2.0)] {
                let points = vec![at(0.0, -h), at(w, 0.0), at(0.0, h), at(-w, 0.0)];
                p.add(Shape::convex_polygon(points, ink, Stroke::NONE));
            }
        }
        Source::OpenCode => {
            p.line(vec![at(-3.0, -3.4), at(-6.2, 0.0), at(-3.0, 3.4)], s);
            p.line(vec![at(3.0, -3.4), at(6.2, 0.0), at(3.0, 3.4)], s);
            p.line_segment([at(1.3, -4.6), at(-1.3, 4.6)], s);
        }
    }
}

/// 각도는 한 바퀴를 1로 센다. 0은 3시 방향이고 시계 방향으로 커진다.
fn on_circle(center: Pos2, radius: f32, turn: f32) -> Pos2 {
    center + Vec2::angled(turn * TAU) * radius
}

fn arc(p: &Painter, center: Pos2, radius: f32, start: f32, length: f32, stroke: Stroke) {
    let steps = (length * 64.0).ceil().max(2.0) as usize;
    let points = (0..=steps).map(|i| on_circle(center, radius, start + length * i as f32 / steps as f32));
    p.line(points.collect(), stroke);
}
