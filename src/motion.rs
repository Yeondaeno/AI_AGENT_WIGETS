//! 스프링으로 움직이는 값. 목표에 닿으면 멈추고 화면도 더 그리지 않는다.

use eframe::egui::{Context, Id};

#[derive(Clone, Copy, Default)]
struct Spring {
    pos: f32,
    vel: f32,
}

/// 움직임의 성격
#[derive(Clone, Copy)]
pub struct Feel {
    stiffness: f32,
    /// 1이면 튕기지 않고 멈춘다. 작을수록 출렁인다.
    damping: f32,
}

/// 높이처럼 넘치면 안 되는 값
pub const SMOOTH: Feel = Feel { stiffness: 260.0, damping: 1.0 };
/// 물방울처럼 살짝 출렁이는 값
pub const LIQUID: Feel = Feel { stiffness: 320.0, damping: 0.62 };
/// 천천히 차오르는 값
pub const GENTLE: Feel = Feel { stiffness: 70.0, damping: 0.95 };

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
        let friction = 2.0 * feel.damping * feel.stiffness.sqrt();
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
