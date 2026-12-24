//! 스프링으로 움직이는 값. 목표에 닿으면 멈추고 화면도 더 그리지 않는다.

use eframe::egui::{Context, Id};

#[derive(Clone, Copy, Default)]
struct Spring {
    pos: f32,
    vel: f32,
}

/// 움직임의 빠르기. 모두 목표를 넘지 않고 부드럽게 멈춘다.
#[derive(Clone, Copy)]
pub struct Feel {
    stiffness: f32,
}

/// 마우스에 대한 반응(약 0.2초)
pub const QUICK: Feel = Feel { stiffness: 620.0 };
/// 펼치기와 등장(약 0.4초)
pub const SMOOTH: Feel = Feel { stiffness: 240.0 };
/// 게이지가 차오르는 속도(약 0.7초)
pub const GENTLE: Feel = Feel { stiffness: 80.0 };

/// 운영체제에서 애니메이션을 껐다면 바로 목표값으로 바뀐다.
pub fn enabled(ctx: &Context) -> bool {
    ctx.global_style().animation_time > 0.0
}

/// `target`을 향해 움직이는 현재 값. 처음 불리면 `from`에서 시작한다.
pub fn spring(ctx: &Context, id: Id, from: f32, target: f32, feel: Feel) -> f32 {
    if !enabled(ctx) {
        return target;
    }
    let dt = ctx.input(|i| i.stable_dt).min(1.0 / 30.0);
    let mut s = ctx.data(|d| d.get_temp(id)).unwrap_or(Spring { pos: from, vel: 0.0 });
    // 프레임이 느려도 튀지 않도록 잘게 나누어 계산한다.
    const STEPS: usize = 4;
    let h = dt / STEPS as f32;
    for _ in 0..STEPS {
        let friction = 2.0 * feel.stiffness.sqrt();
        s.vel += ((target - s.pos) * feel.stiffness - s.vel * friction) * h;
        s.pos += s.vel * h;
    }
    // 값의 크기에 맞춘 허용 오차: 0~1 비율과 픽셀 단위 모두에 쓴다.
    let close = 0.0015 * target.abs().max(from.abs()).max(1.0);
    if (target - s.pos).abs() < close && s.vel.abs() < close * 20.0 {
        s = Spring { pos: target, vel: 0.0 };
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, s));
    s.pos
}

/// 다음에 부를 때 `from`에서 다시 시작하게 한다.
pub fn reset(ctx: &Context, id: Id) {
    ctx.data_mut(|d| d.remove_temp::<Spring>(id));
}

/// 바뀐 숫자를 이전 값에서 새 값까지 굴린다. 처음 나타날 때는 바로 보여준다.
pub fn count(ctx: &Context, id: Id, value: u64) -> u64 {
    let (mut from, mut to, mut turn) = ctx.data(|d| d.get_temp(id)).unwrap_or((value, value, 0u32));
    let at = |from: u64, to: u64, t: f32| {
        if t >= 1.0 { to } else { (from as f64 + (to as f64 - from as f64) * t as f64) as u64 }
    };
    let progress = |turn: u32| {
        if turn == 0 { 1.0 } else { spring(ctx, id.with(turn), 0.0, 1.0, SMOOTH).clamp(0.0, 1.0) }
    };
    if value != to {
        (from, to, turn) = (at(from, to, progress(turn)), value, turn + 1);
    }
    ctx.data_mut(|d| d.insert_temp(id, (from, to, turn)));
    at(from, to, progress(turn))
}
