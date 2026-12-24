//! 유리 효과를 GPU로 그린다. 화면을 만드는 동안 유리 조각을 모아 두었다가 한 번에 넘긴다.

use eframe::egui::{Color32, Rect, Shape, Vec2};
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor};
use eframe::wgpu;

const MAX_ITEMS: usize = 64; // glass.wgsl의 배열 길이와 같아야 한다
const HEADER_FLOATS: usize = 16;
const ITEM_FLOATS: usize = 16;

#[derive(Clone, Copy, Default)]
enum Kind {
    #[default]
    Card,
    Pill,
    Bar,
    Ring,
}

#[derive(Clone, Copy)]
struct Item {
    kind: Kind,
    rect: Rect,
    color: Color32,
    alpha: f32,
    radius: f32,
    value: f32,
    hover: f32,
    clip: (f32, f32),
}

/// 한 프레임에 그릴 유리 조각들
pub struct Scene {
    items: Vec<Item>,
    /// 지금 추가하는 조각에 적용할 불투명도와 이동
    pub alpha: f32,
    pub offset: Vec2,
    /// 보이는 세로 범위. 스크롤로 가려진 조각이 밖에 그려지지 않게 한다.
    pub clip: (f32, f32),
    /// 펼치는 중인 영역이 앞으로 더 늘어날 높이. 접는 중이면 음수
    pub growing: f32,
}

impl Default for Scene {
    fn default() -> Self {
        Scene { items: Vec::new(), alpha: 1.0, offset: Vec2::ZERO, clip: (0.0, 1e6), growing: 0.0 }
    }
}

impl Scene {
    fn push(&mut self, kind: Kind, rect: Rect, color: Color32, radius: f32, value: f32) -> usize {
        self.items.push(Item {
            kind,
            rect: rect.translate(self.offset),
            color,
            alpha: self.alpha,
            radius,
            value,
            hover: 0.0,
            clip: self.clip,
        });
        self.items.len() - 1
    }

    /// 카드는 내용보다 먼저 그려야 하지만 크기는 나중에 정해지므로 자리를 먼저 잡는다.
    pub fn reserve_card(&mut self) -> usize {
        self.push(Kind::Card, Rect::NOTHING, Color32::BLACK, 12.0, 0.0)
    }

    pub fn set_card(&mut self, index: usize, rect: Rect, hover: f32) {
        let item = &mut self.items[index];
        item.rect = rect.translate(self.offset);
        item.hover = hover;
    }

    /// `fill`은 안쪽을 색으로 얼마나 채울지(0~1)
    pub fn pill(&mut self, rect: Rect, color: Color32, fill: f32, alpha: f32) {
        let i = self.push(Kind::Pill, rect, color, rect.size().min_elem() / 2.0, fill);
        self.items[i].alpha *= alpha;
    }

    /// `ticks`가 참이면 4등분 눈금을 새긴다.
    pub fn bar(&mut self, rect: Rect, color: Color32, value: f32, ticks: bool) {
        self.push(Kind::Bar, rect, color, ticks as u8 as f32, value);
    }

    /// 도넛. 큰 것에만 4등분 눈금을 새긴다.
    pub fn ring(&mut self, rect: Rect, color: Color32, value: f32) {
        let big = rect.width() > 40.0;
        let i = self.push(Kind::Ring, rect, color, if big { 2.5 } else { 1.5 }, value);
        self.items[i].hover = big as u8 as f32;
    }

    pub fn into_shape(self, screen: Rect, look: Look) -> Shape {
        Shape::Callback(egui_wgpu::Callback::new_paint_callback(screen, Frame { items: self.items, look }))
    }
}

/// 창 전체에 적용되는 값
#[derive(Clone, Copy)]
pub struct Look {
    pub size: Vec2,
    pub body: Rect,
    pub radius: f32,
    pub pointer: Vec2,
    pub pointer_glow: f32,
    pub opacity: f32,
    /// 0이면 다크, 1이면 라이트
    pub light: f32,
}

struct Frame {
    items: Vec<Item>,
    look: Look,
}

impl Frame {
    fn bytes(&self, scale: f32, srgb: bool) -> Vec<u8> {
        let l = &self.look;
        let count = self.items.len().min(MAX_ITEMS);
        let mut f: Vec<f32> = Vec::with_capacity(HEADER_FLOATS + count * ITEM_FLOATS);
        f.extend([l.size.x, l.size.y, scale, l.light, l.pointer.x, l.pointer.y, l.pointer_glow, l.opacity]);
        let (c, h) = (l.body.center(), l.body.size() / 2.0);
        f.extend([c.x, c.y, h.x, h.y, count as f32, srgb as u8 as f32, l.radius, 0.0]);
        for i in &self.items[..count] {
            let (c, h) = (i.rect.center(), i.rect.size() / 2.0);
            // 크기가 정해지지 않은 조각은 그리지 않는다.
            let alpha = if i.rect.is_positive() { i.alpha } else { 0.0 };
            let (c, h) = if i.rect.is_positive() { (c, h) } else { (Default::default(), Vec2::ZERO) };
            let rgb = [i.color.r(), i.color.g(), i.color.b()].map(|v| v as f32 / 255.0);
            f.extend([c.x, c.y, h.x, h.y, rgb[0], rgb[1], rgb[2], alpha]);
            f.extend([i.radius, i.kind as u8 as f32, i.value, i.hover, i.clip.0, i.clip.1, 0.0, 0.0]);
        }
        f.iter().flat_map(|v| v.to_ne_bytes()).collect()
    }
}

struct Gpu {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    srgb: bool,
}

/// 셰이더를 준비한다. 프로그램을 시작할 때 한 번 부른다.
pub fn init(state: &egui_wgpu::RenderState) {
    let (device, format) = (&state.device, state.target_format);
    let shader = device.create_shader_module(wgpu::include_wgsl!("glass.wgsl"));
    let uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glass"),
        size: ((HEADER_FLOATS + MAX_ITEMS * ITEM_FLOATS) * 4) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("glass"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("glass"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
    });
    let gpu = Gpu { pipeline, uniform, bind, srgb: format.is_srgb() };
    state.renderer.write().callback_resources.insert(gpu);
}

impl CallbackTrait for Frame {
    fn prepare(
        &self,
        _: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(gpu) = resources.get::<Gpu>() {
            queue.write_buffer(&gpu.uniform, 0, &self.bytes(screen.pixels_per_point, gpu.srgb));
        }
        Vec::new()
    }

    fn paint(
        &self,
        _: eframe::egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        if let Some(gpu) = resources.get::<Gpu>() {
            pass.set_pipeline(&gpu.pipeline);
            pass.set_bind_group(0, &gpu.bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
