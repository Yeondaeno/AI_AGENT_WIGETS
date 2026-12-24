//! 버튼 아이콘과 에이전트 로고.

use ai_usage::model::Source;
use eframe::egui::{
    Color32, ColorImage, Context, IconData, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextureFilter, TextureHandle, TextureOptions, Ui, Vec2, emath::Rot2, pos2, vec2,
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
    /// 링과 숫자만 보기
    Shrink,
    Expand,
    Check,
    Clock,
    Calendar,
    Sun,
    Bars,
}

/// `size`는 아이콘의 가로세로 길이.
pub fn paint(p: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    let u = size / 12.0; // 아래 좌표는 -6..6 기준
    let at = |x: f32, y: f32| center + vec2(x, y) * u;
    let s = Stroke::new(1.3, color);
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
                p.circle_filled(at(knob, y), 2.2 * u, color);
            }
        }
        Icon::Check => {
            p.line(vec![at(-4.6, 0.4), at(-1.4, 3.6), at(4.6, -3.4)], s);
        }
        Icon::Pin => pin(p, center, size, 1.0, color),
        Icon::Refresh => refresh(p, center, size, 0.0, color),
        Icon::Donut => {
            p.circle_stroke(center, 5.2 * u, s);
            p.circle_stroke(center, 2.2 * u, s);
        }
        Icon::List => {
            for y in [-4.0, 0.0, 4.0] {
                line(at(-5.5, y), at(-4.6, y));
                line(at(-2.0, y), at(5.5, y));
            }
        }
        // 안쪽으로 모이거나 바깥으로 벌어지는 두 모서리
        Icon::Shrink | Icon::Expand => {
            let (corner, end) = if matches!(icon, Icon::Shrink) { (1.4, 5.0) } else { (5.0, 1.4) };
            for k in [1.0, -1.0] {
                p.line(vec![at(k * corner, k * end), at(k * corner, k * corner), at(k * end, k * corner)], s);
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
            p.circle_stroke(center, 2.4 * u, s);
            for i in 0..8 {
                let turn = i as f32 / 8.0;
                line(on_circle(center, 4.3 * u, turn), on_circle(center, 6.0 * u, turn));
            }
        }
        Icon::Bars => {
            for (x, top) in [(-4.0, 1.0), (0.0, -2.0), (4.0, -5.0)] {
                line(at(x, top), at(x, 5.0));
            }
        }
    }
}

/// 압정. 꽂으면(1) 똑바로 서고 빼면(0) 기울어진다.
pub fn pin(p: &Painter, center: Pos2, size: f32, upright: f32, color: Color32) {
    let u = size / 12.0;
    let lean = Rot2::from_angle((1.0 - upright) * 0.7);
    let at = |x: f32, y: f32| center + lean * vec2(x, y) * u;
    let s = Stroke::new(1.3, color);
    let head = [(-2.6, -5.5), (2.6, -5.5), (2.0, -0.6), (4.2, 1.8), (-4.2, 1.8), (-2.0, -0.6), (-2.6, -5.5)];
    p.line(head.map(|(x, y)| at(x, y)).to_vec(), s);
    p.line_segment([at(0.0, 1.8), at(0.0, 6.0)], s);
}

/// 새로고침 아이콘. `turn`바퀴만큼 돌려서 그린다.
pub fn refresh(p: &Painter, center: Pos2, size: f32, turn: f32, color: Color32) {
    let u = size / 12.0;
    let s = Stroke::new(1.3, color);
    arc(p, center, 5.0 * u, turn - 0.055, 0.78, s);
    let tip = on_circle(center, 5.0 * u, turn + 0.725);
    let spin = Rot2::from_angle(turn * TAU);
    for end in [vec2(-3.8, -1.6), vec2(-2.0, 3.6)] {
        p.line_segment([tip, tip + spin * end * u], s);
    }
}

/// 글자와 나란히 놓는 작은 아이콘
pub fn small(ui: &mut Ui, icon: Icon, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(14.0, 16.0), Sense::hover());
    paint(ui.painter(), r.left_center() + vec2(6.0, 0.0), 12.0, icon, color);
}

/// 에이전트 로고를 준비한다. 프로그램을 시작할 때 한 번 부른다.
pub fn load_logos(ctx: &Context) {
    let claude = include_bytes!("../assets/logos/claude.png").as_slice();
    let files = [
        (Source::ClaudeCode, claude),
        (Source::Cowork, claude),
        (Source::Codex, include_bytes!("../assets/logos/chatgpt.png")),
        (Source::Gemini, include_bytes!("../assets/logos/gemini.png")),
        (Source::OpenCode, include_bytes!("../assets/logos/opencode.png")),
    ];
    for (source, bytes) in files {
        let logo = texture(ctx, source.id(), &crate::platform::png(bytes));
        ctx.data_mut(|d| d.insert_temp(logo_id(source), logo));
    }
}

fn logo_id(source: Source) -> Id {
    Id::unique(("logo", source.id()))
}

/// 작게 줄여도 깨지지 않는 그림
pub fn texture(ctx: &Context, name: &str, icon: &IconData) -> TextureHandle {
    let size = [icon.width as usize, icon.height as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
    let smooth = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..Default::default() };
    ctx.load_texture(name, image, smooth)
}

/// 에이전트 로고
pub fn logo(p: &Painter, source: Source, rect: Rect, alpha: f32) {
    if let Some(t) = p.ctx().data(|d| d.get_temp::<TextureHandle>(logo_id(source))) {
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        // 한 가지 색으로 된 로고는 테마에 맞춰 칠한다.
        let tint = match source {
            Source::Codex | Source::OpenCode => crate::theme::of(p.ctx()).text,
            _ => Color32::WHITE,
        };
        p.image(t.id(), rect, whole, tint.gamma_multiply(alpha));
    }
}

/// 이름 앞에 놓는 로고
pub fn agent(ui: &mut Ui, source: Source) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
    logo(ui.painter(), source, r.shrink(1.0), 1.0);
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
