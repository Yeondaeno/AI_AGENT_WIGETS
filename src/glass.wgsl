// 리퀴드 글래스. 창 전체를 한 번에 그리고, 글자와 아이콘은 egui가 그 위에 그린다.
// 좌표와 길이는 모두 논리 픽셀(포인트) 단위다.

struct Item {
    rect: vec4f,  // 중심 xy, 반너비 xy
    color: vec4f, // rgb, 불투명도
    param: vec4f, // 모서리 반지름, 종류, 값(0~1), 강조(0~1)
    clip: vec4f,  // 보이는 세로 범위 (위, 아래)
}

struct Scene {
    size: vec2f,
    scale: f32,
    light: f32,
    pointer: vec2f,
    pointer_glow: f32,
    opacity: f32,
    body: vec4f,
    count: f32,
    srgb: f32,
    body_radius: f32,
    pad: f32,
    items: array<Item, 64>,
}

@group(0) @binding(0) var<uniform> u: Scene;

const CARD = 0.0;
const PILL = 1.0;
const BAR = 2.0;
const RING = 3.0;
const LIGHT = vec2f(-0.55, -0.835); // 빛이 오는 방향
const LIGHT_COLOR = vec3f(0.80, 0.88, 1.0);
const TAU = 6.2831853;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}

// 모서리가 부드럽게 이어지는 둥근 사각형까지의 거리
fn box_distance(p: vec2f, half: vec2f, r: f32) -> f32 {
    let q = abs(p) - half + r;
    let c = max(q, vec2f(0.0));
    let corner = pow(c.x * c.x * c.x + c.y * c.y * c.y, 1.0 / 3.0);
    return min(max(q.x, q.y), 0.0) + corner - r;
}

fn box_normal(p: vec2f, half: vec2f, r: f32) -> vec2f {
    let e = vec2f(0.5, 0.0);
    let n = vec2f(
        box_distance(p + e.xy, half, r) - box_distance(p - e.xy, half, r),
        box_distance(p + e.yx, half, r) - box_distance(p - e.yx, half, r),
    );
    return n / max(length(n), 0.0001);
}

fn cover(d: f32) -> f32 {
    return clamp(0.5 - d * u.scale, 0.0, 1.0);
}

// 마우스 가까이에서 유리가 조금 밝아진다.
fn near_pointer(p: vec2f) -> f32 {
    let d = p - u.pointer;
    return exp(-dot(d, d) / 7000.0) * u.pointer_glow;
}

// 빛을 더한다. 밝은 테마에서는 흰색에 가까워진다.
fn shine(c: vec3f, amount: f32) -> vec3f {
    return mix(c + LIGHT_COLOR * amount, mix(c, vec3f(1.0), clamp(amount * 1.3, 0.0, 1.0)), u.light);
}

// 밝은 테마의 윤곽선. 흰 유리끼리도 구분되도록 가장자리만 옅게 어둡다.
fn outline(c: vec3f, d: f32, amount: f32) -> vec3f {
    return c * (1.0 - u.light * amount * exp(min(d, 0.0) / 0.7));
}

// 유리판 뒤의 면. 비스듬한 빛 한 줄이 가장자리에서 휘어 보인다.
fn backdrop(p: vec2f) -> vec3f {
    let y = clamp(p.y / u.size.y, 0.0, 1.0);
    let dark = mix(vec3f(0.098, 0.115, 0.158), vec3f(0.052, 0.062, 0.092), y);
    let light = mix(vec3f(0.940, 0.950, 0.968), vec3f(0.885, 0.902, 0.930), y);
    let band = pow(0.5 + 0.5 * sin(dot(p, vec2f(0.0125, 0.0105)) - 0.9), 6.0) * (1.0 - 0.6 * y);
    return shine(mix(dark, light, u.light), band * mix(0.13, 0.55, u.light) + 0.05 * near_pointer(p));
}

// 유리 가장자리의 반사광: 빛을 받는 쪽과 그 반대쪽이 밝다.
fn rim(d: f32, n: vec2f, width: f32) -> f32 {
    let band = exp(min(d, 0.0) / width);
    let facing = max(dot(n, LIGHT), 0.0);
    let away = max(dot(n, -LIGHT), 0.0);
    return band * (0.10 + 0.75 * facing * facing + 0.38 * away * away * away);
}

fn glass_card(under: vec3f, p: vec2f, it: Item) -> vec3f {
    let q = p - it.rect.xy;
    let half = it.rect.zw;
    let r = it.param.x;
    let hover = it.param.w;
    let d = box_distance(q, half, r);
    let a = cover(d) * it.color.a;
    // 밝은 테마에서만 카드 아래에 옅은 그림자를 둔다.
    let shade = box_distance(q - vec2f(0.0, 1.5), half, r);
    let c = under * (1.0 - 0.07 * u.light * exp(-max(shade, 0.0) / 3.0) * it.color.a);
    if (a <= 0.0) { return c; }

    // 두꺼운 가장자리가 뒤쪽 빛을 휘게 한다.
    let n = box_normal(q, half, r);
    let edge = 1.0 - clamp(-d / 14.0, 0.0, 1.0);
    var g = backdrop(p - n * edge * edge * 60.0) * mix(0.9, 1.0, u.light);
    g = outline(shine(g, mix(0.050 + 0.022 * hover, 0.42 + 0.16 * hover, u.light)), d, 0.16);
    g = shine(g, (1.0 - 0.7 * u.light) * (rim(d, n, 0.8) * (0.72 + 0.7 * near_pointer(p)) + rim(d, n, 6.0) * 0.10));
    return mix(c, g, a);
}

fn pill(under: vec3f, p: vec2f, it: Item) -> vec3f {
    let q = p - it.rect.xy;
    let d = box_distance(q, it.rect.zw, it.param.x);
    let n = box_normal(q, it.rect.zw, it.param.x);
    let a = cover(d) * it.color.a;
    let c = mix(under, it.color.rgb, a * it.param.z);
    return mix(under, shine(outline(c, d, 0.12), rim(d, n, 0.8) * mix(0.5, 0.15, u.light)), a);
}

// 게이지의 빈 부분
fn trough(under: vec3f, a: f32) -> vec3f {
    let light = under * vec3f(0.850, 0.868, 0.895);
    return mix(under, mix(under * 0.45 + LIGHT_COLOR * 0.045, light, u.light), a);
}

// 4등분 눈금. 채워진 곳은 어둡게, 빈 곳은 밝게 새긴다.
fn tick(c: vec3f, on: f32, filled: f32) -> vec3f {
    let empty = mix(c + LIGHT_COLOR * 0.20, c * 0.78, u.light);
    return mix(c, mix(empty, c * mix(0.55, 0.70, u.light), filled), on);
}

fn bar(under: vec3f, p: vec2f, it: Item) -> vec3f {
    let q = p - it.rect.xy;
    let half = it.rect.zw;
    let inside = cover(box_distance(q, half, half.y)) * it.color.a;
    var c = trough(under, inside);
    var filled = 0.0;
    if (it.param.z > 0.0) {
        let w = max(half.x * it.param.z, half.y);
        filled = cover(box_distance(q + vec2f(half.x - w, 0.0), vec2f(w, half.y), half.y)) * it.color.a;
        let light = 1.08 - 0.12 * (q.y / half.y);
        c = mix(c, it.color.rgb * light, filled);
    }
    let quarter = half.x * 0.5;
    let away = min(abs(q.x), abs(abs(q.x) - quarter));
    return tick(c, it.param.x * clamp(1.0 - away * u.scale / max(u.scale * 0.5, 0.75), 0.0, 1.0) * inside, filled);
}

fn ring(under: vec3f, p: vec2f, it: Item) -> vec3f {
    let q = p - it.rect.xy;
    let thick = it.param.x;
    let radius = it.rect.z - thick;
    let r = length(q);
    let d = abs(r - radius) - thick;
    let inside = cover(d) * it.color.a;
    var c = trough(under, inside);
    let value = it.param.z;
    var filled = 0.0;
    if (value > 0.0) {
        let turn = fract(atan2(q.x, -q.y) / TAU + 1.0);
        var f = d;
        if (value < 0.999 && turn > value) {
            let end = value * TAU;
            let tip = vec2f(sin(end), -cos(end)) * radius;
            f = min(distance(q, tip), distance(q, vec2f(0.0, -radius))) - thick;
        }
        filled = cover(f) * it.color.a;
        c = mix(c, it.color.rgb * (1.04 - 0.08 * q.y / it.rect.z), filled);
    }
    // 시작점(위쪽)을 뺀 세 곳에 새긴다.
    let away = min(abs(q.x) + step(q.y, 0.0) * 1e3, abs(q.y));
    return tick(c, it.param.w * clamp(1.0 - away * u.scale / max(u.scale * 0.5, 0.75), 0.0, 1.0) * inside, filled);
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = pos.xy / u.scale;
    let bq = p - u.body.xy;
    let bd = box_distance(bq, u.body.zw, u.body_radius);
    let body = cover(bd);
    if (body <= 0.0) { return vec4f(0.0); }

    let bn = box_normal(bq, u.body.zw, u.body_radius);
    let edge = 1.0 - clamp(-bd / 20.0, 0.0, 1.0);
    var c = backdrop(p - bn * edge * edge * 50.0);
    // 반쯤 걸친 바깥 픽셀이 안쪽보다 밝으면 둥근 모서리에 흰 점이 생긴다. 밝기를 안쪽 픽셀에 맞춘다.
    let inner = min(bd, -0.5 / u.scale);
    c = outline(c, inner, 0.22);
    c = shine(c, (1.0 - 0.6 * u.light) * (rim(inner, bn, 0.9) * (0.85 + 0.6 * near_pointer(p)) + rim(inner, bn, 9.0) * 0.12));
    // 테두리는 덜 비쳐서 창의 윤곽이 어떤 배경에서도 보인다.
    var alpha = mix(u.opacity, 1.0, exp(min(bd, 0.0) / 1.5) * 0.8);

    for (var i = 0u; i < u32(u.count); i++) {
        var it = u.items[i];
        let far = abs(p - it.rect.xy) - it.rect.zw;
        if (max(far.x, far.y) > 40.0 || p.y < it.clip.x || p.y > it.clip.y || it.color.a <= 0.0) { continue; }
        // 접히는 중인 영역의 끝은 서서히 흐려진다.
        it.color.a *= clamp((it.clip.y - p.y) / 12.0, 0.0, 1.0);
        let kind = it.param.y;
        if (kind == CARD) {
            let a = cover(box_distance(p - it.rect.xy, it.rect.zw, it.param.x)) * it.color.a;
            alpha = mix(alpha, 1.0 - (1.0 - alpha) * 0.5, a);
            c = glass_card(c, p, it);
        } else if (kind == PILL) {
            c = pill(c, p, it);
        } else if (kind == BAR) {
            c = bar(c, p, it);
        } else {
            c = ring(c, p, it);
        }
    }

    // 띠 모양 계단이 보이지 않도록 아주 약한 잡티를 섞는다.
    c += (fract(sin(dot(pos.xy, vec2f(12.9898, 78.233))) * 43758.547) - 0.5) / 255.0;
    c = clamp(c, vec3f(0.0), vec3f(1.0));
    if (u.srgb > 0.5) { c = pow(c, vec3f(2.2)); }
    return vec4f(c * alpha, alpha) * body;
}
