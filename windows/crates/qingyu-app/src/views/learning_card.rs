use egui::{pos2, vec2, Align, CornerRadius, CursorIcon, Id, Layout, Rect, Sense, Ui};
use qingyu_core::{ui_text, ui_text_fmt, LearnedCorrection, LearnedState, LexiconDoubt};

use crate::icons::{draw_icon, paint_icon, Icon};
use crate::state::{AppState, LexiconFold};
use crate::theme::{Theme, TypeScale};
use crate::widgets::{
    centered_row, elided_galley, elided_line, fold_row, row_divider, section_card, set_button_row_height, styled_button, switch_row_with_tip, text_width,
    ButtonStyle, ROW_INSET,
};

const PAD_X: f32 = 16.0;
const WORD_W: f32 = 150.0;

/// Keep optional suggestions out of the normal learning flow.
pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let recent: Vec<_> =
        state.learned.iter().filter(|i| i.state == LearnedState::Learned).take(6).cloned().collect();
    section_card(ui, theme, 0, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        let settings = &mut state.settings;
        let mut changed = false;
        let mut row = |ui: &mut Ui, id, icon, name, note, tip: &str, on: &mut bool| {
            changed |= switch_row_with_tip(ui, theme, id, icon, &ui_text(name), &ui_text(note), &ui_text(tip), on);
        };
        row(ui, "learn_from_edits", Icon::Wand, "我改过的词自动记住", "上屏后留意约一分钟，密码框和隐私应用不读",
            "上屏后留意约一分钟。开着 AI 润色时，只把改动的词发给它判断要不要记。密码框和隐私应用不读。", &mut settings.learn_from_edits);
        let undone = lately(ui, theme, &recent);
        row_divider(ui, theme);
        row(ui, "fix_sound_alikes", Icon::Waveform, "读音很像的词直接改对", "对照词库，每处都能撤销",
            "对照词库里的词，每处都能撤销。听成常见词的，开着 AI 润色时由它看整句判断。", &mut settings.fix_sound_alikes);
        if settings.fix_sound_alikes {
            row_divider(ui, theme);
            row(ui, "window_context", Icon::TextCursor, "参考当前窗口",
                "在本机对照前文，区分人名和术语", "在本机对照前文和可见文字，区分词库里的人名和术语。", &mut settings.use_window_context);
        }
        row_divider(ui, theme);
        row(ui, "fuzzy_pinyin", Icon::Swap, "模糊音匹配", "z 和 zh、in 和 ing、n 和 l 算同一个音", "", &mut settings.enable_fuzzy_pinyin);
        row_divider(ui, theme);
        row(ui, "associations", Icon::AlignLeft, "中文联想与续写", "只在确认浮窗里出现", "", &mut settings.enable_associations);
        row_divider(ui, theme);
        row(ui, "homophone_hints", Icon::Suggest, "同音纠错建议", "只在确认浮窗里出现", "", &mut settings.enable_homophone_hints);
        row_divider(ui, theme);
        row(ui, "learn_chosen_homophones", Icon::Lexicon, "选过的同音建议记进词库", "下次直接写对", "", &mut settings.learn_chosen_homophones);
        if !state.doubts.is_empty() {
            row_divider(ui, theme);
            let open = state.lexicon_open.contains(&LexiconFold::Suggestions);
            if fold_row(ui, theme, Icon::HelpCircle, &ui_text("其他纠错建议（可选）"), Some(state.doubts.len()), "", open) {
                state.toggle_lexicon_fold(LexiconFold::Suggestions);
            }
            if open {
                let mut choice = None;
                for doubt in &state.doubts {
                    row_divider(ui, theme);
                    if let Some(accept) = doubt_row(ui, theme, doubt) { choice = Some((doubt.clone(), accept)); }
                }
                if let Some((doubt, accept)) = choice { state.resolve_doubt(&doubt, accept); }
            }
        }
        if changed {
            if !state.settings.learn_from_edits {
                state.forget_edits();
            }
            state.persist_settings();
        }
        if let Some(item) = undone {
            state.undo_learned(item);
        }
    });
}

/// Belongs to the line above it, so nothing divides them. As many as one line holds, the latest first.
fn lately<'a>(ui: &mut Ui, theme: &Theme, recent: &'a [LearnedCorrection]) -> Option<&'a LearnedCorrection> {
    if recent.is_empty() {
        return None;
    }
    let mut undone = None;
    let height = chip_height(theme);
    let width = ui.available_width();
    ui.add_space(-4.0);
    centered_row(ui, width, height, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_space(ROW_INSET);
        elided_line(ui, &ui_text("最近记住"), theme.font(TypeScale::Note), theme.ink_tertiary, WORD_W);
        ui.add_space(3.0);
        for item in recent {
            if chip_width(ui, theme, item) > ui.available_width() - PAD_X {
                break;
            }
            if learned_chip(ui, theme, item) {
                undone = Some(item);
            }
        }
    });
    ui.add_space(11.0);
    undone
}

fn chip_width(ui: &Ui, theme: &Theme, item: &LearnedCorrection) -> f32 {
    let part = |text: &str, font| text_width(ui, text, font).min(WORD_W);
    part(&item.from, theme.font(TypeScale::Action)) + part(&item.to, theme.font_bold(TypeScale::Action)) + 40.0 + chip_height(theme)
}

fn chip_height(theme: &Theme) -> f32 {
    (theme.size(TypeScale::Action) + 13.0).round()
}

/// Painted in one piece, so that a chip moves to the next line as a whole. Returns `true` when it is taken back.
fn learned_chip(ui: &mut Ui, theme: &Theme, item: &LearnedCorrection) -> bool {
    const ARROW: f32 = 12.0;
    let h = chip_height(theme);
    let from = elided_galley(ui.painter(), &item.from, theme.font(TypeScale::Action), theme.ink_secondary, WORD_W);
    let to = elided_galley(ui.painter(), &item.to, theme.font_bold(TypeScale::Action), theme.ink, WORD_W);
    let w = 11.0 + from.size().x + 5.0 + ARROW + 5.0 + to.size().x + 2.0 + h;
    let (rect, _) = ui.allocate_exact_size(vec2(w.ceil(), h), Sense::hover());
    let close = Rect::from_min_max(pos2(rect.right() - h, rect.top()), rect.max);
    let resp = ui
        .interact(close, Id::new(("undo_learned", item.id)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(ui_text("撤销，以后也不再学"));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same((h * 0.5) as u8), theme.accent_soft);
        let y = rect.center().y;
        let mut x = rect.left() + 11.0;
        let from_w = from.size().x;
        p.galley(pos2(x, y - from.size().y * 0.5), from, theme.ink_secondary);
        x += from_w + 5.0;
        let arrow = Rect::from_center_size(pos2(x + ARROW * 0.5, y), vec2(ARROW, ARROW));
        paint_icon(p, arrow, Icon::ArrowRight, theme.ink_tertiary);
        x += ARROW + 5.0;
        p.galley(pos2(x, y - to.size().y * 0.5), to, theme.ink);
        let color = if resp.hovered() { theme.ink } else { theme.ink_tertiary };
        paint_icon(p, Rect::from_center_size(close.center(), vec2(11.0, 11.0)), Icon::X, color);
    }
    resp.clicked()
}

fn doubt_row(ui: &mut Ui, theme: &Theme, doubt: &LexiconDoubt) -> Option<bool> {
    let mut answer = None;
    let (question, yes, no) = if doubt.odd_rule {
        ("这条规则像是学错了", "删掉", "保留")
    } else {
        ("是不是听错了？", "是，以后都改", "不用改")
    };
    ui.push_id((&doubt.from, &doubt.to, doubt.odd_rule), |ui| {
        let width = ui.available_width();
        set_button_row_height(ui, theme, TypeScale::Action, 28.0);
        centered_row(ui, width, 48.0, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(ROW_INSET - 16.0 - 12.0);
            draw_icon(ui, Icon::HelpCircle, 16.0, theme.warning);
            ui.add_space(12.0 - 8.0);
            elided_line(ui, &ui_text(question), theme.font(TypeScale::Action), theme.ink_secondary, 260.0);
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                elided_line(ui, &doubt.from, theme.font(TypeScale::Action), theme.ink_secondary, WORD_W);
                draw_icon(ui, Icon::ArrowRight, 12.0, theme.ink_tertiary);
                elided_line(ui, &doubt.to, theme.font_bold(TypeScale::Action), theme.ink, WORD_W);
            });
            if doubt.count > 1 && !doubt.odd_rule {
                let times = ui_text_fmt("出现 {0} 次", &[&doubt.count.to_string()]);
                elided_line(ui, &times, theme.font(TypeScale::Caption), theme.ink_tertiary, WORD_W);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add_space(PAD_X - 4.0);
                for (text, accept) in [(no, false), (yes, true)] {
                    let mut st = if accept { ButtonStyle::accent_soft(theme) } else { ButtonStyle::ghost(theme) };
                    st.border = egui::Color32::TRANSPARENT;
                    st.radius = 255;
                    st.min_height = 28.0;
                    if styled_button(ui, theme, &ui_text(text), None, None, st, true).clicked() {
                        answer = Some(accept);
                    }
                }
            });
        });
    });
    answer
}
