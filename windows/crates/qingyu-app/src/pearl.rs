//! 珠, the glass ball: how it moves and how it is drawn. The numbers are those of the Mac app and the phone
//! keyboard (Pearl.swift, PearlLive.swift), so it feels the same everywhere.
use eframe::egui_wgpu::{self, wgpu, CallbackResources, CallbackTrait, RenderState, ScreenDescriptor};
use egui::{pos2, vec2, Color32, ColorImage, Id, Rect, TextureHandle, TextureOptions, Ui};
use std::{
    future::Future,
    pin::pin,
    sync::{atomic::{AtomicU8, Ordering}, Arc, OnceLock},
    task::{Context, Poll, Waker},
    time::Duration,
};

use crate::theme::Theme;

/// The same fields as `Stage` in pearl.wgsl.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Uniforms {
    res: [f32; 2],
    hero: [f32; 2],
    hero_r: f32,
    time: f32,
    flow: f32,
    press: f32,
    level: f32,
    low: f32,
    mid: f32,
    slow: f32,
    busy: f32,
    done: f32,
    px: f32,
    variant: f32,
    dark: f32,
    floor_on: f32,
    reach: f32,
    /// How much it shines, 0 at rest.
    glow: f32,
    corner: [f32; 2],
    spare: [f32; 2],
    /// Loudness, newest first, sixty a second.
    history: [f32; 180],
}

impl Uniforms {
    /// The part of `rect` where there is anything to see.
    fn drawn(&self, rect: Rect) -> Rect {
        if self.floor_on > 0.0 {
            return rect;
        }
        let (r, middle) = (self.hero_r, rect.min + egui::Vec2::from(self.hero));
        Rect::from_min_max(middle - vec2(2.2 * r, 1.35 * r + 8.0), middle + vec2(2.2 * r, 1.75 * r + 2.0)).intersect(rect)
    }

    fn bytes(&self) -> Vec<u8> {
        let head = [
            self.res[0], self.res[1], self.hero[0], self.hero[1], self.hero_r, self.time, self.flow, self.press,
            self.level, self.low, self.mid, self.slow, self.busy, self.done, self.px, self.variant,
            self.dark, self.floor_on, self.reach, self.glow, self.corner[0], self.corner[1], self.spare[0], self.spare[1],
        ];
        head.iter().chain(&self.history).flat_map(|v| v.to_le_bytes()).collect()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Voice {
    #[default]
    Quiet,
    Listening,
    Working,
}

#[derive(Clone, Copy, Debug)]
struct Spring {
    x: f32,
    v: f32,
    to: f32,
    w: f32,
    z: f32,
}

impl Spring {
    fn new(response: f32, damping: f32) -> Self {
        Self { x: 0.0, v: 0.0, to: 0.0, w: std::f32::consts::TAU / response, z: damping }
    }
    fn step(&mut self, dt: f32) {
        let h = dt / 4.0;
        for _ in 0..4 {
            self.v += (-self.w * self.w * (self.x - self.to) - 2.0 * self.z * self.w * self.v) * h;
            self.x += self.v * h;
        }
    }
}

/// What the ball looks like and where in its view it hangs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub radius: f32,
    /// Middle of the ball, from the top.
    pub y: f32,
    /// How far the waves run, 1 on the phone.
    pub reach: f32,
    pub colour: usize,
    pub dark: bool,
    pub ripples: bool,
}

#[derive(Clone, Debug)]
pub struct Motion {
    u: Uniforms,
    voice: Voice,
    clock: f32,
    press: Spring,
    busy: Spring,
    level: Spring,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            u: Uniforms {
                res: [400.0, 240.0], hero: [200.0, 100.0], hero_r: 50.0, time: 0.0, flow: 0.0, press: 0.0, level: 0.0, low: 0.0, mid: 0.0, slow: 0.0,
                busy: 0.0, done: 1.0, px: 1.0, variant: 0.0, dark: 0.0, floor_on: 1.0, reach: 1.0, glow: 0.0, corner: [0.0; 2], spare: [0.0; 2], history: [0.0; 180],
            },
            voice: Voice::Quiet,
            clock: 0.0,
            press: Spring::new(0.42, 0.62),
            busy: Spring::new(0.5, 0.95),
            level: Spring::new(0.16, 0.8),
        }
    }
}

impl Motion {
    pub fn set(&mut self, next: Voice) {
        // The words have arrived.
        if self.voice == Voice::Working && next == Voice::Quiet {
            self.u.done = 0.0;
        }
        self.voice = next;
        self.press.to = f32::from(next == Voice::Listening);
        self.busy.to = f32::from(next == Voice::Working);
    }

    pub fn is_lively(&self) -> bool {
        self.voice != Voice::Quiet || self.u.done < 1.0 || self.press.x.abs() + self.press.v.abs() + self.busy.x.abs() + self.u.low + self.u.slow > 0.02
    }

    pub fn step(&mut self, dt: f32, loudness: f32, pace: f32) {
        let u = &mut self.u;
        let ease = |rate: f32| 1.0 - (-dt * rate).exp();
        u.time += dt * pace;
        self.level.to = if self.voice == Voice::Listening { loudness } else { 0.0 };
        self.level.step(dt);
        u.level = self.level.x.max(0.0);
        // What is slow in the voice moves the body, what is sudden its surface.
        let sudden = (u.level - u.low).max(0.0);
        u.low += (0.92 * u.level - u.low) * ease(9.0);
        u.mid += ((0.36 * u.level + 1.2 * sudden).min(1.0) - u.mid) * ease(16.0);
        let loud = (u.level * 1.5).min(1.0);
        u.slow += (loud - u.slow) * ease(if loud > u.slow { 3.0 } else { 0.9 });
        self.clock += dt * 60.0;
        while self.clock >= 1.0 {
            self.clock -= 1.0;
            u.history.rotate_right(1);
            u.history[0] = u.level;
        }
        self.press.step(dt);
        self.busy.step(dt);
        u.press = self.press.x;
        u.busy = self.busy.x.clamp(0.0, 1.05);
        u.flow += dt * (0.22 * pace + 0.25 * u.press.max(0.0) + u.level * 1.5 + u.busy * 0.8);
        if u.done < 1.0 {
            u.done = (u.done + dt / 1.25).min(1.0);
        }
        // The body moves as loudly as the voice is; the glow also answers somebody who speaks softly or far away.
        let done = if u.done < 1.0 { 0.35 * (-u.done * 4.0).exp() } else { 0.0 };
        u.glow = 0.16 * u.press.clamp(0.0, 1.1) + 0.92 * (u.level * 1.35).powf(0.75).min(1.0) + 0.34 * u.busy + done;
    }

    /// Half a sentence has been said, or it has been thinking for a moment.
    pub fn posed(voice: Voice) -> Self {
        let mut motion = Self::default();
        motion.set(voice);
        for i in 0..150 {
            motion.step(1.0 / 60.0, sample(f64::from(i) / 60.0), 1.0);
        }
        motion
    }

    fn uniforms(&self, look: &Look, rect: Rect, px: f32) -> Uniforms {
        let mut u = self.u;
        u.res = [rect.width(), rect.height()];
        u.hero = [rect.width() / 2.0, look.y];
        u.hero_r = look.radius * (1.0 + 0.10 * u.press + 0.09 * u.level);
        u.px = px;
        u.variant = look.colour as f32;
        u.dark = f32::from(look.dark);
        // The ground is still when nobody has spoken for a while.
        u.floor_on = f32::from(look.ripples && u.history.iter().any(|v| *v > 0.001));
        u.reach = look.reach;
        u.corner = [rect.min.x * px, rect.min.y * px];
        u
    }

    /// The ball as a shape for `rect` of the window. Where nothing would be drawn, the graphics card is not asked.
    pub fn shape(&self, look: &Look, rect: Rect, pixels_per_point: f32) -> egui::Shape {
        let u = self.uniforms(look, rect, pixels_per_point);
        egui_wgpu::Callback::new_paint_callback(u.drawn(rect), Paint { u, group: OnceLock::new() }).into()
    }
}

/// A voice for pictures and demonstrations.
pub fn sample(t: f64) -> f32 {
    let syllable = (t * 7.3 + 0.6 * (t * 2.1).sin()).sin().abs().powf(0.8);
    (syllable * (0.62 + 0.38 * (t * 1.7 + 0.4).sin()) * 0.95).clamp(0.0, 1.0) as f32
}

/// Made once, when the window is made.
struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

impl Pipeline {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("pearl"), source: wgpu::ShaderSource::Wgsl(include_str!("pearl.wgsl").into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pearl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pearl"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("pearl"), bind_group_layouts: &[&layout], push_constant_ranges: &[] })),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("quad"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("pearl"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        Self { pipeline, layout }
    }

    fn group(&self, device: &wgpu::Device, u: &Uniforms) -> wgpu::BindGroup {
        let bytes = u.bytes();
        let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("pearl"), size: bytes.len() as u64, usage: wgpu::BufferUsages::UNIFORM, mapped_at_creation: true });
        buffer.slice(..).get_mapped_range_mut().copy_from_slice(&bytes);
        buffer.unmap();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pearl"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        })
    }
}

/// What draws the ball. Without it, a picture takes its place.
#[derive(Clone)]
struct Gpu {
    renderer: RenderState,
    status: Arc<AtomicU8>,
}

const WAITING: u8 = 0;
const STARTING: u8 = 1;
const READY: u8 = 2;

fn gpu_id() -> Id {
    Id::new("pearl_gpu")
}

/// Call once with the window's renderer. Nothing is made before the first ball is on screen.
pub fn install(ctx: &egui::Context, renderer: Option<&RenderState>) {
    // A processor that only plays a graphics card (virtual machines, remote desktops) is better off with the picture.
    if let Some(renderer) = renderer.filter(|r| r.adapter.get_info().device_type != wgpu::DeviceType::Cpu) {
        let gpu = Gpu { renderer: renderer.clone(), status: Arc::new(AtomicU8::new(WAITING)) };
        ctx.data_mut(|d| d.insert_temp(gpu_id(), gpu));
    }
}

/// For pictures of the app: the ball is there at once and shows one moment.
pub fn pose(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(Id::new("pearl_pose"), true));
    if let Some(gpu) = ctx.data(|d| d.get_temp::<Gpu>(gpu_id())) {
        gpu.start();
    }
}

fn posing(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(Id::new("pearl_pose"))).unwrap_or(false)
}

impl Gpu {
    /// Whatever goes wrong here must not take the window along.
    fn start(&self) {
        let device = &self.renderer.device;
        device.push_error_scope(wgpu::ErrorFilter::Validation);
        device.push_error_scope(wgpu::ErrorFilter::Internal);
        let pipeline = Pipeline::new(device, self.renderer.target_format);
        let problem = [device.pop_error_scope(), device.pop_error_scope()].into_iter().find_map(wait);
        if let Some(problem) = problem {
            eprintln!("No live pearl: {problem}");
            return;
        }
        self.renderer.renderer.write().callback_resources.insert(pipeline);
        self.status.store(READY, Ordering::Release);
    }
}

/// On Windows the shader may take seconds to compile, so that happens elsewhere.
fn gpu_ready(ctx: &egui::Context) -> bool {
    let Some(gpu) = ctx.data(|d| d.get_temp::<Gpu>(gpu_id())) else { return false };
    if gpu.status.compare_exchange(WAITING, STARTING, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            gpu.start();
            ctx.request_repaint();
        });
        return false;
    }
    gpu.status.load(Ordering::Acquire) == READY
}

fn wait<F: Future>(f: F) -> F::Output {
    let mut f = pin!(f);
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            return v;
        }
        std::thread::yield_now();
    }
}

/// A ball somewhere in a window. It keeps moving between frames, so every place has its own.
#[derive(Clone)]
struct Place {
    motion: Motion,
    pace: f32,
    last: Option<f64>,
    visited: f64,
    pointer: Option<egui::Pos2>,
    focused: Option<bool>,
}

impl Default for Place {
    fn default() -> Self {
        Self { motion: Motion::default(), pace: 1.0, last: None, visited: f64::NEG_INFINITY, pointer: None, focused: None }
    }
}

/// So long it flows after somebody was here.
const IDLE: f64 = 20.0;

impl Place {
    /// Moves on to `now` and says when to look again. Never, once it rests: it costs nothing then.
    fn advance(&mut self, now: f64, voice: Voice, loudness: f32, may_idle: bool) -> Option<Duration> {
        // The first time, and after it was out of sight, one ordinary step.
        let dt = self.last.map_or(1.0 / 60.0, |last| (now - last).clamp(0.0, 0.05)) as f32;
        self.last = Some(now);
        if self.motion.voice != voice {
            self.motion.set(voice);
        }
        let idling = may_idle && now - self.visited < IDLE;
        let moving = self.motion.is_lively() || idling;
        self.pace = (self.pace + if moving { dt * 3.0 } else { -dt / 1.2 }).clamp(0.0, 1.0);
        if dt > 0.0 {
            self.motion.step(dt, loudness, self.pace);
        }
        // A little less than two and four pictures of an ordinary screen take, so that none is missed. A fast screen
        // gets no more than that: it would only heat the graphics card.
        if self.motion.is_lively() {
            Some(Duration::from_millis(14))
        } else if self.pace > 0.0 && may_idle {
            Some(Duration::from_millis(31))
        } else {
            None
        }
    }
}

/// A ball for `ball`.
#[derive(Clone, Copy, Debug)]
pub struct Ball {
    pub radius: f32,
    /// Middle of the ball, from the top.
    pub y: f32,
    /// How far the waves run, 1 on the phone.
    pub reach: f32,
    pub ripples: bool,
    pub voice: Voice,
    /// 0 in a quiet room, 1 for a loud voice.
    pub loudness: f32,
    /// One moment of it, for things to choose from and examples.
    pub still: bool,
}

impl Ball {
    pub fn new(radius: f32, y: f32) -> Self {
        Self { radius, y, reach: 1.0, ripples: true, voice: Voice::Quiet, loudness: 0.0, still: false }
    }
}

/// Tells the balls of the main window which one it is.
pub fn main_window(ctx: &egui::Context, hwnd: qingyu_platform::NativeWindowId) {
    ctx.data_mut(|d| d.insert_temp(Id::new("pearl_main_window"), hwnd));
}

/// While somebody dictates into another app, the main window is painted along with the floating one, and mostly lies
/// below that app or in the tray. When it is quiet again the ball is always drawn, for whoever comes back to it.
fn out_of_sight(ctx: &egui::Context, rect: Rect, ball: &Ball) -> bool {
    if ball.voice == Voice::Quiet || ctx.viewport_id() != egui::ViewportId::ROOT {
        return false;
    }
    let Some(hwnd) = ctx.data(|d| d.get_temp(Id::new("pearl_main_window"))) else { return false };
    let (middle, r, px) = (pos2(rect.center().x, rect.top() + ball.y), ball.radius * 0.8, ctx.pixels_per_point());
    let points = [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)].map(|(x, y)| (((middle.x + x) * px) as i32, ((middle.y + y) * px) as i32));
    qingyu_platform::is_covered(hwnd, &points)
}

/// Paints the ball in the theme's colour into `rect`. `place` tells the balls of a window apart.
pub fn ball(ui: &Ui, theme: &Theme, place: impl std::hash::Hash, rect: Rect, ball: Ball) {
    if !ui.is_rect_visible(rect) || !rect.is_positive() {
        return;
    }
    let ctx = ui.ctx();
    let look = Look { radius: ball.radius, y: ball.y, reach: ball.reach, colour: theme.pearl.index(), dark: theme.dark, ripples: ball.ripples };
    if out_of_sight(ctx, rect, &ball) {
        return;
    }
    let live = gpu_ready(ctx);
    let motion = if ball.still || posing(ctx) {
        Motion::posed(ball.voice)
    } else {
        let id = Id::new(("pearl", ctx.viewport_id(), place));
        let (now, pointer, focused, minimized) = ctx.input(|i| (i.time, i.pointer.latest_pos(), i.viewport().focused, i.viewport().minimized == Some(true)));
        let may_idle = live && !minimized && qingyu_platform::ambient_motion_allowed();
        let (motion, next) = ctx.data_mut(|d| {
            let place = d.get_temp_mut_or_default::<Place>(id);
            if place.pointer != pointer || place.focused != focused {
                (place.pointer, place.focused, place.visited) = (pointer, focused, now);
            }
            let next = place.advance(now, ball.voice, ball.loudness, may_idle);
            (place.motion.clone(), next)
        });
        if let Some(next) = next.filter(|_| !minimized) {
            // The main window paints the floating one along, so one of them keeps time for both. egui takes the
            // length of a picture off what it is asked for.
            let whole = next + Duration::from_secs_f32(ctx.input_for(egui::ViewportId::ROOT, |i| i.predicted_dt));
            ctx.request_repaint_after_for(whole, egui::ViewportId::ROOT);
        }
        motion
    };
    if live {
        ui.painter().add(motion.shape(&look, rect, ctx.pixels_per_point()));
    } else {
        still_picture(ui, &motion, &look, rect);
    }
}

/// The ball in `PICTURE_SIZE` square pixels, premultiplied. Made by the test at the end of this file.
const PICTURES: [&[u8]; 8] = [
    include_bytes!("../assets/pearl/dawn.png"),
    include_bytes!("../assets/pearl/sea.png"),
    include_bytes!("../assets/pearl/jade.png"),
    include_bytes!("../assets/pearl/peach.png"),
    include_bytes!("../assets/pearl/violet.png"),
    include_bytes!("../assets/pearl/amber.png"),
    include_bytes!("../assets/pearl/moon.png"),
    include_bytes!("../assets/pearl/smoke.png"),
];
const PICTURE_SIZE: u32 = 256;
/// Radius of the ball in it, and its middle.
const PICTURE_RADIUS: f32 = 92.0;
const PICTURE_MIDDLE: egui::Vec2 = vec2(128.0, 108.0);

/// Where there is no graphics card to draw the ball. It still swells with the voice.
fn still_picture(ui: &Ui, motion: &Motion, look: &Look, rect: Rect) {
    let ctx = ui.ctx();
    let side = |radius: f32| radius / PICTURE_RADIUS * PICTURE_SIZE as f32;
    // As many pixels as it has at rest: shrinking a bigger picture on the fly would make its rim ragged.
    let pixels = ((side(look.radius) * ctx.pixels_per_point()).round() as u32).clamp(8, PICTURE_SIZE);
    let key = Id::new(("pearl_picture", look.colour, pixels));
    let texture = ctx.data(|d| d.get_temp::<TextureHandle>(key)).or_else(|| {
        let mut img = image::load_from_memory(PICTURES[look.colour]).ok()?.into_rgba8();
        if pixels != PICTURE_SIZE {
            img = image::imageops::resize(&img, pixels, pixels, image::imageops::FilterType::Triangle);
        }
        let pixels = img.pixels().map(|p| Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3])).collect();
        let texture = ctx.load_texture("pearl", ColorImage { size: [img.width() as usize, img.height() as usize], pixels }, TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(key, texture.clone()));
        Some(texture)
    });
    if let Some(texture) = texture {
        let radius = motion.uniforms(look, rect, 1.0).hero_r;
        let middle = pos2(rect.center().x, rect.top() + look.y);
        let at = Rect::from_min_size(middle - PICTURE_MIDDLE * (radius / PICTURE_RADIUS), egui::Vec2::splat(side(radius)));
        ui.painter().image(texture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

struct Paint {
    u: Uniforms,
    group: OnceLock<wgpu::BindGroup>,
}

impl CallbackTrait for Paint {
    fn prepare(&self, device: &wgpu::Device, _: &wgpu::Queue, _: &ScreenDescriptor, _: &mut wgpu::CommandEncoder, resources: &mut CallbackResources) -> Vec<wgpu::CommandBuffer> {
        if let Some(pipeline) = resources.get::<Pipeline>() {
            let _ = self.group.set(pipeline.group(device, &self.u));
        }
        Vec::new()
    }

    fn paint(&self, _: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &CallbackResources) {
        if let (Some(pipeline), Some(group)) = (resources.get::<Pipeline>(), self.group.get()) {
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ball on its own, premultiplied. None on a machine without any adapter.
    fn picture(motion: &Motion, look: &Look, w: u32, h: u32, scale: f32) -> Option<image::RgbaImage> {
        let instance = wgpu::Instance::default();
        let adapter = wait(instance.request_adapter(&Default::default()))?;
        let (device, queue) = wait(adapter.request_device(&wgpu::DeviceDescriptor { required_limits: wgpu::Limits::downlevel_defaults(), ..Default::default() }, None)).ok()?;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let pipeline = Pipeline::new(&device, format);
        let (pw, ph) = ((w as f32 * scale) as u32, (h as f32 * scale) as u32);
        let size = wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None, size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[],
        });
        let row = (pw * 4).next_multiple_of(256);
        let out = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: u64::from(row * ph), usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let group = pipeline.group(&device, &motion.uniforms(look, Rect::from_min_max(pos2(0.0, 0.0), pos2(w as f32, h as f32)), scale));
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let view = texture.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &out, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
            size,
        );
        queue.submit([encoder.finish()]);
        out.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::Maintain::Wait);
        let bytes = out.slice(..).get_mapped_range();
        let pixels = bytes.chunks(row as usize).flat_map(|line| line[..pw as usize * 4].to_vec()).collect();
        image::RgbaImage::from_raw(pw, ph, pixels)
    }

    #[test]
    fn the_ball_is_whole_coloured_and_answers_the_voice() {
        let look = |colour| Look { radius: 50.0, y: 80.0, reach: 1.0, colour, dark: false, ripples: true };
        let save = std::env::var_os("QINGYU_PEARL_PICTURES");
        for (name, voice) in [("quiet", Voice::Quiet), ("listening", Voice::Listening), ("working", Voice::Working)] {
            let motion = Motion::posed(voice);
            for colour in 0..8 {
                let Some(img) = picture(&motion, &look(colour), 400, 190, 2.0) else { return };
                if let Some(dir) = &save {
                    img.save(std::path::Path::new(dir).join(format!("win-{name}-{colour}.png"))).unwrap();
                }
                assert!(img.get_pixel(400, 160).0[3] > 250, "{name} {colour}: the middle is solid");
                assert_eq!(img.get_pixel(4, 4).0[3], 0, "{name} {colour}: the corner is empty");
                let waves = (0..800).filter(|x| img.get_pixel(*x, 330).0[3] > 3).count();
                if voice == Voice::Listening {
                    assert!(waves > 250, "{name} {colour}: the voice runs outward ({waves})");
                } else {
                    assert!(waves < 60, "{name} {colour}: the ground is calm ({waves})");
                }
            }
        }
    }

    /// What `still_picture` shows. Set QINGYU_BAKE_PEARL to make the pictures anew after a change of the shader.
    #[test]
    fn the_still_pictures_are_the_ball() {
        let look = |colour| Look { radius: PICTURE_RADIUS, y: PICTURE_MIDDLE.y, reach: 1.0, colour, dark: false, ripples: false };
        for (colour, name) in ["dawn", "sea", "jade", "peach", "violet", "amber", "moon", "smoke"].iter().enumerate() {
            let Some(img) = picture(&Motion::posed(Voice::Quiet), &look(colour), PICTURE_SIZE, PICTURE_SIZE, 1.0) else { return };
            if std::env::var_os("QINGYU_BAKE_PEARL").is_some() {
                img.save(format!("{}/assets/pearl/{name}.png", env!("CARGO_MANIFEST_DIR"))).unwrap();
                continue;
            }
            let baked = image::load_from_memory(PICTURES[colour]).unwrap().into_rgba8();
            let apart = img.as_raw().iter().zip(baked.as_raw()).map(|(a, b)| u64::from(a.abs_diff(*b))).sum::<u64>() / img.as_raw().len() as u64;
            assert!(apart <= 2, "{name}: bake it again ({apart})");
        }
    }

    /// The same numbers as in the Mac's test.
    #[test]
    fn it_shines_with_the_voice_and_not_at_rest() {
        let glow = |loudness: f32| {
            let mut motion = Motion::default();
            motion.set(Voice::Listening);
            for _ in 0..90 {
                motion.step(1.0 / 60.0, loudness, 1.0);
            }
            motion.u.glow
        };
        assert!(glow(0.0) < 0.2 && glow(1.0) < 1.3);
        assert!(glow(0.25) > glow(0.0) * 2.0, "a soft voice counts");
        assert!(glow(0.7) > glow(0.25) * 1.3);
        let mut motion = Motion::posed(Voice::Working);
        motion.set(Voice::Quiet);
        for _ in 0..600 {
            motion.step(1.0 / 60.0, 0.0, 1.0);
        }
        assert!(motion.u.glow < 0.004, "at rest it is the ball the settings show");
    }

    #[test]
    fn it_flows_for_a_while_then_rests_and_costs_nothing() {
        let mut place = Place { visited: 0.0, ..Default::default() };
        let mut now = 0.0;
        let mut run = |place: &mut Place, seconds: f64, voice, may_idle| {
            let until = now + seconds;
            let mut next = None;
            while now < until {
                now += 1.0 / 60.0;
                next = place.advance(now, voice, 0.6, may_idle);
            }
            next
        };
        assert!(run(&mut place, 5.0, Voice::Quiet, true).is_some_and(|d| d > Duration::from_millis(25)), "it drifts at half speed");
        assert_eq!(run(&mut place, 20.0, Voice::Quiet, true), None, "nobody was here for a while");
        let at_rest = place.motion.u.time;
        run(&mut place, 1.0, Voice::Quiet, true);
        assert_eq!(place.motion.u.time, at_rest);
        assert!(run(&mut place, 1.0, Voice::Listening, false).is_some_and(|d| d < Duration::from_millis(17)), "a voice wakes it");
        assert!(place.motion.u.level > 0.3 && place.motion.u.press > 0.9);
        assert!(run(&mut place, 1.0, Voice::Working, false).is_some());
        assert_eq!(run(&mut place, 6.0, Voice::Quiet, false), None, "with animations off it stops when the words are there");
        // Two passes of one frame are one step.
        let time = place.motion.u.time;
        place.advance(now, Voice::Quiet, 0.0, true);
        assert_eq!(place.motion.u.time, time);
    }
}
