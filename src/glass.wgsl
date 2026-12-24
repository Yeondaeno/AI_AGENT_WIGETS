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
    phase: f32,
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

fn blob(p: vec2f, c: vec2f, r: f32) -> f32 {
    let d = (p - c) / r;
    return exp(-dot(d, d));
}

// 유리 뒤에서 천천히 흐르는 빛
fn backdrop(p0: vec2f) -> vec3f {
    let t = u.phase;
    let s = u.size;
    let p = p0 + 16.0 * sin(p0.yx * 0.021 + vec2f(t * 0.7, t * 0.55 + 1.3));
    var c = mix(vec3f(0.095, 0.155, 0.285), vec3f(0.035, 0.06, 0.135), clamp(p0.y / s.y, 0.0, 1.0));
    c += vec3f(0.05, 0.50, 0.36) * blob(p, vec2f(s.x * (0.10 + 0.08 * sin(t * 0.43)), s.y * (0.30 + 0.09 * cos(t * 0.37))), 120.0);
    c += vec3f(0.02, 0.32, 0.78) * blob(p, vec2f(s.x * (0.95 + 0.08 * cos(t * 0.39)), s.y * (0.52 + 0.12 * sin(t * 0.31))), 135.0);
    c += vec3f(0.28, 0.16, 0.62) * blob(p, vec2f(s.x * (0.25 + 0.10 * cos(t * 0.29)), s.y * (0.98 + 0.05 * sin(t * 0.41))), 115.0);
    c += vec3f(0.10, 0.42, 0.60) * blob(p, vec2f(s.x * (0.72 + 0.10 * sin(t * 0.33)), s.y * 0.02), 90.0);
    // 물결에 모인 빛줄기
    let wave = sin(dot(p, vec2f(0.026, 0.034)) + 1.8 * sin(p.x * 0.017 - t * 0.5) + t * 0.6);
    c += vec3f(0.35, 0.62, 0.85) * pow(0.5 + 0.5 * wave, 10.0) * 0.16;
    let d = distance(p0, u.pointer);
    c += vec3f(0.22, 0.42, 0.62) * exp(-d * d / 5200.0) * u.pointer_glow * 0.55;
    return c;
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
    let shade = box_distance(q - vec2f(0.0, 5.0), half, r);
    var c = under * (1.0 - 0.34 * exp(-max(shade, 0.0) / 9.0) * (1.0 - a) * it.color.a);
    if (a <= 0.0) { return c; }

    // 두꺼운 가장자리가 뒤쪽 빛을 휘게 한다. 색마다 휘는 정도가 조금씩 다르다.
    let n = box_normal(q, half, r);
    let edge = 1.0 - clamp(-d / 15.0, 0.0, 1.0);
    let bend = n * edge * edge * 46.0;
    let seen = vec3f(backdrop(p - bend).r, backdrop(p - bend * 1.12).g, backdrop(p - bend * 1.25).b);
    var g = mix(seen * 1.12, vec3f(0.075, 0.11, 0.19), 0.50);
    g += it.color.rgb * 0.13 * blob(q, vec2f(-half.x + 18.0, -half.y + 14.0), 74.0);
    g += vec3f(0.75, 0.88, 1.0) * (0.040 + 0.022 * hover + 0.075 * exp(-(q.y + half.y) / 13.0));
    g += vec3f(0.85, 0.94, 1.0) * (rim(d, n, 1.3) * (0.85 + 0.4 * hover) + rim(d, n, 7.0) * 0.16);
    return mix(c, g, a);
}

fn pill(under: vec3f, p: vec2f, it: Item) -> vec3f {
    let q = p - it.rect.xy;
    let d = box_distance(q, it.rect.zw, it.param.x);
    let n = box_normal(q, it.rect.zw, it.param.x);
    let a = cover(d) * it.color.a;
    let lit = it.color.rgb * (1.0 + 0.35 * exp(-(q.y + it.rect.w) / 5.0));
    let c = mix(under, lit, a * it.param.z);
    return c + vec3f(0.85, 0.94, 1.0) * rim(d, n, 1.2) * a * 0.75;
}

// 색 있는 액체가 든 유리관. 끝으로 갈수록 진해진다.
fn liquid(base: vec3f, along: f32, across: f32) -> vec3f {
    let c = mix(base * 1.12 + 0.06, base * vec3f(0.62, 0.86, 1.04), along);
    return c + 0.34 * exp(-pow((across + 0.42) / 0.24, 2.0)) * vec3f(0.9, 1.0, 1.0);
}

fn bar(under: vec3f, p: vec2f, it: Item) -> vec3f {
    let q = p - it.rect.xy;
    let half = it.rect.zw;
    let d = box_distance(q, half, half.y);
    var c = mix(under, under * 0.42 + vec3f(0.01, 0.02, 0.04), cover(d) * it.color.a);
    c += vec3f(0.8, 0.9, 1.0) * 0.10 * cover(abs(d) - 0.4) * step(0.0, q.y) * it.color.a;
    if (it.param.z <= 0.0) { return c; }
    let w = max(half.x * it.param.z, half.y);
    let f = box_distance(q + vec2f(half.x - w, 0.0), vec2f(w, half.y), half.y);
    c += it.color.rgb * 0.30 * exp(-max(f, 0.0) / 4.5) * it.color.a * (1.0 - cover(f));
    let along = clamp((q.x + half.x) / (2.0 * w), 0.0, 1.0);
    return mix(c, liquid(it.color.rgb, along, q.y / half.y), cover(f) * it.color.a);
}

fn ring(under: vec3f, p: vec2f, it: Item) -> vec3f {
    let q = p - it.rect.xy;
    let thick = it.param.x;
    let radius = it.rect.z - thick;
    let r = length(q);
    let d = abs(r - radius) - thick;
    var c = mix(under, under * 0.42 + vec3f(0.01, 0.02, 0.04), cover(d) * it.color.a);
    let value = it.param.z;
    if (value <= 0.0) { return c; }
    let turn = fract(atan2(q.x, -q.y) / TAU + 1.0);
    var f = d;
    if (value < 0.999 && turn > value) {
        let end = value * TAU;
        let tip = vec2f(sin(end), -cos(end)) * radius;
        f = min(distance(q, tip), distance(q, vec2f(0.0, -radius))) - thick;
    }
    c += it.color.rgb * 0.34 * exp(-max(f, 0.0) / 5.0) * it.color.a * (1.0 - cover(f));
    // 시작점 바로 왼쪽은 둥근 끝부분이므로 시작 색을 쓴다.
    let along = select(turn / value, 0.0, turn > 0.5 + value * 0.5);
    let light = (radius - r) / thick * dot(normalize(q + 0.0001), -LIGHT);
    return mix(c, liquid(it.color.rgb, clamp(along, 0.0, 1.0), light), cover(f) * it.color.a);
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
    c += vec3f(0.85, 0.94, 1.0) * (rim(bd, bn, 1.3) * 0.9 + rim(bd, bn, 9.0) * 0.20);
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
