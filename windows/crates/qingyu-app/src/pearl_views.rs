//! What is built around the ball: the stage on the first page and in the panel, what stands on the desktop while
//! somebody speaks, and the eight pearls to choose from. The sizes are those of PearlViews.swift on the Mac.
use egui::{
    pos2, text::LayoutJob, vec2, Align, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Pos2, Rect, Response, RichText, Sense, Shape, TextFormat,
    Ui,
};
use qingyu_core::{ui_text, AppPalette, DictationAction, EngineLocation, InterfaceLanguage, PearlColour, RecordingLook};

use crate::hud::{action_badge, attach_hud_drag, attach_hud_drag_to_response, format_elapsed, HudAction};
use crate::icons::{draw_icon, icon_for_location, Icon};
use crate::pearl::{ball, Ball, Voice};
use crate::porcelain::{capsule, glow, mark_dot, porcelain};
use crate::state::{AppState, HUDMode};
use crate::theme::{with_alpha, FloatingChrome, Theme, TypeScale};
use crate::widgets::{hairline_divider, icon_button, section_card, text_width, title_row, wrapped_height, HintExt};

pub fn voice_of(state: &AppState) -> Voice {
    match state.hud_mode {
        HUDMode::Recording { .. } => Voice::Listening,
        HUDMode::Transcribing { .. } => Voice::Working,
        _ if state.recorder.is_recording() => Voice::Listening,
        _ => Voice::Quiet,
    }
}

/// 0 in a quiet room, 1 for a loud voice. The recorder's own meter never goes below a tenth.
pub fn loudness(bars: &[f32]) -> f32 {
    ((bars.last().copied().unwrap_or(0.0) - 0.16) / 0.72).clamp(0.0, 1.0)
}

/// What moves the ball while a dictation runs.
pub fn live_ball(state: &AppState, radius: f32, y: f32) -> Ball {
    let voice = voice_of(state);
    let loudness = if voice == Voice::Listening { loudness(&state.recorder.meter_bars()) } else { 0.0 };
    Ball { voice, loudness, ..Ball::new(radius, y) }
}

fn caption(state: &AppState, compact: bool) -> String {
    ui_text(match state.hud_mode {
        HUDMode::Recording { .. } => "正在听，点一下结束",
        HUDMode::Transcribing { is_polishing: true, .. } => if compact { "取消润色" } else { "正在润色" },
        HUDMode::Transcribing { .. } => if compact { "取消识别" } else { "正在识别" },
        _ if state.recorder.is_recording() => "正在听，点一下结束",
        _ => "点一下说话",
    })
}

/// Nothing but the ball. It is the button: on the first page for the practice area, in the panel for every app.
/// `bleed`: how far the waves may run beyond the space this takes.
pub fn stage(ui: &mut Ui, theme: &Theme, state: &AppState, compact: bool, bleed: f32) -> Response {
    let (radius, y, reach, height, gap, bottom) =
        if compact { (40.0, 48.0, 1.15, 164.0, 5.0, 6.0) } else { (58.0, 72.0, 2.1, 226.0, 8.0, 8.0) };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let around = rect.expand2(vec2(bleed, 0.0));
    // The ball and its words, not the empty space at their sides.
    let target = Rect::from_center_size(rect.center(), vec2(rect.width().min(360.0), rect.height()));
    let recording = state.recorder.is_recording();
    let resp = ui.interact(target, ui.id().with(("pearl_stage", compact)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let action = ui_text(if recording { "结束听写" } else { "开始听写" });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &action));

    let wide = ui.painter().with_clip_rect(ui.clip_rect().intersect(around.expand2(vec2(0.0, 6.0))));
    let mut floor = ui.new_child(egui::UiBuilder::new().max_rect(around));
    floor.set_clip_rect(wide.clip_rect());
    ball(&floor, theme, ("stage", compact), around, Ball { reach, ..live_ball(state, radius, y) });

    let p = ui.painter();
    let spread = match (qingyu_core::resolved_interface_language(), compact) {
        (InterfaceLanguage::ZhHans, true) => 2.0,
        (InterfaceLanguage::ZhHans, false) => 4.0,
        _ => 0.0,
    };
    let words = p.layout_job(LayoutJob::single_section(
        caption(state, compact),
        TextFormat { extra_letter_spacing: spread, ..TextFormat::simple(theme.font(if compact { TypeScale::Action } else { TypeScale::Body }), theme.ink_secondary) },
    ));
    let key = p.layout_no_wrap(state.settings.hotkey_title(), theme.font(TypeScale::Caption), theme.ink_secondary);
    let (note, note_ink) = if state.hotkey_registration_failed { ("快捷键不可用", theme.warning) } else { ("在别的应用里按这个键", theme.ink_tertiary) };
    // The panel has a line of its own for a key that does not work.
    let note = (!compact).then(|| p.layout_no_wrap(ui_text(note), theme.font(TypeScale::Caption), note_ink));

    let key_size = vec2(key.size().x + 16.0, (key.size().y + 5.0).max(22.0));
    let line_w = key_size.x + note.as_ref().map_or(0.0, |n| 7.0 + n.size().x);
    let line = rect.bottom() - bottom - key_size.y * 0.5;
    // The space after the last character is not part of the word.
    p.galley(pos2(rect.center().x - (words.size().x - spread) * 0.5, line - key_size.y * 0.5 - gap - words.size().y), words, theme.ink_secondary);
    let key_rect = Rect::from_min_size(pos2(rect.center().x - line_w * 0.5, line - key_size.y * 0.5), key_size);
    p.add(porcelain(p, theme, key_rect, CornerRadius::same(6)));
    p.galley(key_rect.center() - key.size() * 0.5, key, theme.ink_secondary);
    if let Some(note) = note {
        p.galley(pos2(key_rect.right() + 7.0, line - note.size().y * 0.5), note, note_ink);
    }
    resp
}

/// On the desktop while somebody speaks, and until the words are there.
pub struct Recording<'a> {
    pub voice: Voice,
    pub title: &'a str,
    pub elapsed: Option<f32>,
    pub action: Option<DictationAction>,
    pub location: EngineLocation,
    pub hint: &'a str,
    pub loudness: f32,
    pub is_desktop: bool,
    pub interactive: bool,
}

pub fn recording(ui: &mut Ui, theme: &Theme, what: &Recording, actions: &mut Vec<HudAction>) {
    match theme.recording_look {
        RecordingLook::Bar => recording_bar(ui, theme, what, true, actions),
        RecordingLook::Ball => recording_ball(ui, theme, what, actions),
    }
}

impl Recording<'_> {
    fn ball(&self, radius: f32, y: f32) -> Ball {
        // Examples on a page stand still.
        Ball { voice: self.voice, loudness: self.loudness, still: !self.interactive, ..Ball::new(radius, y) }
    }

    /// Title, time and what else the key will do. The text can be dragged.
    fn words(&self, ui: &mut Ui, theme: &Theme, big: bool, actions: &mut Vec<HudAction>) {
        let resp = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.style_mut().interaction.selectable_labels = false;
                ui.label(RichText::new(self.title).font(theme.font(if big { TypeScale::Body } else { TypeScale::Note })).color(theme.ink));
                if let Some(elapsed) = self.elapsed {
                    let font = theme.font(if big { TypeScale::Action } else { TypeScale::Note });
                    let time = format_elapsed(elapsed);
                    // As wide as with noughts, or the bar would tremble ten times a second.
                    let steady: String = time.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
                    let width = text_width(ui, &steady, font.clone()).ceil() + 1.0;
                    ui.add_space(9.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(width, ui.spacing().interact_size.y), Sense::hover());
                    ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, time, font, theme.ink_tertiary);
                }
                if let Some(action) = self.action {
                    ui.add_space(11.0);
                    action_badge(ui, theme, action);
                }
            })
            .response;
        if self.is_desktop && self.interactive {
            attach_hud_drag(ui, resp.rect, Id::new("hud_pearl_words_drag"), true, actions);
        }
    }

    /// Where the voice goes, and the way out.
    fn tail(&self, ui: &mut Ui, theme: &Theme, gap: f32, cross: f32, actions: &mut Vec<HudAction>) {
        ui.add_space(gap);
        let ink = if self.location == EngineLocation::Cloud { theme.warning } else { theme.ink_tertiary };
        draw_icon(ui, icon_for_location(self.location), 13.0, ink).hint(self.hint);
        let hint = ui_text(if self.voice == Voice::Listening { "取消录音" } else { "取消" });
        let clicked = icon_button(ui, theme, Icon::X, cross, 13.0, theme.ink_tertiary, Color32::TRANSPARENT, true, &hint).clicked();
        if clicked && self.interactive {
            actions.push(HudAction::Cancel);
        }
    }
}

/// A slim bar. The ball takes the place of logo and meter.
fn recording_bar(ui: &mut Ui, theme: &Theme, what: &Recording, with_done: bool, actions: &mut Vec<HudAction>) {
    let painted = theme.floating_chrome == FloatingChrome::Painted;
    let done = with_done && what.voice == Voice::Listening;
    let ground = ui.painter().add(Shape::Noop);
    let margin = Margin { left: 4, right: if done { 8 } else { 5 }, top: 2, bottom: 2 };
    let frame = if painted {
        Frame::new()
    } else {
        Frame::new().fill(theme.hud_background).stroke(theme.floating_stroke(theme.floating_border())).corner_radius(theme.floating_radius(24))
    };
    let shown = frame.inner_margin(margin).show(ui, |ui| {
        ui.spacing_mut().interact_size.y = 44.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (at, resp) = ui.allocate_exact_size(vec2(50.0, 44.0), Sense::click_and_drag());
            ball(ui, theme, "bar", at, Ball { ripples: false, ..what.ball(14.0, 21.5) });
            if what.is_desktop && what.interactive {
                attach_hud_drag_to_response(ui, &resp, Id::new("hud_pearl_drag"), actions);
            }
            what.words(ui, theme, true, actions);
            what.tail(ui, theme, 12.0, 34.0, actions);
            if done && done_button(ui, theme).clicked() && what.interactive {
                actions.push(HudAction::StopRecording);
            }
        });
    });
    if painted {
        let rect = shown.response.rect;
        ui.painter().set(ground, porcelain(ui.painter(), theme, rect, capsule(rect)));
    }
}

fn done_button(ui: &mut Ui, theme: &Theme) -> Response {
    let words = ui.painter().layout_no_wrap(ui_text("完成"), theme.font_bold(TypeScale::Action), theme.primary_ink());
    let (rect, resp) = ui.allocate_exact_size(vec2(words.size().x + 30.0, (words.size().y + 12.0).max(32.0)), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    p.add(glow(p, theme, rect, capsule(rect), 1.0));
    if resp.hovered() {
        p.rect_filled(rect, capsule(rect), with_alpha(theme.ink, if resp.is_pointer_button_down_on() { 0.10 } else { 0.05 }));
    }
    p.galley(rect.center() - words.size() * 0.5, words, theme.primary_ink());
    resp
}

/// Nothing but the ball. A click on it ends the recording; what there is to know stands below.
fn recording_ball(ui: &mut Ui, theme: &Theme, what: &Recording, actions: &mut Vec<HudAction>) {
    // Where the window cannot be see-through, the ball lies on a small card of the system's shape.
    let painted = theme.floating_chrome == FloatingChrome::Painted;
    let (size, y) = if painted { (vec2(300.0, 122.0), 52.0) } else { (vec2(248.0, 106.0), 48.0) };
    let frame = if painted {
        Frame::new()
    } else {
        Frame::new()
            .fill(theme.hud_background)
            .stroke(theme.floating_stroke(theme.floating_border()))
            .corner_radius(theme.floating_radius(20))
            .inner_margin(Margin { bottom: 7, ..Margin::ZERO })
    };
    // The line below is laid out from the left, so its width of last time says where it begins.
    let width_id = ui.id().with("pearl_line");
    let line_w: f32 = ui.data(|d| d.get_temp(width_id)).unwrap_or(150.0);
    frame.show(ui, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let width = size.x.max(line_w + if painted { 0.0 } else { 16.0 });
            ui.set_width(width);
            let (rect, _) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
            ball(ui, theme, "alone", rect, Ball { reach: 0.8, ..what.ball(34.0, y) });
            let touch = Rect::from_center_size(pos2(rect.center().x, rect.top() + y), vec2(88.0, 88.0));
            let resp = ui.interact(touch, Id::new(("hud_pearl_ball", ui.id())), Sense::click_and_drag());
            let done = what.voice == Voice::Listening;
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, done, if done { ui_text("结束听写") } else { what.title.to_owned() }));
            let resp = if done { resp.on_hover_cursor(CursorIcon::PointingHand).hint(ui_text("正在听，点一下结束")) } else { resp };
            let dragged = what.is_desktop && what.interactive && attach_hud_drag_to_response(ui, &resp, Id::new("hud_pearl_drag"), actions);
            if resp.clicked() && done && what.interactive && !dragged {
                actions.push(HudAction::StopRecording);
            }

            ui.horizontal(|ui| {
                ui.add_space(((width - line_w) * 0.5).max(0.0));
                let ground = ui.painter().add(Shape::Noop);
                let line = Frame::new().inner_margin(Margin { left: 13, right: 2, top: 1, bottom: 1 }).show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = 28.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        what.words(ui, theme, false, actions);
                        what.tail(ui, theme, 9.0, 28.0, actions);
                    });
                });
                let line = line.response.rect;
                if painted && what.is_desktop {
                    // Beside the ball there is nothing but its waves.
                    ui.data_mut(|d| d.insert_temp(crate::solid_id(), vec![touch, line]));
                }
                if painted {
                    ui.painter().set(ground, porcelain(ui.painter(), theme, line, capsule(line)));
                }
                if (line.width() - line_w).abs() > 0.5 {
                    ui.data_mut(|d| d.insert_temp(width_id, line.width()));
                    ui.ctx().request_discard("line below the ball changed");
                }
            });
        });
    });
}

/// The eight pearls to choose from, and what they look like while somebody speaks.
pub fn gallery(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    section_card(ui, theme, 18, |ui| {
        let width = ui.available_width();
        ui.spacing_mut().item_spacing.y = 8.0;
        let note = ui_text("和手机版同一颗珠，八种颜色");
        let note_font = theme.font(TypeScale::Note);
        let note_w = text_width(ui, &note, note_font.clone());
        title_row(ui, theme, None, &ui_text("珠"), vec2(note_w, 18.0), |ui| {
            ui.label(RichText::new(note).font(note_font).color(theme.ink_tertiary));
        });

        const GAP: f32 = 4.0;
        let columns = if width < 640.0 { 4 } else { 8 };
        let tile_w = ((width - GAP * (columns - 1) as f32) / columns as f32).floor();
        let chosen = (state.settings.palette == AppPalette::Pearl).then_some(state.settings.pearl);
        for row in PearlColour::ALL.chunks(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for &colour in row {
                    let of = Theme { pearl: colour, ..*theme };
                    let clicked = tile(ui, theme, ("pearl", colour.index()), &colour.title(), chosen == Some(colour), vec2(tile_w, 84.0), |ui, rect| {
                        ball(ui, &of, ("gallery", colour.index()), rect, Ball { ripples: false, still: true, ..Ball::new(27.0, 40.0) });
                    });
                    if clicked && chosen != Some(colour) {
                        state.settings.palette = AppPalette::Pearl;
                        state.settings.pearl = colour;
                        state.persist_settings();
                    }
                }
            });
        }
        if !theme.is_pearl() {
            return;
        }

        ui.add_space(4.0);
        hairline_divider(ui, theme.border);
        ui.add_space(2.0);
        ui.label(RichText::new(ui_text("说话时桌面上显示")).font(theme.font_bold(TypeScale::Action)).color(theme.ink_secondary));
        let tile_w = ((width - 8.0) * 0.5).floor();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for look in RecordingLook::ALL {
                let on = state.settings.recording_look == look;
                let clicked = tile(ui, theme, ("recording_look", look.title()), &look.title(), on, vec2(tile_w, 168.0), |ui, rect| example(ui, theme, look, rect));
                if clicked && !on {
                    state.settings.recording_look = look;
                    state.persist_settings();
                }
            }
        });
    });
}

/// One look in the middle of `rect`.
fn example(ui: &mut Ui, theme: &Theme, look: RecordingLook, rect: Rect) {
    let title = ui_text("正在听");
    let what = Recording {
        voice: Voice::Listening, title: &title, elapsed: Some(3.4), action: None, location: EngineLocation::Local, hint: "", loudness: 0.6, is_desktop: false, interactive: false,
    };
    let size_id = Id::new(("recording_example", look.title()));
    let size: egui::Vec2 = ui.data(|d| d.get_temp(size_id)).unwrap_or(vec2(300.0, 48.0));
    let at = Rect::from_center_size(rect.center(), size);
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(Layout::top_down(Align::LEFT)));
    let theme = Theme { recording_look: look, ..*theme };
    match look {
        // Without its button where the page is too narrow for all of it.
        RecordingLook::Bar => recording_bar(&mut inner, &theme, &what, rect.width() > 330.0, &mut Vec::new()),
        RecordingLook::Ball => recording_ball(&mut inner, &theme, &what, &mut Vec::new()),
    }
    let used = inner.min_rect().size();
    if (used - size).length() > 0.5 {
        ui.data_mut(|d| d.insert_temp(size_id, used));
        ui.ctx().request_discard("example measured");
    }
}

/// Something to choose, with its name below. The chosen one lies in a shade and has a dot.
fn tile(ui: &mut Ui, theme: &Theme, id: impl std::hash::Hash, title: &str, on: bool, picture: egui::Vec2, show: impl FnOnce(&mut Ui, Rect)) -> bool {
    let font = if on { theme.font_bold(TypeScale::Action) } else { theme.font(TypeScale::Action) };
    let name_h = wrapped_height(ui, "Ag", font.clone(), f32::INFINITY);
    let (rect, _) = ui.allocate_exact_size(vec2(picture.x, picture.y + 2.0 + name_h + 10.0), Sense::hover());
    let ground = ui.painter().add(Shape::Noop);
    show(ui, Rect::from_min_size(rect.min, picture));
    // Above what the picture may contain.
    let resp = ui.interact(rect, ui.id().with(("pearl_tile", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, title));
    let p = ui.painter();
    if on || resp.hovered() {
        p.set(ground, egui::epaint::RectShape::filled(rect, CornerRadius::same(14), with_alpha(theme.ink, if on { 0.05 } else { 0.03 })));
    }
    let ink = if on { theme.ink } else { theme.ink_secondary };
    let dot = if on { 10.0 } else { 0.0 };
    let words = crate::widgets::elided_galley(p, title, font, ink, rect.width() - 8.0 - dot);
    let left = rect.center().x - (words.size().x + dot) * 0.5;
    let middle = rect.bottom() - 10.0 - name_h * 0.5;
    if on {
        mark_dot(p, theme, pos2(left, middle));
    }
    p.galley(Pos2::new(left + dot, middle - words.size().y * 0.5), words, ink);
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick_panel::{render_floating_launcher, QuickPanelAction};
    use crate::state::PreviewConfig;
    use egui::{Event, Modifiers, PointerButton};

    /// Something that floats on the desktop, at a fixed place in an empty window.
    struct Desk {
        ctx: egui::Context,
        time: f64,
    }

    impl Desk {
        fn new() -> Self {
            let ctx = egui::Context::default();
            let mut fonts = egui::FontDefinitions::default();
            let prop = fonts.families[&egui::FontFamily::Proportional].clone();
            fonts.families.insert(egui::FontFamily::Name(crate::theme::FONT_BOLD.into()), prop);
            ctx.set_fonts(fonts);
            Self { ctx, time: 0.0 }
        }

        /// The place it takes, and the words on it.
        fn frame(&mut self, events: Vec<Event>, show: &mut dyn FnMut(&mut Ui)) -> (Rect, Vec<(String, Rect)>) {
            self.time += 0.2;
            let input = egui::RawInput { events, time: Some(self.time), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 400.0))), ..Default::default() };
            let mut rect = Rect::NOTHING;
            let output = self.ctx.run(input, |ctx| {
                egui::Area::new(Id::new("desk")).fixed_pos(pos2(20.0, 20.0)).show(ctx, |ui| rect = ui.vertical(|ui| show(ui)).response.rect);
            });
            let mut words = Vec::new();
            for shape in output.shapes {
                collect(&shape.shape, &mut words);
            }
            assert!(!words.iter().any(|(t, _)| t.contains("use of widget ID")), "two widgets share an ID");
            (rect, words)
        }

        fn drag(&mut self, from: Pos2, to: Pos2, show: &mut dyn FnMut(&mut Ui)) {
            let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            for events in [vec![Event::PointerMoved(from)], vec![button(from, true)], vec![Event::PointerMoved(to)], vec![button(to, false)], vec![Event::PointerGone]] {
                self.frame(events, show);
            }
        }
    }

    fn collect(shape: &Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
            Shape::Text(t) => out.push((t.galley.job.text.clone(), t.galley.rect.translate(t.pos.to_vec2()))),
            _ => {}
        }
    }

    fn pearl_theme(look: RecordingLook, chrome: FloatingChrome) -> Theme {
        Theme { recording_look: look, floating_chrome: chrome, ..Theme::new(AppPalette::Pearl, PearlColour::Sea, false) }
    }

    /// Clicks (or drags) at a place on the bar or the ball and returns what it asks for.
    fn press(theme: &Theme, voice: Voice, at: impl Fn(Rect, &[(String, Rect)]) -> Pos2, by: egui::Vec2) -> Vec<HudAction> {
        let mut desk = Desk::new();
        let mut actions = Vec::new();
        let listening = voice == Voice::Listening;
        let what = Recording {
            voice,
            title: if listening { "正在听" } else { "识别中…" },
            elapsed: listening.then_some(3.4),
            action: None,
            location: EngineLocation::Local,
            hint: "",
            loudness: 0.5,
            is_desktop: true,
            interactive: true,
        };
        let mut show = |ui: &mut Ui| recording(ui, theme, &what, &mut actions);
        desk.frame(vec![], &mut show);
        let (rect, words) = desk.frame(vec![], &mut show);
        let from = at(rect, &words);
        desk.drag(from, from + by, &mut show);
        actions
    }

    #[test]
    fn the_lone_ball_ends_a_dictation_and_can_be_moved() {
        for chrome in [FloatingChrome::Painted, FloatingChrome::Dwm, FloatingChrome::Square] {
            let theme = pearl_theme(RecordingLook::Ball, chrome);
            let ball = |rect: Rect, _: &[(String, Rect)]| pos2(rect.center().x, rect.top() + 50.0);
            let click = egui::Vec2::ZERO;
            assert!(matches!(press(&theme, Voice::Listening, ball, click)[..], [HudAction::StopRecording]), "{chrome:?}");
            assert!(press(&theme, Voice::Working, ball, click).is_empty(), "{chrome:?}: there is nothing to end any more");
            // The cross is the last thing on the line below.
            let cross = |rect: Rect, words: &[(String, Rect)]| {
                let line = words.iter().map(|(_, r)| *r).reduce(|a, b| a.union(b)).unwrap();
                assert!(line.top() > rect.top() + 96.0, "the words stand below the ball");
                pos2(line.right() + 9.0 + 13.0 + 14.0, line.center().y)
            };
            assert!(matches!(press(&theme, Voice::Listening, cross, click)[..], [HudAction::Cancel]), "{chrome:?}");
            assert!(matches!(press(&theme, Voice::Working, cross, click)[..], [HudAction::Cancel]), "{chrome:?}");
            let moved = press(&theme, Voice::Listening, ball, vec2(60.0, 10.0));
            assert!(matches!(moved.first(), Some(HudAction::DragStarted(_))) && !moved.iter().any(|a| matches!(a, HudAction::StopRecording)), "{moved:?}");
        }
    }

    #[test]
    fn beside_the_ball_the_mouse_reaches_what_lies_behind() {
        let shown = |look, chrome| {
            let theme = pearl_theme(look, chrome);
            let what = Recording { voice: Voice::Listening, title: "正在听", elapsed: Some(3.4), action: None, location: EngineLocation::Local, hint: "", loudness: 0.5, is_desktop: true, interactive: true };
            let mut desk = Desk::new();
            let mut show = |ui: &mut Ui| recording(ui, &theme, &what, &mut Vec::new());
            desk.frame(vec![], &mut show);
            let (rect, words) = desk.frame(vec![], &mut show);
            let hit = |p: Pos2| !crate::is_hollow(&desk.ctx, rect, p);
            let y = rect.top() + rect.height() * 0.4;
            (hit(pos2(rect.center().x, y)), hit(words[0].1.center()), hit(pos2(rect.left() + 30.0, y)), hit(pos2(rect.right() - 30.0, y)))
        };
        assert_eq!(shown(RecordingLook::Ball, FloatingChrome::Painted), (true, true, false, false));
        // A card and a bar have no holes.
        assert_eq!(shown(RecordingLook::Ball, FloatingChrome::Dwm), (true, true, true, true));
        assert!(shown(RecordingLook::Bar, FloatingChrome::Painted).2);
    }

    #[test]
    fn the_bar_has_a_button_to_finish_and_can_be_moved_by_its_ball() {
        for chrome in [FloatingChrome::Painted, FloatingChrome::Dwm] {
            let theme = pearl_theme(RecordingLook::Bar, chrome);
            let word = |text: &'static str| move |_: Rect, words: &[(String, Rect)]| words.iter().find(|(t, _)| *t == ui_text(text)).expect(text).1.center();
            assert!(matches!(press(&theme, Voice::Listening, word("完成"), egui::Vec2::ZERO)[..], [HudAction::StopRecording]));
            let ball = |rect: Rect, _: &[(String, Rect)]| pos2(rect.left() + 28.0, rect.center().y);
            assert!(press(&theme, Voice::Listening, ball, egui::Vec2::ZERO).is_empty(), "the bar has a button for that");
            assert!(matches!(press(&theme, Voice::Working, ball, vec2(60.0, 0.0)).first(), Some(HudAction::DragStarted(_))));
        }
    }

    #[test]
    fn the_ball_on_the_desktop_starts_a_dictation_and_the_name_opens_the_panel() {
        let dir = std::env::temp_dir().join(format!("qingyu-ui-test-{}", uuid::Uuid::new_v4().simple()));
        let cfg = PreviewConfig { dark: false, language: InterfaceLanguage::ZhHans, palette: AppPalette::Pearl, pearl: PearlColour::Jade, page_height: None };
        let state = AppState::new(Some(dir), Some(cfg), false);
        let theme = state.theme();
        assert!(theme.is_pearl());
        let press = |x: fn(Rect) -> f32| {
            let mut desk = Desk::new();
            let (mut actions, mut drags) = (Vec::new(), Vec::new());
            let mut show = |ui: &mut Ui| actions.extend(render_floating_launcher(ui, &theme, &state, true, Some(&mut drags)));
            desk.frame(vec![], &mut show);
            let (rect, words) = desk.frame(vec![], &mut show);
            assert_eq!(words.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(), [ui_text("清语")]);
            let at = pos2(x(rect), rect.center().y);
            desk.drag(at, at, &mut show);
            actions
        };
        assert!(matches!(press(|r| r.left() + 32.0)[..], [QuickPanelAction::ToggleRecording]));
        assert!(matches!(press(|r| r.right() - 30.0)[..], [QuickPanelAction::SetLauncher(crate::state::LauncherState::Expanded)]));
    }

    #[test]
    fn a_quiet_room_leaves_the_ball_alone() {
        assert_eq!(loudness(&[]), 0.0);
        assert_eq!(loudness(&[0.9, 0.1]), 0.0, "only the latest sound counts, and a tenth is silence");
        assert!((0.4..0.6).contains(&loudness(&[0.5])));
        assert_eq!(loudness(&[1.0]), 1.0);
    }
}
