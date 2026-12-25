#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod fonts;
mod hud;
mod icons;
mod invitation;
mod learning;
mod local_setup;
mod member;
mod onboarding;
mod pearl;
mod pearl_views;
mod porcelain;
mod quick_panel;
mod state;
mod theme;
mod views;
mod widgets;
mod xasr_preview;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use egui::{vec2, Color32, Frame, Key, Margin, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel};
use qingyu_core::{
    set_system_languages, ui_text, ui_text_fmt, AppPalette, CommitStyle, InterfaceLanguage, LocalASRInstallation, PearlColour,
};
use qingyu_platform::{
    apply_hud_window_style, apply_native_rounded_corners, confirm_error_dialog, current_monitor_work_area, monitor_at, disable_dwm_blur_behind,
    enable_per_pixel_transparency, find_own_window_by_title, focus_existing_window_by_title,
    install_main_window_subclass, last_external_foreground_window, request_hide_main_window,
    request_show_main_window, cursor_screen_pos_physical, set_click_through, set_window_position_no_activate, window_rect_physical, show_error_dialog,
    system_ui_languages, take_show_main_requested, take_tray_captured_window,
    window_handle_from_raw, LocalServiceController, NativeWindowId, SingleInstanceGuard,
    TextInjector,
};
use raw_window_handle::HasWindowHandle;

use crate::fonts::{install_fonts, load_app_icon_texture, load_window_icon, LOCAL_WORKER_PY};
use crate::hud::{clamp_viewport_rect, compute_hud_rect, hud_border_color, render_hud_mode};
use crate::quick_panel::{render_floating_launcher, render_quick_panel, QuickPanelAction};
use crate::state::{AppState, HUDMode, LauncherState, PreviewConfig, PreviewRunner, APP_VERSION};
use crate::theme::FloatingChrome;
use crate::views::main_window::render_main_window;
use crate::views::sandbox::apply_hud_actions;
use crate::views::showcase::{render_hud_showcase, render_learning_showcase, render_panels_showcase, render_recording_showcase, render_shortcuts_showcase};

const MAIN_WINDOW_TITLE: &str = "清语输入法 — TaroVoice";
const MAIN_WINDOW_TITLES: &[&str] = &[
    MAIN_WINDOW_TITLE,
    "QingYu — TaroVoice",
    "清語 — TaroVoice",
    "清语输入法 — TaroBird Voice",
    "QingYu — TaroBird Voice",
    "清語 — TaroBird Voice",
];

fn localized_main_window_title(lang: InterfaceLanguage) -> &'static str {
    match lang.resolved() {
        InterfaceLanguage::En => "QingYu — TaroVoice",
        InterfaceLanguage::Ja => "清語 — TaroVoice",
        _ => MAIN_WINDOW_TITLE,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RendererChoice {
    WgpuDx12,
    WgpuAuto,
    GlowTransparent,
    GlowOpaque,
}

impl RendererChoice {
    fn as_flag(self) -> &'static str {
        match self {
            Self::WgpuDx12 => "wgpu",
            Self::WgpuAuto => "wgpu-auto",
            Self::GlowTransparent => "glow",
            Self::GlowOpaque => "glow-opaque",
        }
    }

    #[cfg(windows)]
    fn next_windows_fallback(self) -> Option<Self> {
        match self {
            Self::WgpuDx12 => Some(Self::WgpuAuto),
            Self::WgpuAuto => Some(Self::GlowOpaque),
            Self::GlowTransparent => Some(Self::GlowOpaque),
            Self::GlowOpaque => None,
        }
    }
}

struct CliArgs {
    render_previews: Option<PathBuf>,
    dark: bool,
    preview_height: Option<f32>,
    language: Option<InterfaceLanguage>,
    palette: Option<AppPalette>,
    pearl: Option<PearlColour>,
    renderer: Option<RendererChoice>,
    local_agent: bool,
    version: bool,
    update_failed: bool,
}

fn parse_args() -> CliArgs {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = CliArgs {
        render_previews: None,
        dark: false,
        preview_height: None,
        language: None,
        palette: None,
        pearl: None,
        renderer: None,
        local_agent: false,
        version: false,
        update_failed: false,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--render-previews" => {
                if let Some(dir) = args.get(i + 1) {
                    out.render_previews = Some(PathBuf::from(dir));
                    i += 1;
                }
            }
            "--dark" => out.dark = true,
            "--preview-height" => {
                out.preview_height = args.get(i + 1).and_then(|v| v.parse().ok());
                i += 1;
            }
            "--language" => {
                if let Some(code) = args.get(i + 1) {
                    out.language = Some(InterfaceLanguage::from_code(code));
                    i += 1;
                }
            }
            "--palette" => {
                if let Some(name) = args.get(i + 1) {
                    let name = name.to_ascii_lowercase();
                    // `pearl` or `pearl-sea`.
                    let (family, colour) = name.split_once('-').unwrap_or((&name, ""));
                    if family == "pearl" {
                        out.pearl = PearlColour::ALL.into_iter().find(|p| format!("{p:?}").to_ascii_lowercase() == colour);
                    }
                    out.palette = Some(AppPalette::Pearl);
                    i += 1;
                }
            }
            "--renderer" => {
                if let Some(val) = args.get(i + 1) {
                    out.renderer = match val.to_ascii_lowercase().as_str() {
                        "wgpu" | "dx12" => Some(RendererChoice::WgpuDx12),
                        "wgpu-auto" => Some(RendererChoice::WgpuAuto),
                        "glow" => Some(RendererChoice::GlowTransparent),
                        "glow-opaque" => Some(RendererChoice::GlowOpaque),
                        _ => None,
                    };
                    i += 1;
                }
            }
            "--local-agent" => out.local_agent = true,
            "--version" | "-V" => out.version = true,
            "--update-failed" => out.update_failed = true,
            _ => {}
        }
        i += 1;
    }
    out
}

fn run_local_agent_cli() -> i32 {
    let install = LocalASRInstallation::discover();
    let (Some(python), Some(model)) = (install.python, install.model) else {
        eprintln!("QingYu local ASR environment or model not found.");
        return 1;
    };
    let script = match LocalServiceController::ensure_worker_script_extracted(LOCAL_WORKER_PY) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Failed to extract local worker script: {err}");
            return 1;
        }
    };
    match LocalServiceController::start(&python, &model, &script) {
        Ok(pid) => {
            println!("QingYu local ASR started (pid {pid}).");
            0
        }
        Err(err) => {
            eprintln!("Failed to start local ASR service: {err}");
            1
        }
    }
}

fn main() {
    let cli = parse_args();
    if cli.version {
        println!("QingYu {APP_VERSION}");
        return;
    }
    if cli.local_agent {
        std::process::exit(run_local_agent_cli());
    }

    set_system_languages(&system_ui_languages());

    let mut instance_guard = if cli.render_previews.is_none() {
        match SingleInstanceGuard::acquire(r"Local\QingYuIME.SingleInstance") {
            Some(guard) => Some(guard),
            None => {
                for title in MAIN_WINDOW_TITLES {
                    if focus_existing_window_by_title(title) {
                        break;
                    }
                }
                return;
            }
        }
    } else {
        if let Some(ref dir) = cli.render_previews {
            let _ = std::fs::create_dir_all(dir);
        }
        None
    };

    let preview_cfg = cli.render_previews.as_ref().map(|_| PreviewConfig {
        dark: cli.dark,
        language: cli.language.unwrap_or(InterfaceLanguage::ZhHans),
        palette: cli.palette.unwrap_or_default(),
        pearl: cli.pearl.unwrap_or_default(),
        page_height: cli.preview_height,
    });

    let (initial_size, min_size) = if cli.render_previews.is_some() {
        (PreviewRunner::desired_size("sandbox"), MIN_WINDOW_SIZE)
    } else {
        let area = current_monitor_work_area().work_area;
        fit_main_window(vec2(area.width as f32, area.height as f32))
    };

    // Windows defaults to wgpu on DX12 (LowPower + MemoryUsage) rather than native WGL because
    // AMD hybrid-GPU OpenGL ICD drivers (e.g. Radeon 610M atio6axx.dll on Win11 26H2) can silently
    // present blank white frames, while DX12 works across AMD/NVIDIA/Intel and WARP (VM/RDP)
    // without loading Vulkan ICDs or waking the discrete GPU.
    #[cfg(windows)]
    let choice = cli.renderer.unwrap_or(RendererChoice::WgpuDx12);
    #[cfg(not(windows))]
    let choice = cli.renderer.unwrap_or(RendererChoice::WgpuAuto);

    let mut viewport = ViewportBuilder::default()
        .with_title(MAIN_WINDOW_TITLE)
        // The window buttons are part of the page, see `widgets::window_buttons`.
        .with_decorations(false)
        .with_inner_size(initial_size)
        .with_min_inner_size(min_size);
    // Only the floating windows can be seen through, but eframe asks the main one whether it may allow that.
    #[cfg(windows)]
    let transparent_root = match choice {
        RendererChoice::GlowTransparent => true,
        RendererChoice::WgpuDx12 => cli.render_previews.is_none() && dx12_only() && see_through::enable(is_floating_window),
        _ => false,
    };
    #[cfg(not(windows))]
    let transparent_root = false;
    if transparent_root {
        viewport = viewport.with_transparent(true);
    }
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    #[cfg(windows)]
    let renderer = match choice {
        RendererChoice::WgpuDx12 | RendererChoice::WgpuAuto => eframe::Renderer::Wgpu,
        RendererChoice::GlowTransparent | RendererChoice::GlowOpaque => eframe::Renderer::Glow,
    };
    #[cfg(not(windows))]
    let renderer = eframe::Renderer::Wgpu;

    #[cfg(windows)]
    let wgpu_options = {
        use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
        use eframe::wgpu;
        let preferred_backends = if choice == RendererChoice::WgpuDx12 {
            wgpu::Backends::DX12
        } else {
            wgpu::Backends::PRIMARY | wgpu::Backends::GL
        };
        let mut setup = WgpuSetupCreateNew::default();
        setup.instance_descriptor.backends = wgpu::Backends::from_env().unwrap_or(preferred_backends);
        setup.power_preference = wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::LowPower);
        setup.device_descriptor = Arc::new(|adapter| {
            // egui only needs one uniform buffer and one sampled texture. Asking for the full
            // default limits makes device creation fail on old or software adapters for nothing.
            let base_limits = if adapter.get_info().backend == wgpu::Backend::Gl {
                wgpu::Limits::downlevel_webgl2_defaults()
            } else {
                wgpu::Limits::downlevel_defaults()
            };
            wgpu::DeviceDescriptor {
                label: Some("qingyu wgpu device"),
                required_features: wgpu::Features::default(),
                required_limits: wgpu::Limits {
                    max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d.min(8192),
                    ..base_limits
                },
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            }
        });
        WgpuConfiguration {
            wgpu_setup: WgpuSetup::CreateNew(setup),
            ..Default::default()
        }
    };

    #[cfg(windows)]
    let options = eframe::NativeOptions {
        viewport,
        renderer,
        wgpu_options,
        centered: true,
        ..Default::default()
    };
    #[cfg(not(windows))]
    let options = eframe::NativeOptions {
        viewport,
        renderer,
        centered: true,
        ..Default::default()
    };

    let render_previews = cli.render_previews.clone();
    let dark_flag = cli.dark;
    let lang_override = cli.language;
    let palette_override = cli.palette;
    let pearl_override = cli.pearl;
    let update_failed_flag = cli.update_failed;

    let started_ok = Arc::new(AtomicBool::new(false));
    let started_ok_app = Arc::clone(&started_ok);

    let run_outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        eframe::run_native(
            MAIN_WINDOW_TITLE,
            options,
            Box::new(move |cc| {
                let logo = load_app_icon_texture(&cc.egui_ctx);
                // Native buttons have no time limit between press and release. egui measures it in
                // frame time, so with its 0.8 s default a single stalled frame eats the click.
                cc.egui_ctx
                    .options_mut(|o| o.input_options.max_click_duration = f64::INFINITY);
                let mut state = AppState::new(render_previews, preview_cfg, dark_flag);
                if preview_cfg.is_none() {
                    if let Some(lang) = lang_override {
                        state.select_language(lang);
                    }
                    if let Some(pal) = palette_override {
                        state.settings.palette = pal;
                        state.settings.pearl = pearl_override.unwrap_or(state.settings.pearl);
                        state.persist_settings();
                    }
                    if update_failed_flag {
                        state.show_banner(
                            ui_text("自动更新未完成，已恢复原版本，请前往 GitHub 页面手动下载。"),
                            false,
                        );
                    }
                } else {
                    state.prepare_preview_screen("sandbox");
                }
                pearl::install(&cc.egui_ctx, cc.wgpu_render_state.as_ref());
                if preview_cfg.is_some() {
                    pearl::pose(&cc.egui_ctx);
                }
                let init_lang = state.ui_preferences.interface_language.resolved();
                install_fonts(&cc.egui_ctx, init_lang);
                state.attach_context(&cc.egui_ctx, logo);
                state.theme().apply_to_egui_context(&cc.egui_ctx);
                Ok(Box::new(QingYuEframeApp {
                    state,
                    started_ok: started_ok_app,
                    frames_rendered: 0,
                    suppress_hud_focus_restore_until: None,
                    transparent_root,
                    clear_floats: transparent_root,
                    dwm_chrome_supported: true,
                    hud_border: None,
                    last_theme_key: None,
                    last_font_lang: Some(init_lang),
                    last_window_lang: None,
                    last_hud_mode_disc: None,
                    last_launcher: LauncherState::Closed,
                    main_hwnd: None,
                    main_initialized: false,
                    main_was_cloaked: false,
                    hud_hwnd: None,
                    hud_hwnd_styled: false,
                    tray_hwnd_styled: false,
                    tray_last_size: vec2(374.0, 360.0),
                    tray_was_focused: false,
                    tray_opened_at: None,
                }))
            }),
        )
    }));

    let err_msg: Option<String> = match run_outcome {
        Ok(Ok(())) => None,
        Ok(Err(err)) => Some(err.to_string()),
        Err(payload) => {
            if let Some(s) = payload.downcast_ref::<&str>() {
                Some((*s).to_string())
            } else if let Some(s) = payload.downcast_ref::<String>() {
                Some(s.clone())
            } else {
                Some("graphics renderer panicked during startup".to_string())
            }
        }
    };

    if let Some(msg) = err_msg {
        eprintln!("eframe exited with error ({}): {msg}", choice.as_flag());
        let was_running = started_ok.load(Ordering::SeqCst);
        // winit forbids creating a second EventLoop in the same process, so re-exec into the
        // next fallback renderer when startup fails (e.g. missing WGL_TRANSPARENT_ARB or GL 1.1).
        #[cfg(windows)]
        if !was_running {
            if let Some(next) = choice.next_windows_fallback() {
                drop(instance_guard.take());
                if let Ok(exe) = std::env::current_exe() {
                    let mut fwd = Vec::new();
                    let raw_args: Vec<String> = std::env::args().skip(1).collect();
                    let mut idx = 0;
                    while idx < raw_args.len() {
                        if raw_args[idx] == "--renderer" {
                            idx += 2;
                            continue;
                        }
                        if raw_args[idx].starts_with("--renderer=") {
                            idx += 1;
                            continue;
                        }
                        fwd.push(raw_args[idx].clone());
                        idx += 1;
                    }
                    fwd.push("--renderer".to_string());
                    fwd.push(next.as_flag().to_string());
                    if cli.render_previews.is_some() {
                        let code = std::process::Command::new(exe)
                            .args(&fwd)
                            .status()
                            .ok()
                            .and_then(|s| s.code())
                            .unwrap_or(1);
                        std::process::exit(code);
                    }
                    if std::process::Command::new(exe).args(&fwd).spawn().is_ok() {
                        return;
                    }
                }
            }
        }
        if cli.render_previews.is_none() {
            if was_running {
                let restart = confirm_error_dialog(
                    &ui_text("清语输入法 — 运行中断"),
                    &ui_text_fmt(
                        "图形界面意外中断（{0}）：{1}\n\n您的设置与已保存的历史记录不受影响，未上屏的文字草稿会在重启后自动恢复。是否立即重新启动清语？",
                        &[choice.as_flag(), &msg],
                    ),
                );
                if restart {
                    drop(instance_guard.take());
                    if let Ok(exe) = std::env::current_exe() {
                        let raw_args: Vec<String> = std::env::args().skip(1).collect();
                        if std::process::Command::new(exe).args(&raw_args).spawn().is_ok() {
                            return;
                        }
                    }
                }
            } else {
                show_error_dialog(
                    &ui_text("清语输入法 — 启动失败"),
                    &ui_text_fmt(
                        "图形渲染初始化失败（{0}）：{1}\n\n请确认显卡驱动或 DirectX 12 / OpenGL 2.0 运行环境正常。",
                        &[choice.as_flag(), &msg],
                    ),
                );
            }
        }
        std::process::exit(1);
    }
    let _ = instance_guard;
}

/// Tall enough to show the whole "Try Dictation" page, floating window preview included.
pub(crate) const MAIN_WINDOW_SIZE: egui::Vec2 = vec2(1180.0, 840.0);
const MIN_WINDOW_SIZE: egui::Vec2 = vec2(1040.0, 640.0);

/// Initial and minimum inner size of the main window for a monitor with `work_area` (in points).
/// Leaves a small margin so the edges stay within reach.
fn fit_main_window(work_area: egui::Vec2) -> (egui::Vec2, egui::Vec2) {
    let room = (work_area - vec2(24.0, 40.0)).max(vec2(480.0, 360.0));
    (MAIN_WINDOW_SIZE.min(room), MIN_WINDOW_SIZE.min(room))
}

/// What a see-through window leaves free around its contents. The shadows fall downwards.
const SHADOW_ROOM: Margin = Margin { left: 14, right: 14, top: 14, bottom: 22 };
const HUD_TITLE: &str = "QingYuHUD";
const TRAY_TITLE: &str = "QingYuTray";

#[cfg(windows)]
use eframe::wgpu::hal::dx12::see_through;

/// Whether nothing else than DX12 may draw: `WGPU_BACKEND` can ask for something else.
#[cfg(windows)]
fn dx12_only() -> bool {
    eframe::wgpu::Backends::from_env().is_none_or(|b| b == eframe::wgpu::Backends::DX12)
}

/// Asked for each new window before anything is drawn in it.
#[cfg(windows)]
fn is_floating_window(hwnd: isize) -> bool {
    let hwnd = hwnd as NativeWindowId;
    let floats = [HUD_TITLE, TRAY_TITLE].contains(&qingyu_platform::window_title(hwnd).as_str());
    if floats {
        qingyu_platform::prepare_see_through(hwnd);
    }
    floats
}

/// Id of the parts of a see-through window that are there for the mouse. Nothing noted means all of its contents.
pub(crate) fn solid_id() -> egui::Id {
    egui::Id::new("solid_parts")
}

/// Whether there is nothing at `at`, a place in the window. Outside of it there is nothing to decide.
fn is_hollow(ctx: &egui::Context, contents: egui::Rect, at: egui::Pos2) -> bool {
    // A menu or a hint may lie anywhere in the window.
    let covered = ctx.memory(|m| m.areas().visible_layer_ids().iter().any(|l| matches!(l.order, egui::Order::Foreground | egui::Order::Tooltip)));
    let parts: Vec<egui::Rect> = ctx.data(|d| d.get_temp(solid_id())).unwrap_or_else(|| vec![contents]);
    !covered && ctx.screen_rect().contains(at) && !parts.iter().any(|r| r.contains(at))
}

struct QingYuEframeApp {
    state: AppState,
    started_ok: Arc<AtomicBool>,
    frames_rendered: u8,
    /// Brief expiry window preventing passive-HUD transitions from yanking focus back away from
    /// an async `request_show_main_window` activation; expires automatically so it cannot linger.
    suppress_hud_focus_restore_until: Option<std::time::Instant>,
    /// The floating windows are made see-through.
    transparent_root: bool,
    /// And they turned out to be.
    clear_floats: bool,
    /// Cleared once DWM turns down rounded corners or border colors (Windows 10).
    dwm_chrome_supported: bool,
    hud_border: Option<Color32>,
    last_theme_key: Option<(AppPalette, PearlColour, bool)>,
    last_font_lang: Option<InterfaceLanguage>,
    last_window_lang: Option<InterfaceLanguage>,
    last_hud_mode_disc: Option<std::mem::Discriminant<HUDMode>>,
    last_launcher: LauncherState,
    main_hwnd: Option<NativeWindowId>,
    main_initialized: bool,
    main_was_cloaked: bool,
    hud_hwnd: Option<NativeWindowId>,
    hud_hwnd_styled: bool,
    tray_hwnd_styled: bool,
    tray_last_size: egui::Vec2,
    tray_was_focused: bool,
    tray_opened_at: Option<std::time::Instant>,
}

impl eframe::App for QingYuEframeApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Only the main window is cleared with this; eframe always clears immediate viewports (HUD,
        // tray popover) to transparent and their panels paint their own background.
        self.state.theme().canvas.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Flip started_ok only after at least one full update + paint pass succeeded, so a
        // first-frame surface panic still triggers renderer fallback.
        if self.frames_rendered == 0 {
            ctx.request_repaint();
        } else {
            self.started_ok.store(true, Ordering::SeqCst);
        }
        self.frames_rendered = self.frames_rendered.saturating_add(1);
        if !self.main_initialized {
            if let Ok(wh) = frame.window_handle() {
                if let Some(hwnd) = window_handle_from_raw(wh.as_raw()) {
                    self.main_hwnd = Some(hwnd);
                    self.state.set_main_hwnd(hwnd);
                    pearl::main_window(ctx, hwnd);
                    install_main_window_subclass(hwnd);
                    if self.transparent_root {
                        disable_dwm_blur_behind(hwnd);
                    }
                    self.main_initialized = true;
                }
            }
        }

        if take_show_main_requested() {
            self.state.main_window_visible = true;
            self.main_was_cloaked = false;
            if self.state.hud_last_editable == Some(true) {
                self.suppress_hud_focus_restore_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(1));
            }
        }

        // Windows may refuse when the first one is made. Then they get their card back.
        #[cfg(windows)]
        if self.clear_floats && see_through::failed() {
            self.clear_floats = false;
            self.hud_hwnd_styled = false;
            self.tray_hwnd_styled = false;
        }

        self.state.tick(ctx);
        if self.state.is_quitting {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        // Reload fonts on demand when interface language changes (saves startup RAM on Windows).
        let cur_lang = self.state.ui_preferences.interface_language.resolved();
        if self.last_font_lang != Some(cur_lang) {
            install_fonts(ctx, cur_lang);
            self.last_font_lang = Some(cur_lang);
        }
        if self.last_window_lang != Some(cur_lang) {
            let title = localized_main_window_title(cur_lang);
            if self.last_window_lang.is_some() || title != MAIN_WINDOW_TITLE {
                ctx.send_viewport_cmd(ViewportCommand::Title(title.to_string()));
            }
            self.last_window_lang = Some(cur_lang);
        }

        // Apply theme visuals when colours change
        let key = (
            self.state.settings.palette,
            self.state.settings.pearl,
            self.state.is_dark(),
        );
        if self.last_theme_key != Some(key) {
            let theme = self.state.theme();
            theme.apply_to_egui_context(ctx);
            if let Some(hwnd) = self.main_hwnd {
                let border = theme.border;
                apply_native_rounded_corners(hwnd, theme.dark, (border.r(), border.g(), border.b()));
            }
            self.hud_hwnd_styled = false;
            self.tray_hwnd_styled = false;
            self.last_theme_key = Some(key);
        }

        // Intercept close-to-tray on normal desktop sessions.
        // On Windows we cloak with `DWMWA_CLOAK` instead of `Visible(false)` so `WS_VISIBLE` stays 1
        // and `winit`'s `RedrawWindow(RDW_INTERNALPAINT)` still wakes `update()` for tray & hotkeys.
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if close_requested
            && !self.state.is_quitting
            && self.state.system_tray.is_some()
            && self.state.preview.is_none()
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.state.main_window_visible = false;
            if let Some(hwnd) = self.main_hwnd {
                request_hide_main_window(hwnd);
                self.main_was_cloaked = true;
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
        }

        // Uncloak / raise if tray, quick panel, or HUD requested one of our pages.
        if let Some(tab) = self.state.open_main_tab.take() {
            self.state.selected_tab = tab;
            if self.state.launcher == LauncherState::Expanded {
                self.state.launcher = LauncherState::Compact;
            }
            self.state.close_tray_popover();
            self.state.main_window_visible = true;
            if self.state.hud_last_editable == Some(true) {
                self.suppress_hud_focus_restore_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(1));
            }
            if cfg!(windows) {
                if let Some(hwnd) = self.main_hwnd {
                    request_show_main_window(hwnd);
                }
                self.main_was_cloaked = false;
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            }
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }

        // Uncloak if tray / quick panel requested showing the main window.
        if self.state.main_window_visible && self.main_was_cloaked {
            if let Some(hwnd) = self.main_hwnd {
                request_show_main_window(hwnd);
            }
            self.main_was_cloaked = false;
        }

        let theme = self.state.theme();

        if self.state.capturing_hotkey {
            let showing_editor = if self.state.show_onboarding {
                self.state.onboarding_step == 1
            } else {
                matches!(self.state.selected_tab, crate::state::AppTab::Shortcuts | crate::state::AppTab::Sandbox)
            };
            if !showing_editor || !self.state.main_window_visible || ctx.input(|i| i.viewport().focused == Some(false)) {
                self.state.end_hotkey_capture();
            }
        }

        // Render main window or showcase frame
        if let Some(screen) = self.state.preview.as_ref().map(|p| p.active_screen) {
            match screen {
                "hud_showcase" => render_hud_showcase(ctx, &theme, &self.state),
                "panels_showcase" | "panels_translating" => render_panels_showcase(ctx, &theme, &self.state),
                "hud_shortcuts" => render_shortcuts_showcase(ctx, &theme, &self.state),
                "learning_notice" => render_learning_showcase(ctx, &theme, &self.state),
                "recording_looks" => render_recording_showcase(ctx, &theme, &self.state),
                _ => render_main_window(ctx, &theme, &mut self.state),
            }
            self.step_preview_runner(ctx);
            return;
        }

        // Sync visibility if another instance reactivated our window externally.
        if !self.state.main_window_visible && !self.main_was_cloaked && ctx.input(|i| i.viewport().focused == Some(true)) {
            self.state.main_window_visible = true;
        }
        if self.state.main_window_visible {
            render_main_window(ctx, &theme, &mut self.state);
        }

        // Secondary immediate viewport: desktop HUD / floating launcher
        self.render_hud_viewport(ctx, &theme);

        // Secondary immediate viewport: system tray popover
        self.render_tray_viewport(ctx, &theme);
        self.state.sync_cancel_key();
    }

    #[cfg(windows)]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.state.shutdown();
    }

    #[cfg(not(windows))]
    fn on_exit(&mut self) {
        self.state.shutdown();
    }
}

impl QingYuEframeApp {
    fn floating_chrome(&self) -> FloatingChrome {
        if cfg!(not(windows)) || self.clear_floats {
            FloatingChrome::Painted
        } else if self.dwm_chrome_supported {
            FloatingChrome::Dwm
        } else {
            FloatingChrome::Square
        }
    }

    /// Lets DWM draw corners and border of a floating window, or remembers that it cannot.
    fn style_floating_window(&mut self, hwnd: NativeWindowId, dark: bool, border: Color32) {
        if self.clear_floats {
            enable_per_pixel_transparency(hwnd);
        } else if cfg!(windows) {
            if self.transparent_root {
                disable_dwm_blur_behind(hwnd);
            }
            self.dwm_chrome_supported =
                apply_native_rounded_corners(hwnd, dark, (border.r(), border.g(), border.b()));
        }
    }

    fn render_hud_viewport(&mut self, ctx: &egui::Context, theme: &crate::theme::Theme) {
        self.state.sync_pending_draft();
        if !self.state.desktop_hud_should_show() {
            self.state.hud_last_editable = None;
            self.state.is_dragging_hud = false;
            self.state.hud_drag_offset_phys = None;
            self.suppress_hud_focus_restore_until = None;
            self.last_hud_mode_disc = None;
            self.hud_hwnd_styled = false;
            self.hud_border = None;
            self.hud_hwnd = None;
            return;
        }
        let cur_disc = std::mem::discriminant(&self.state.hud_mode);
        if self.last_hud_mode_disc != Some(cur_disc) || self.last_launcher != self.state.launcher {
            // Clear drag state if the HUD swapped widgets mid-drag before DragEnded fired.
            self.state.is_dragging_hud = false;
            self.state.hud_drag_offset_phys = None;
            self.last_hud_mode_disc = Some(cur_disc);
            self.last_launcher = self.state.launcher;
        }

        let show_live_hud = self.state.shows_live_hud();
        let editable = if show_live_hud {
            self.state.hud_mode.is_editable()
        } else {
            self.state.launcher == LauncherState::Expanded
        };

        let use_transparent = cfg!(not(windows)) || self.clear_floats;
        let pad = if use_transparent { SHADOW_ROOM } else { Margin::ZERO };
        let hud_theme = theme.with_floating_chrome(self.floating_chrome());
        let border = if show_live_hud {
            hud_border_color(&hud_theme, &self.state.hud_mode)
        } else {
            hud_theme.floating_border()
        };
        // Below the lowest bar (42 pt) and the narrowest one (the launcher, 130 pt). A larger floor leaves a gap beside its content.
        let min_est = vec2(96.0, 40.0) + pad.sum();
        let est_size = self.state.hud_last_size.max(min_est);
        let mon = self.state.active_monitor();
        let mon_scale = mon.scale_factor.max(1.0) as f64;
        let target_rect = compute_hud_rect(
            est_size,
            mon.work_area,
            self.state.hud_position.as_ref(),
        );
        let (init_pos, init_size, _) = clamp_viewport_rect(
            target_rect.x,
            target_rect.y,
            est_size.x as f64,
            est_size.y as f64,
            mon.work_area,
            mon_scale,
        );

        let vp_id = ViewportId::from_hash_of("qingyu_hud");
        // Keep `active` constant: in eframe 0.31 / egui-wgpu, mutating `with_active` forces window
        // recreation and calls `set_window(_, None)` -> `surfaces.clear()`, which wipes the root
        // surface and panics in `get_current_texture()` whenever the main window is minimized (0x0).
        // `apply_hud_window_style` toggles `WS_EX_NOACTIVATE` and subclass handling in place instead.
        // The same goes for `with_transparent`.
        let builder = ViewportBuilder::default()
            .with_title(HUD_TITLE)
            .with_decorations(false)
            .with_transparent(cfg!(not(windows)) || self.transparent_root)
            .with_taskbar(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_active(false)
            .with_inner_size(init_size)
            .with_position(init_pos);

        let mut hud_actions = Vec::new();
        let mut panel_actions = Vec::new();
        let mut measured_size = est_size;
        let mut pointer_primary_down = false;
        // Where the mouse is, seen or not: while it passes through, the window itself is not told.
        let pointer = self.hud_hwnd.filter(|_| self.clear_floats && !self.state.is_dragging_hud).and_then(|hwnd| {
            let ((x, y), (left, top, ..)) = (cursor_screen_pos_physical()?, window_rect_physical(hwnd)?);
            Some((hwnd, vec2((x - left) as f32, (y - top) as f32)))
        });

        ctx.show_viewport_immediate(vp_id, builder, |vctx, _class| {
            hud_theme.apply_to_egui_context(vctx);
            pointer_primary_down = vctx.input(|i| i.pointer.primary_down());
            vctx.data_mut(|d| d.remove::<Vec<egui::Rect>>(solid_id()));
            if !vctx.memory(|m| m.any_popup_open())
                && vctx.input_mut(|i| i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, Key::Escape))
            {
                if show_live_hud {
                    if self.state.can_cancel_dictation() {
                        if self.state.settings.active_cancel_hotkey() == qingyu_core::CustomHotkey::ESCAPE {
                            hud_actions.push(crate::hud::HudAction::CancelByKey);
                        }
                    } else if !self.state.capturing_hotkey {
                        hud_actions.push(crate::hud::HudAction::Cancel);
                    }
                } else if self.state.launcher == LauncherState::Expanded {
                    panel_actions.push(QuickPanelAction::SetLauncher(LauncherState::Compact));
                }
            }
            let bg_fill = if use_transparent {
                Color32::TRANSPARENT
            } else {
                hud_theme.hud_background
            };
            egui::CentralPanel::default()
                .frame(Frame::new().fill(bg_fill).inner_margin(pad))
                .show(vctx, |ui| {
                    let resp = ui
                        .vertical(|ui| {
                            if show_live_hud {
                                let bars = self.state.recorder.meter_bars();
                                let elapsed = self.state.recorder.elapsed_secs();
                                let warning = self.state.candidate_warning.as_ref().map(|(s, _)| s.as_str());
                                hud_actions.extend(render_hud_mode(
                                    ui,
                                    &hud_theme,
                                    self.state.logo_texture.as_ref(),
                                    &self.state.hud_mode,
                                    self.state.recording_action,
                                    &bars,
                                    elapsed,
                                    warning,
                                    true,
                                    true,
                                ));
                            } else if self.state.launcher == LauncherState::Expanded {
                                panel_actions.extend(render_quick_panel(ui, &hud_theme, &self.state, true, true, "desk_panel"));
                            } else {
                                panel_actions.extend(render_floating_launcher(
                                    ui,
                                    &hud_theme,
                                    &self.state,
                                    true,
                                    Some(&mut hud_actions),
                                ));
                            }
                        })
                        .response;
                    measured_size = resp.rect.size() + pad.sum();
                    if let Some((hwnd, at)) = pointer.filter(|_| !pointer_primary_down) {
                        let hollow = is_hollow(vctx, resp.rect, (at / vctx.pixels_per_point()).to_pos2());
                        set_click_through(hwnd, hollow);
                        if hollow {
                            // Look again soon, or the mouse would never be let back in.
                            vctx.request_repaint_after_for(std::time::Duration::from_millis(40), ViewportId::ROOT);
                        }
                    }
                });
        });

        let prev_editable = self.state.hud_last_editable;
        let size_changed = (measured_size - self.state.hud_last_size).length() > 2.0;
        let editable_changed = prev_editable != Some(editable) || !self.hud_hwnd_styled;
        if (size_changed || editable_changed) && !self.state.is_dragging_hud {
            self.state.hud_last_size = measured_size;
            let next_rect = compute_hud_rect(
                measured_size,
                mon.work_area,
                self.state.hud_position.as_ref(),
            );
            let (cmd_pos, cmd_size, (px, py, pw, ph)) = clamp_viewport_rect(
                next_rect.x,
                next_rect.y,
                measured_size.x as f64,
                measured_size.y as f64,
                mon.work_area,
                mon_scale,
            );
            ctx.send_viewport_cmd_to(vp_id, ViewportCommand::InnerSize(cmd_size));
            ctx.send_viewport_cmd_to(vp_id, ViewportCommand::OuterPosition(cmd_pos));
            self.hud_hwnd = find_own_window_by_title(HUD_TITLE);
            if let Some(hwnd) = self.hud_hwnd {
                if editable_changed {
                    apply_hud_window_style(hwnd, editable);
                    self.style_floating_window(hwnd, hud_theme.dark, border);
                    self.hud_border = Some(border);
                    self.hud_hwnd_styled = true;
                    self.state.hud_last_editable = Some(editable);
                }
                set_window_position_no_activate(hwnd, px, py, pw, ph, true);
                // Because `with_active(false)` stays constant and the HWND is reused across modes,
                // explicitly activate when becoming editable and hand focus back when returning to
                // passive while the HUD still owns the foreground.
                if editable && prev_editable != Some(true) {
                    let _ = TextInjector::activate_window(hwnd as usize);
                    // Call `activate_window` before `Focus` so winit skips its synthetic Alt once
                    // already foreground. For FocusMismatch, avoid `Focus` in case the user is
                    // actively typing in another window.
                    let is_focus_mismatch =
                        show_live_hud && matches!(self.state.hud_mode, HUDMode::FocusMismatch(_));
                    if !is_focus_mismatch {
                        ctx.send_viewport_cmd_to(vp_id, ViewportCommand::Focus);
                    }
                    self.suppress_hud_focus_restore_until = None;
                } else if prev_editable == Some(true) && !editable {
                    let suppress = self
                        .suppress_hud_focus_restore_until
                        .take()
                        .is_some_and(|until| until > std::time::Instant::now());
                    if !suppress && TextInjector::foreground_hwnd() == Some(hwnd as usize) {
                        if let Some(ext) = last_external_foreground_window() {
                            let _ = TextInjector::activate_window(ext);
                        }
                    }
                }
            } else if cfg!(not(windows)) {
                self.hud_hwnd_styled = true;
                self.state.hud_last_editable = Some(editable);
            }
        }

        // Same window, new state (e.g. transcribing -> error): keep the DWM border in step.
        if self.hud_hwnd_styled && self.hud_border.is_some_and(|b| b != border) {
            if let Some(hwnd) = find_own_window_by_title(HUD_TITLE) {
                self.style_floating_window(hwnd, hud_theme.dark, border);
                self.hud_border = Some(border);
            }
        }

        let started_drag = hud_actions
            .iter()
            .any(|a| matches!(a, crate::hud::HudAction::DragStarted(_)));
        apply_hud_actions(&mut self.state, hud_actions, Some(ctx));
        self.state.sync_pending_draft();
        if self.state.is_dragging_hud && !pointer_primary_down && !started_drag {
            self.state.is_dragging_hud = false;
            self.state.hud_drag_offset_phys = None;
        }
        self.apply_quick_panel_actions(ctx, panel_actions);
    }

    fn render_tray_viewport(&mut self, ctx: &egui::Context, theme: &crate::theme::Theme) {
        if !self.state.tray_popover_open {
            self.tray_hwnd_styled = false;
            self.tray_was_focused = false;
            self.tray_opened_at = None;
            return;
        }
        let opened_at = *self.tray_opened_at.get_or_insert_with(std::time::Instant::now);
        let use_transparent = cfg!(not(windows)) || self.clear_floats;
        let pad = if use_transparent { SHADOW_ROOM } else { Margin::ZERO };
        // Between the panel and the taskbar, the room for its shadow included.
        let gap = f64::from((12.0 - pad.bottomf()).max(0.0));
        let tray_theme = theme.with_floating_chrome(self.floating_chrome());
        let panel_w = tray_theme.quick_panel_width();
        let est_w = (self.tray_last_size.x.max(panel_w + pad.sum().x)).max(260.0);
        let est_h = self.tray_last_size.y.max(220.0);
        let (ax_phys, ay_phys) = self.state.tray_anchor;
        // The icon's screen, not the cursor's: the open panel must not follow the mouse.
        let mon = monitor_at(ax_phys, ay_phys);
        let scale = mon.scale_factor.max(1.0) as f64;
        let ax = ax_phys as f64 / scale;
        let ay = ay_phys as f64 / scale;
        let compute_tray_pos = |sz: egui::Vec2| -> (f64, f64) {
            let x = (ax - sz.x as f64 * 0.5)
                .clamp(mon.work_area.x + 8.0, (mon.work_area.right() - sz.x as f64 - 8.0).max(mon.work_area.x));
            let y = if ay > 0.0 && ay > mon.work_area.y + mon.work_area.height * 0.5 {
                (ay - sz.y as f64 - gap).max(mon.work_area.y + 8.0)
            } else {
                (mon.work_area.bottom() - sz.y as f64 - gap).max(mon.work_area.y + 8.0)
            };
            (x, y)
        };
        let (x, y) = compute_tray_pos(vec2(est_w, est_h));
        let (init_pos, init_size, _) =
            clamp_viewport_rect(x, y, est_w as f64, est_h as f64, mon.work_area, scale);

        let vp_id = ViewportId::from_hash_of("qingyu_tray");
        let builder = ViewportBuilder::default()
            .with_title(TRAY_TITLE)
            .with_decorations(false)
            .with_transparent(cfg!(not(windows)) || self.transparent_root)
            .with_taskbar(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(init_size)
            .with_position(init_pos);

        let mut panel_actions = Vec::new();
        let mut close_tray = false;
        let mut tray_focused: Option<bool> = None;
        let mut measured_size = vec2(est_w, est_h);

        ctx.show_viewport_immediate(vp_id, builder, |vctx, _class| {
            tray_theme.apply_to_egui_context(vctx);
            vctx.input(|i| {
                tray_focused = i.viewport().focused;
                if i.key_pressed(Key::Escape) || i.viewport().close_requested() {
                    close_tray = true;
                }
            });
            let bg_fill = if use_transparent {
                Color32::TRANSPARENT
            } else {
                tray_theme.hud_background
            };
            egui::CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(bg_fill)
                        .corner_radius(tray_theme.floating_radius(20))
                        .inner_margin(pad),
                )
                .show(vctx, |ui| {
                    let resp = ui
                        .vertical(|ui| {
                            panel_actions = render_quick_panel(ui, &tray_theme, &self.state, false, true, "tray_panel");
                        })
                        .response;
                    measured_size = resp.rect.size() + pad.sum();
                });
        });

        let size_changed = (measured_size - self.tray_last_size).length() > 2.0;
        if size_changed || !self.tray_hwnd_styled {
            self.tray_last_size = measured_size;
            let (nx, ny) = compute_tray_pos(measured_size);
            let (cmd_pos, cmd_size, (px, py, pw, ph)) = clamp_viewport_rect(
                nx,
                ny,
                measured_size.x as f64,
                measured_size.y as f64,
                mon.work_area,
                scale,
            );
            ctx.send_viewport_cmd_to(vp_id, ViewportCommand::InnerSize(cmd_size));
            ctx.send_viewport_cmd_to(vp_id, ViewportCommand::OuterPosition(cmd_pos));
            if let Some(hwnd) = find_own_window_by_title(TRAY_TITLE) {
                if !self.tray_hwnd_styled {
                    self.style_floating_window(hwnd, tray_theme.dark, tray_theme.floating_border());
                    let _ = TextInjector::activate_window(hwnd as usize);
                    ctx.send_viewport_cmd_to(vp_id, ViewportCommand::Focus);
                    self.tray_hwnd_styled = true;
                }
                set_window_position_no_activate(hwnd, px, py, pw, ph, true);
            } else if cfg!(not(windows)) {
                self.tray_hwnd_styled = true;
            }
        }

        if tray_focused == Some(true) {
            self.tray_was_focused = true;
        } else if self.tray_was_focused
            && tray_focused == Some(false)
            && opened_at.elapsed().as_millis() > 250
        {
            close_tray = true;
            self.state.tray_blur_closed_at = Some(std::time::Instant::now());
        }
        if close_tray {
            self.state.close_tray_popover();
        }
        self.apply_quick_panel_actions(ctx, panel_actions);
    }

    fn apply_quick_panel_actions(&mut self, ctx: &egui::Context, actions: Vec<QuickPanelAction>) {
        for act in actions {
            match act {
                QuickPanelAction::ToggleRecording => {
                    // Both panels take the foreground when they open, so name the window to go back
                    // to. The compact launcher never activates and keeps the current foreground.
                    let target = if self.state.tray_popover_open {
                        take_tray_captured_window()
                    } else if self.state.launcher == LauncherState::Expanded {
                        last_external_foreground_window()
                    } else {
                        None
                    };
                    self.state.close_tray_popover();
                    self.state.toggle_recording_into(target);
                }
                QuickPanelAction::CancelTranscribing => {
                    self.state.cancel_transcription();
                }
                QuickPanelAction::SetLauncher(next) => {
                    self.state.set_launcher(next);
                }
                QuickPanelAction::SetCommitDirect(direct) => {
                    self.state.settings.commit_style = if direct {
                        CommitStyle::DirectWithUndo
                    } else {
                        CommitStyle::CandidateBar
                    };
                    self.state.persist_settings();
                }
                QuickPanelAction::SetAIPolish(on) => {
                    let open_settings = self.state.toggle_ai_polish(on);
                    if open_settings {
                        self.state.open_main_tab = Some(crate::state::AppTab::Engines);
                        self.state.close_tray_popover();
                    }
                }
                QuickPanelAction::SetTranslation(language) => {
                    if self.state.choose_everyday_translation(language) { self.state.close_tray_popover(); }
                }
                QuickPanelAction::SetTone(tone) => {
                    if self.state.choose_everyday_tone(tone) { self.state.close_tray_popover(); }
                }
                QuickPanelAction::SelectEngine(mode) => {
                    let open_settings = self.state.select_quick_engine(mode);
                    if open_settings {
                        self.state.selected_tab = crate::state::AppTab::Engines;
                        self.state.close_tray_popover();
                        self.state.main_window_visible = true;
                        if self.state.hud_last_editable == Some(true) {
                            self.suppress_hud_focus_restore_until =
                                Some(std::time::Instant::now() + std::time::Duration::from_secs(1));
                        }
                        if cfg!(windows) {
                            if let Some(hwnd) = self.main_hwnd {
                                request_show_main_window(hwnd);
                            }
                            self.main_was_cloaked = false;
                        } else {
                            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                        }
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                    }
                }
                QuickPanelAction::OpenMain(tab) => {
                    if let Some(t) = tab {
                        self.state.selected_tab = t;
                    }
                    if self.state.launcher == LauncherState::Expanded {
                        self.state.launcher = LauncherState::Compact;
                    }
                    self.state.close_tray_popover();
                    self.state.main_window_visible = true;
                    if self.state.hud_last_editable == Some(true) {
                        self.suppress_hud_focus_restore_until =
                            Some(std::time::Instant::now() + std::time::Duration::from_secs(1));
                    }
                    if cfg!(windows) {
                        if let Some(hwnd) = self.main_hwnd {
                            request_show_main_window(hwnd);
                        }
                        self.main_was_cloaked = false;
                    } else {
                        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    }
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                QuickPanelAction::CopyHistory(id, text) => {
                    self.state.copy_history_item(id, &text);
                }
                QuickPanelAction::Quit => {
                    self.state.is_quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }

    fn step_preview_runner(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        let mut received_tag: Option<String> = None;

        for ev in events {
            if let egui::Event::Screenshot { user_data, image, .. } = ev {
                let tag = user_data
                    .data
                    .as_ref()
                    .and_then(|d| d.downcast_ref::<String>())
                    .cloned();
                if let (Some(tag), Some(ref pr)) = (tag, self.state.preview.as_ref()) {
                    let out_path = pr.output_dir.join(format!("{tag}.png"));
                    if let Err(err) = image::save_buffer(
                        &out_path,
                        image.as_raw(),
                        image.width() as u32,
                        image.height() as u32,
                        image::ColorType::Rgba8,
                    ) {
                        eprintln!("Failed to save preview {}: {err}", out_path.display());
                    } else {
                        received_tag = Some(tag);
                    }
                }
            }
        }

        let mut next_screen: Option<&'static str> = None;
        let mut finished = false;
        let mut send_shot: Option<&'static str> = None;

        if let Some(ref mut pr) = self.state.preview {
            if received_tag.as_deref() == Some(pr.active_screen) {
                pr.saved_count += 1;
                pr.current_index += 1;
                pr.settle_frames = 0;
                pr.screenshot_sent = false;
                if let Some(&sc) = pr.screens.get(pr.current_index) {
                    pr.active_screen = sc;
                    next_screen = Some(sc);
                } else {
                    finished = true;
                }
            } else if !pr.screenshot_sent {
                pr.settle_frames += 1;
                if pr.settle_frames >= 6 {
                    pr.screenshot_sent = true;
                    send_shot = Some(pr.active_screen);
                }
            }
        }

        if let Some(sc) = next_screen {
            self.state.prepare_preview_screen(sc);
            let sz = match self.state.preview {
                Some(ref pr) => pr.size_of(sc),
                None => PreviewRunner::desired_size(sc),
            };
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(sz));
        }
        if let Some(tag) = send_shot {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::new(tag.to_string())));
        }
        if finished {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_window_fits_small_and_scaled_screens() {
        // 1920x1080 at 100%.
        let (size, min) = fit_main_window(vec2(1920.0, 1032.0));
        assert_eq!((size, min), (MAIN_WINDOW_SIZE, MIN_WINDOW_SIZE));
        // 1366x768 at 100%, and 1920x1080 at 150% (1280x680 points).
        for area in [vec2(1366.0, 720.0), vec2(1280.0, 672.0), vec2(911.0, 480.0)] {
            let (size, min) = fit_main_window(area);
            assert!(size.x <= area.x && size.y + 32.0 <= area.y, "{size:?} in {area:?}");
            assert!(min.x <= size.x && min.y <= size.y, "{min:?} vs {size:?}");
        }
    }

    #[test]
    fn hud_viewport_never_mutates_with_active() {
        let src = include_str!("main.rs").replace("\r\n", "\n");
        let start = src.find("fn render_hud_viewport(").expect("render_hud_viewport");
        let end = src.find("fn render_tray_viewport(").expect("render_tray_viewport");
        let body = &src[start..end];
        assert!(body.contains(".with_active(false)"));
        assert!(!body.contains(".with_active(editable)"));
        assert!(!body.contains(".with_active(true)"));
    }
}
