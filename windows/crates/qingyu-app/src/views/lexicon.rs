use std::collections::HashSet;
use std::sync::Arc;

use egui::{
    pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Frame, Galley, Id, Key, Layout, Margin,
    Pos2, Rect, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2,
};
use qingyu_core::{
    ui_text, ui_text_fmt, ChineseFormatter, ConflictSeverity, EditRisk, ImportRowStatus,
    LexiconCategory, LexiconEntry,
};
use uuid::Uuid;

use crate::icons::{draw_icon, paint_icon, Icon};
use crate::state::{undo_label_text, AppState, LexiconEditorModal, LexiconImportModal};
use crate::theme::{with_alpha, Theme, TypeScale};
use crate::widgets::{
    checkbox_row, combo_chevron, elided_galley, icon_button, mini_switch, pill_size, hairline_divider, modal_card, page_subtitle, page_title_bar,
    pill_tag, primary_button, primary_button_enabled, secondary_button, split_row, styled_button,
    styled_multiline_edit, styled_text_edit, text_width, wrapped_height, ButtonStyle, MINI_SWITCH, PAGE_MARGIN,
};

pub fn title_bar(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    page_title_bar(ui, theme, &ui_text("词库管理"), |ui| {
        if primary_button(ui, theme, &ui_text("新建词条"), Some(Icon::Plus))
            .on_hover_text(ui_text("新建词条 (⌘N)"))
            .clicked()
        {
            state.lexicon_editor = Some(LexiconEditorModal::new_empty());
        }
        if secondary_button(ui, theme, &ui_text("导出 JSON"), Some(Icon::Upload)).clicked() {
            export_json(state);
        }
        if secondary_button(ui, theme, &ui_text("导入词库"), Some(Icon::Download))
            .on_hover_text(ui_text("支持粘贴或读取 TXT、TSV、CSV 和清语 JSON，导入前先预览新增、合并与冲突"))
            .clicked()
        {
            state.lexicon_import = Some(LexiconImportModal::default());
        }
        if let Some(undo_lbl) = state.latest_undo_label().map(undo_label_text) {
            let tip = ui_text_fmt("撤销：{0} (⌘Z)", &[&undo_lbl]);
            if icon_button(ui, theme, Icon::Undo, 32.0, 15.0, theme.ink_secondary, Color32::TRANSPARENT, false, &tip).clicked() {
                state.undo_lexicon_action();
            }
        }
    });
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let search_id = Id::new("lexicon_search_input");
    let no_modal = state.lexicon_editor.is_none() && state.lexicon_import.is_none() && !state.show_onboarding;
    let search_focused = ui.memory(|m| m.has_focus(search_id));

    if no_modal {
        let (ctrl_f, ctrl_n, ctrl_z) = ui.input_mut(|i| {
            let m = i.modifiers.ctrl || i.modifiers.command;
            let f = m && i.consume_key(i.modifiers, Key::F);
            let n = m && i.consume_key(i.modifiers, Key::N);
            let z = !search_focused && m && i.consume_key(i.modifiers, Key::Z);
            (f, n, z)
        });
        if ctrl_f {
            state.lexicon_focus_search = true;
        }
        if ctrl_n {
            state.lexicon_editor = Some(LexiconEditorModal::new_empty());
        }
        if ctrl_z && state.latest_undo_label().is_some() {
            state.undo_lexicon_action();
        }
    }

    let (all_conflicts, conflict_ids, filtered) = {
        let guard = state.store.lock().expect("store lock");
        let conflicts: Vec<_> = guard
            .all_conflicts()
            .into_iter()
            .filter(|c| c.severity >= ConflictSeverity::Warning)
            .collect();
        // The banner with the switch is gone by then, so the filter must not outlive the conflicts.
        state.lexicon_conflicts_only &= !conflicts.is_empty();
        let cids: HashSet<Uuid> = guard.conflict_entry_ids();
        let mut base = guard.search_entries(&state.lexicon_search, state.lexicon_category);
        if state.lexicon_conflicts_only {
            base.retain(|e| cids.contains(&e.id));
        }
        (conflicts, cids, base)
    };

    let mut scroll_to = None;
    if no_modal && !search_focused && !filtered.is_empty() {
        let (down, up, enter) = ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
            )
        });
        if down || up {
            let cur_idx = state
                .selected_lexicon_id
                .and_then(|id| filtered.iter().position(|e| e.id == id));
            let next_idx = match cur_idx {
                Some(idx) if down => (idx + 1).min(filtered.len() - 1),
                Some(idx) => idx.saturating_sub(1),
                None => 0,
            };
            state.selected_lexicon_id = Some(filtered[next_idx].id);
            scroll_to = state.selected_lexicon_id;
        } else if enter {
            if let Some(id) = state.selected_lexicon_id {
                if let Some(entry) = filtered.iter().find(|e| e.id == id) {
                    state.lexicon_editor = Some(LexiconEditorModal::from_entry(entry));
                }
            }
        }
    }

    let full_h = ui.available_height();
    Frame::new().inner_margin(PAGE_MARGIN).show(ui, |ui| {
        let w = ui.available_width().max(640.0);
        ui.set_width(w);
        ui.set_min_height((full_h - PAGE_MARGIN.sum().y).max(400.0));
        ui.spacing_mut().item_spacing.y = 14.0;

        page_subtitle(ui, theme, &ui_text("管理常用词和别名，高风险替换只作建议。"));
        super::learning_card::render(ui, theme, state);

        // 2. Conflict banner
        if !all_conflicts.is_empty() {
            Frame::new()
                .fill(theme.warning_soft)
                .stroke(Stroke::new(1.0_f32, theme.warning_border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(w - 30.0);
                    const ICON_W: f32 = 16.0 + 8.0;
                    let mut st = ButtonStyle::secondary(theme);
                    st.radius = 255;
                    st.fg = theme.warning;
                    st.border = theme.warning_border;
                    st.min_height = 28.0;
                    let lbl = ui_text(if state.lexicon_conflicts_only { "显示全部词条" } else { "仅看冲突词条" });
                    let button_w = text_width(ui, &lbl, theme.font(TypeScale::Action)) + 2.0 * st.pad_x;
                    let title = ui_text_fmt("检测到 {0} 处词条重复或别名冲突", &[&all_conflicts.len().to_string()]);
                    let title_font = theme.font_bold(TypeScale::Action);
                    let messages: Vec<&str> = all_conflicts.iter().take(2).map(|c| c.message.as_str()).collect();
                    let summary = messages.join(&ui_text("；"));
                    let summary_font = theme.font(TypeScale::Note);
                    split_row(
                        ui,
                        vec2(button_w, st.min_height),
                        |ui, w| {
                            wrapped_height(ui, &title, title_font.clone(), w - ICON_W)
                                + 3.0
                                + wrapped_height(ui, &summary, summary_font.clone(), w - ICON_W)
                        },
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            draw_icon(ui, Icon::AlertTriangle, 16.0, theme.warning);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.label(RichText::new(&title).font(title_font.clone()).color(theme.ink));
                                ui.label(RichText::new(&summary).font(summary_font.clone()).color(theme.ink_secondary));
                            });
                        },
                        |ui| {
                            if styled_button(ui, theme, &lbl, None, None, st, true).clicked() {
                                state.lexicon_conflicts_only = !state.lexicon_conflicts_only;
                            }
                        },
                    );
                });
        }

        // 3. Search bar
        Frame::new()
            .fill(theme.surface)
            .stroke(Stroke::new(1.0_f32, if search_focused { theme.accent } else { theme.border }))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(w - 26.0);
                ui.horizontal(|ui| {
                    draw_icon(ui, Icon::Search, 15.0, theme.ink_tertiary);
                    let te = TextEdit::singleline(&mut state.lexicon_search)
                        .id(search_id)
                        .frame(false)
                        .font(theme.font(TypeScale::Body))
                        .text_color(theme.ink)
                        .hint_text(
                            RichText::new(ui_text("搜索词条、拼音、首字母或别名  ⌘F"))
                                .font(theme.font(TypeScale::Body))
                                .color(theme.ink_tertiary),
                        )
                        .desired_width((w - 84.0).max(160.0));
                    let resp = ui.add(te);
                    if state.lexicon_focus_search {
                        state.lexicon_focus_search = false;
                        resp.request_focus();
                    }
                    if !state.lexicon_search.is_empty() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if draw_icon(ui, Icon::XCircle, 16.0, theme.ink_tertiary)
                                .interact(Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                state.lexicon_search.clear();
                            }
                        });
                    }
                });
            });

        // 4. Category filter chips
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            let all = state.lexicon_category.is_none() && !state.lexicon_conflicts_only;
            if category_chip(ui, theme, &ui_text("全部"), state.entries.len(), all) {
                state.lexicon_category = None;
                state.lexicon_conflicts_only = false;
            }
            for cat in LexiconCategory::ALL {
                let cnt = state.entries.iter().filter(|e| e.category == cat).count();
                let active = state.lexicon_category == Some(cat) && !state.lexicon_conflicts_only;
                if category_chip(ui, theme, &cat.title(), cnt, active) {
                    state.lexicon_category = Some(cat);
                    state.lexicon_conflicts_only = false;
                }
            }
        });

        // 5. Table card
        let table_h = (ui.available_height()).max(220.0);
        let inner_w = w - 2.0 - 2.0 * ROW_PAD_X;
        let cols = Columns {
            term: (inner_w * 0.27).clamp(170.0, 240.0),
            category: 84.0,
            frequency: 44.0,
            enabled: 44.0,
            width: inner_w,
        };

        let mut action = None;

        Frame::new()
            .fill(theme.surface)
            .stroke(Stroke::new(1.0_f32, theme.border))
            .corner_radius(CornerRadius::same(Theme::CARD_RADIUS))
            .inner_margin(Margin::ZERO)
            .show(ui, |ui| {
                let (w, table_h) = (w - 2.0, table_h - 2.0); // border
                ui.set_min_size(vec2(w, table_h));
                ui.set_max_size(vec2(w, table_h));
                ui.spacing_mut().item_spacing.y = 0.0;

                // Table header
                let (rect, _) = ui.allocate_exact_size(vec2(w, HEADER_H), Sense::hover());
                let font = theme.font(TypeScale::Caption);
                let left = rect.left() + ROW_PAD_X;
                let label = |text: &str, x: f32, width: f32, right: bool| {
                    let galley = elided_galley(ui.painter(), text, font.clone(), theme.ink_tertiary, width);
                    let x = if right { x + width - galley.size().x } else { x };
                    ui.painter().galley(pos2(x, rect.center().y - galley.size().y * 0.5), galley, theme.ink_tertiary);
                };
                label(&ui_text("词条"), left, cols.term, false);
                label(&ui_text("分类"), left + cols.category_x(), cols.category, false);
                label(&ui_text("别名与备注"), left + cols.alias_x(), cols.alias(), false);
                label(&ui_text("词频"), left + cols.frequency_x(), cols.frequency, true);
                label(&ui_text("启用"), left + cols.enabled_x(), cols.enabled, true);
                hairline_divider(ui, theme.border);

                // Footer text, measured first: the hint takes two lines when one is too narrow
                let font = theme.font(TypeScale::Caption);
                let count = ui_text_fmt("共显示 {0} 条", &[&filtered.len().to_string()]);
                let count = ui.painter().layout_no_wrap(count, font.clone(), theme.ink_tertiary);
                let hint = ui_text("指向或选中一行，可置顶、编辑、删除 · ↑↓ 选择 · 回车编辑 · ⌘N 新建 · ⌘Z 撤销");
                let hint_w = w - 2.0 * ROW_PAD_X - count.size().x - 16.0;
                let hint = ui.painter().layout(hint, font, theme.ink_tertiary, hint_w);
                let footer_h = (hint.size().y + 14.0).max(FOOTER_H);

                // Scrollable rows
                let body_h = (table_h - HEADER_H - footer_h - 2.0).max(120.0);
                if filtered.is_empty() {
                    ui.allocate_ui(vec2(w, body_h), |ui| {
                        ui.set_min_height(body_h);
                        ui.vertical_centered(|ui| {
                            ui.add_space(body_h * 0.34);
                            ui.label(
                                RichText::new(ui_text(if state.lexicon_conflicts_only {
                                    "当前没有冲突词条"
                                } else {
                                    "没有匹配的词条"
                                }))
                                .font(theme.font_bold(TypeScale::Section))
                                .color(theme.ink_secondary),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(ui_text("可尝试按拼音首字母搜索，或点击右上角「新建词条」。"))
                                    .font(theme.font(TypeScale::Action))
                                    .color(theme.ink_tertiary),
                            );
                        });
                    });
                } else {
                    ScrollArea::vertical()
                        .id_salt("lexicon_rows_scroll")
                        .max_height(body_h)
                        .min_scrolled_height(body_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(w);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for entry in &filtered {
                                let selected = state.selected_lexicon_id == Some(entry.id);
                                let conflict = conflict_ids.contains(&entry.id);
                                let (resp, done) = lexicon_row(ui, theme, entry, selected, conflict, &cols);
                                if scroll_to == Some(entry.id) {
                                    resp.scroll_to_me(None);
                                }
                                if done.is_some() {
                                    action = done;
                                }
                            }
                        });
                }

                // Footer: what the rows can do, and how many there are
                hairline_divider(ui, theme.border);
                let (rect, _) = ui.allocate_exact_size(vec2(w, footer_h), Sense::hover());
                let count_x = rect.right() - ROW_PAD_X - count.size().x;
                let hint_x = rect.left() + ROW_PAD_X;
                let y = |h: f32| rect.center().y - h * 0.5;
                ui.painter().galley(pos2(count_x, y(count.size().y)), count, theme.ink_tertiary);
                ui.painter().galley(pos2(hint_x, y(hint.size().y)), hint, theme.ink_tertiary);
            });

        match action {
            Some(RowAction::Select(id)) => state.selected_lexicon_id = Some(id),
            Some(RowAction::Edit(id)) => {
                state.lexicon_editor = filtered.iter().find(|e| e.id == id).map(LexiconEditorModal::from_entry);
            }
            Some(RowAction::TogglePin(id)) => state.toggle_entry_pinned(id),
            Some(RowAction::ToggleEnabled(id)) => state.toggle_entry_enabled(id),
            Some(RowAction::Delete(id)) => state.delete_entry(id),
            None => {}
        }
    });
}

fn category_chip(ui: &mut Ui, theme: &Theme, title: &str, count: usize, active: bool) -> bool {
    const PAD_X: f32 = 10.0;
    const GAP: f32 = 5.0;
    let (font, ink, count_ink) = if active {
        (theme.font_bold(TypeScale::Action), theme.accent, theme.accent)
    } else {
        (theme.font(TypeScale::Action), theme.ink_secondary, theme.ink_tertiary)
    };
    let title = ui.painter().layout_no_wrap(title.to_string(), font, ink);
    let count = ui.painter().layout_no_wrap(count.to_string(), theme.font(TypeScale::Caption), count_ink);
    let size = vec2(title.size().x + GAP + count.size().x + 2.0 * PAD_X, title.size().y + 10.0);
    let (rect, resp) = ui.allocate_exact_size(size.ceil(), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if active || resp.hovered() {
            let fill = if active { theme.accent_soft } else { theme.surface_subtle };
            p.rect_filled(rect, CornerRadius::same((rect.height() * 0.5) as u8), fill);
        }
        let x = rect.left() + PAD_X;
        let count_x = x + title.size().x + GAP;
        p.galley(pos2(x, rect.center().y - title.size().y * 0.5), title, ink);
        p.galley(pos2(count_x, rect.center().y - count.size().y * 0.5), count, count_ink);
    }
    resp.clicked()
}

const ROW_PAD_X: f32 = 16.0;
const HEADER_H: f32 = 36.0;
const FOOTER_H: f32 = 34.0;

struct Columns {
    term: f32,
    category: f32,
    frequency: f32,
    enabled: f32,
    width: f32,
}

impl Columns {
    const GAP: f32 = 12.0;

    fn category_x(&self) -> f32 {
        self.term + Self::GAP
    }

    fn alias_x(&self) -> f32 {
        self.category_x() + self.category + Self::GAP
    }

    fn enabled_x(&self) -> f32 {
        self.width - self.enabled
    }

    fn frequency_x(&self) -> f32 {
        self.enabled_x() - Self::GAP - self.frequency
    }

    fn alias(&self) -> f32 {
        self.frequency_x() - Self::GAP - self.alias_x()
    }
}

enum RowAction {
    Select(Uuid),
    Edit(Uuid),
    TogglePin(Uuid),
    ToggleEnabled(Uuid),
    Delete(Uuid),
}

/// For “API” the pinyin would only repeat the term.
fn shows_pinyin(entry: &LexiconEntry) -> bool {
    let letters = |text: &str| text.to_lowercase().split_whitespace().collect::<String>();
    !entry.pinyin.is_empty() && letters(&entry.pinyin) != letters(&entry.term)
}

/// One entry. The buttons only appear on the row under the pointer and on the selected one, so the
/// list stays calm.
fn lexicon_row(
    ui: &mut Ui,
    theme: &Theme,
    entry: &LexiconEntry,
    selected: bool,
    conflict: bool,
    cols: &Columns,
) -> (Response, Option<RowAction>) {
    const PAD_Y: f32 = 8.0;
    let fade = |color: Color32| if entry.enabled { color } else { with_alpha(color, 0.75) };
    let chips = AliasChips::layout(ui, theme, entry, cols.alias());
    let note = (!entry.note.is_empty()).then(|| {
        elided_galley(ui.painter(), &entry.note, theme.font(TypeScale::Note), theme.ink_tertiary, cols.alias())
    });
    let note_h = note.as_ref().map_or(0.0, |g| g.size().y + if chips.height > 0.0 { 4.0 } else { 0.0 });
    let detail_h = chips.height + note_h;

    let size = vec2(cols.width + 2.0 * ROW_PAD_X, (detail_h + 2.0 * PAD_Y).max(44.0).round() + 1.0);
    let (_, rect) = ui.allocate_space(size);
    let resp = ui.interact(rect, Id::new(("lex_row", entry.id)), Sense::click());
    let mut action = None;
    if resp.double_clicked() {
        action = Some(RowAction::Edit(entry.id));
    } else if resp.clicked() {
        action = Some(RowAction::Select(entry.id));
    }
    if !ui.is_rect_visible(rect) {
        return (resp, action);
    }

    let hovered = ui.rect_contains_pointer(rect);
    let left = rect.left() + ROW_PAD_X;
    let mid = rect.center().y;
    let p = ui.painter().clone();
    if selected {
        p.rect_filled(rect, CornerRadius::ZERO, with_alpha(theme.accent_soft, 0.6));
    } else if hovered {
        p.rect_filled(rect, CornerRadius::ZERO, theme.surface_subtle);
    }
    p.hline(left..=rect.right() - ROW_PAD_X, rect.bottom() - 0.5, Stroke::new(1.0_f32, with_alpha(theme.border, 0.5)));

    // Term, with the pin, a conflict and the pinyin behind it
    let tag = conflict.then(|| pill_size(ui, theme, &ui_text("冲突"), true));
    let reserved = if entry.pinned { 17.0 } else { 0.0 } + tag.map_or(0.0, |s| s.x + 6.0);
    let term = elided_galley(&p, &entry.term, theme.font_bold(TypeScale::Body), theme.ink, cols.term - reserved);
    let mut x = left + term.size().x;
    p.galley_with_override_text_color(pos2(left, mid - term.size().y * 0.5), term, fade(theme.ink));
    if entry.pinned {
        paint_icon(&p, Rect::from_center_size(pos2(x + 11.5, mid), vec2(12.0, 12.0)), Icon::PinFilled, fade(theme.accent));
        x += 17.0;
    }
    if let Some(size) = tag {
        let tag_rect = Rect::from_min_size(pos2(x + 6.0, mid - size.y * 0.5), size);
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("lex_tag", entry.id)).max_rect(tag_rect));
        let icon = Some(Icon::AlertTriangle);
        pill_tag(&mut child, theme, &ui_text("冲突"), theme.warning, theme.warning_soft, Color32::TRANSPARENT, icon);
        x += 6.0 + size.x;
    }
    let pinyin_w = left + cols.term - x - 7.0;
    if shows_pinyin(entry) && pinyin_w > 24.0 {
        let pinyin = elided_galley(&p, &entry.pinyin, theme.font(TypeScale::Caption), theme.ink_tertiary, pinyin_w);
        p.galley_with_override_text_color(pos2(x + 7.0, mid - pinyin.size().y * 0.5 + 1.0), pinyin, fade(theme.ink_tertiary));
    }
    let term_rect = Rect::from_min_max(rect.min, pos2(left + cols.term, rect.bottom()));
    if ui.rect_contains_pointer(term_rect) {
        let spelling = ui_text_fmt("{0} · 首字母 {1}", &[&entry.pinyin, &entry.initials]);
        resp.clone().on_hover_text(format!("{}\n{spelling}", entry.term));
    }

    let category = entry.category.title();
    let category = elided_galley(&p, &category, theme.font(TypeScale::Note), theme.ink_tertiary, cols.category);
    let pos = pos2(left + cols.category_x(), mid - category.size().y * 0.5);
    p.galley_with_override_text_color(pos, category, fade(theme.ink_tertiary));

    // Aliases, and the note below them
    let alias_x = left + cols.alias_x();
    let top = mid - detail_h * 0.5;
    chips.paint(ui, theme, pos2(alias_x, top), &resp, &fade);
    if let Some(note) = note {
        let pos = pos2(alias_x, top + detail_h - note.size().y);
        p.galley_with_override_text_color(pos, note, fade(theme.ink_tertiary));
    }

    let font = theme.font(TypeScale::Note);
    let frequency = p.layout_no_wrap(entry.frequency.to_string(), font, theme.ink_tertiary);
    let frequency_x = left + cols.frequency_x();
    let pos = pos2(frequency_x + cols.frequency - frequency.size().x, mid - frequency.size().y * 0.5);
    p.galley(pos, frequency, theme.ink_tertiary);

    let mut enabled = entry.enabled;
    let switch = Rect::from_center_size(pos2(rect.right() - ROW_PAD_X - MINI_SWITCH.x * 0.5, mid), MINI_SWITCH);
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("lex_switch", entry.id)).max_rect(switch));
    if mini_switch(&mut child, theme, ("lex_enabled", entry.id), &mut enabled).changed() {
        action = Some(RowAction::ToggleEnabled(entry.id));
    }

    if selected || hovered {
        const BUTTON: f32 = 30.0;
        let bar = vec2(3.0 * BUTTON + 4.0, BUTTON);
        let bar = Rect::from_min_size(pos2(frequency_x - Columns::GAP - bar.x, mid - BUTTON * 0.5), bar);
        p.rect_filled(bar, CornerRadius::same(8), theme.surface);
        p.rect_stroke(bar, CornerRadius::same(8), Stroke::new(1.0_f32, theme.border), StrokeKind::Inside);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("lex_actions", entry.id))
                .max_rect(bar.shrink2(vec2(2.0, 1.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 2.0;
        let pin = if entry.pinned { (Icon::PinFilled, "取消置顶", theme.accent) } else { (Icon::Pin, "置顶", theme.ink_secondary) };
        for (button, (icon, tip, ink)) in
            [pin, (Icon::Edit, "编辑", theme.ink_secondary), (Icon::Trash, "删除", theme.danger)].into_iter().enumerate()
        {
            if icon_button(&mut child, theme, icon, 28.0, 14.5, ink, Color32::TRANSPARENT, false, &ui_text(tip)).clicked() {
                action = Some(match button {
                    0 => RowAction::TogglePin(entry.id),
                    1 => RowAction::Edit(entry.id),
                    _ => RowAction::Delete(entry.id),
                });
            }
        }
    }
    (resp, action)
}

fn export_json(state: &mut AppState) {
    let Some(path) = rfd::FileDialog::new()
        .set_title(&ui_text("导出清语词库与联想规则"))
        .set_file_name("qingyu-lexicon.json")
        .add_filter("JSON", &["json"])
        .save_file()
    else {
        return;
    };
    let json = {
        let guard = state.store.lock().expect("store lock");
        guard.export_json()
    };
    match json.map_err(|e| e.to_string()).and_then(|s| std::fs::write(&path, s).map_err(|e| e.to_string())) {
        Ok(()) => {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("qingyu-lexicon.json");
            state.show_banner(ui_text_fmt("已导出词库到 {0}", &[name]), false);
        }
        Err(err) => {
            state.show_banner(ui_text_fmt("导出失败：{0}", &[&err]), false);
        }
    }
}

pub fn render_editor_modal(ctx: &egui::Context, theme: &Theme, state: &mut AppState) {
    let Some(mut modal) = state.lexicon_editor.clone() else {
        return;
    };
    let draft = modal.to_draft_entry();
    let conflicts = {
        let guard = state.store.lock().expect("store lock");
        guard.detect_conflicts(&draft, modal.editing_id)
    };
    let has_blocking = conflicts.iter().any(|c| c.severity == ConflictSeverity::Error);
    let mut do_save = false;
    let mut do_cancel = false;

    // The card grows with the conflicts, as far as the window allows. The buttons keep their own strip.
    const MARGIN: f32 = 22.0;
    let button_h = theme.control_height();
    let form_id = Id::new("lexicon_editor_form_height");
    let form_h = ctx.data(|d| d.get_temp::<f32>(form_id)).unwrap_or(0.0);
    let height = (form_h + 12.0 + button_h + 2.0 * MARGIN).max(450.0);

    let (_, backdrop) = modal_card(ctx, theme, "lexicon_editor_modal", vec2(580.0, height), 16, |ui| {
        Frame::new().inner_margin(Margin::same(MARGIN as i8)).show(ui, |ui| {
            let iw = ui.available_width();
            ui.set_width(iw);
            ui.spacing_mut().item_spacing.y = 12.0;
            let room = ui.available_height() - button_h - 12.0;
            let form = ScrollArea::vertical().max_height(room).min_scrolled_height(room).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(iw);

                ui.label(
                    RichText::new(ui_text(if modal.editing_id.is_none() { "新建词条" } else { "编辑词条" }))
                        .font(theme.font_bold(TypeScale::Heading))
                        .color(theme.ink),
                );

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(RichText::new(ui_text("标准词条")).font(theme.font(TypeScale::Action)).color(theme.ink_secondary));
                    let term_resp = styled_text_edit(
                        ui,
                        theme,
                        &mut modal.term,
                        &ui_text("例如：清语输入法 / Qwen3-ASR / 产品评审"),
                        false,
                        iw,
                        None,
                    );
                    if std::mem::take(&mut modal.focus_term) {
                        term_resp.request_focus();
                    }
                    if !draft.term.is_empty() {
                        ui.label(
                            RichText::new(ui_text_fmt(
                                "自动拼音：{0}   首字母：{1}",
                                &[&draft.pinyin, &draft.initials],
                            ))
                            .font(theme.font(TypeScale::Note))
                            .color(theme.accent),
                        );
                    }
                });

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(ui_text("分类")).font(theme.font(TypeScale::Action)).color(theme.ink_secondary));
                        egui::ComboBox::from_id_salt("lex_edit_cat").icon(combo_chevron)
                            .width(150.0)
                            .selected_text(RichText::new(modal.category.title()).font(theme.font(TypeScale::Action)))
                            .show_ui(ui, |ui| {
                                for cat in LexiconCategory::ALL {
                                    ui.selectable_value(&mut modal.category, cat, cat.title());
                                }
                            });
                    });
                    ui.add_space(20.0);
                    ui.vertical(|ui| {
                        ui.add_space(18.0);
                        checkbox_row(ui, theme, &mut modal.pinned, &ui_text("置顶（提高热词与同音排序优先级）"), false);
                    });
                });

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(
                        RichText::new(ui_text("误识别别名（用逗号分隔；拼写差异大或含数字/否定词时默认仅作建议）"))
                            .font(theme.font(TypeScale::Action))
                            .color(theme.ink_secondary),
                    );
                    styled_text_edit(
                        ui,
                        theme,
                        &mut modal.aliases_text,
                        &ui_text("例如：Git Hub, git hub, github"),
                        false,
                        iw,
                        None,
                    );
                });

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(RichText::new(ui_text("备注（可选）")).font(theme.font(TypeScale::Action)).color(theme.ink_secondary));
                    styled_text_edit(
                        ui,
                        theme,
                        &mut modal.note,
                        &ui_text("例如：常与某个同音词混淆"),
                        false,
                        iw,
                        None,
                    );
                });

                if !conflicts.is_empty() {
                    Frame::new()
                        .fill(if has_blocking { theme.danger_soft } else { theme.warning_soft })
                        .stroke(Stroke::new(1.0_f32, if has_blocking { theme.danger_border } else { theme.warning_border }))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(iw - 20.0);
                            for c in &conflicts {
                                let col = match c.severity {
                                    ConflictSeverity::Error => theme.danger,
                                    ConflictSeverity::Warning => theme.warning,
                                    ConflictSeverity::Info => theme.accent,
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("[{}] {}", c.severity.label(), c.message))
                                            .font(theme.font(TypeScale::Note))
                                            .color(col),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                }
            });
            if form.content_size.y != form_h {
                ctx.data_mut(|d| d.insert_temp(form_id, form.content_size.y));
                ctx.request_repaint();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save_lbl = ui_text(if has_blocking { "合并到已有词条" } else { "保存" });
                if primary_button_enabled(ui, theme, &save_lbl, None, !draft.term.is_empty()).clicked() {
                    do_save = true;
                }
                if secondary_button(ui, theme, &ui_text("取消"), None).clicked() {
                    do_cancel = true;
                }
                if has_blocking {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(ui_text("请修改词条名，或点击「合并到已有词条」"))
                                    .font(theme.font(TypeScale::Note))
                                    .color(theme.danger),
                            )
                            .wrap(),
                        );
                    });
                }
            });
        });
    });

    // A click beside the card must not throw away what was typed.
    let untouched = match modal.editing_id {
        None => [&modal.term, &modal.aliases_text, &modal.note].into_iter().all(|t| t.trim().is_empty()),
        Some(id) => state.entries.iter().find(|e| e.id == id).is_some_and(|e| LexiconEditorModal::from_entry(e) == modal),
    };
    if do_save {
        let entry = modal.to_draft_entry();
        state.lexicon_editor = None;
        state.save_entry(entry);
    } else if do_cancel || (backdrop && untouched) {
        state.lexicon_editor = None;
    } else {
        state.lexicon_editor = Some(modal);
    }
}

pub fn render_import_modal(ctx: &egui::Context, theme: &Theme, state: &mut AppState) {
    let Some(mut modal) = state.lexicon_import.take() else {
        return;
    };
    let entries_len = state.entries.len();
    let cache_valid = modal.preview_cache.as_ref().is_some_and(|c| {
        c.text_version == modal.text_version
            && c.file_extension == modal.file_extension
            && c.category == modal.category
            && c.entries_len == entries_len
    });
    if !cache_valid {
        let preview = {
            let guard = state.store.lock().expect("store lock");
            guard.preview_import(&modal.raw_text, modal.category, modal.file_extension.as_deref())
        };
        modal.preview_cache = Some(std::sync::Arc::new(crate::state::LexiconImportCache {
            text_version: modal.text_version,
            file_extension: modal.file_extension.clone(),
            category: modal.category,
            entries_len,
            preview,
        }));
    }
    let cached = std::sync::Arc::clone(modal.preview_cache.as_ref().expect("preview cache"));
    let preview = &cached.preview;
    let effective_count = preview.add_count()
        + if modal.merge_existing { preview.merge_count() } else { 0 }
        + if modal.skip_conflicts { 0 } else { preview.conflict_count() };

    let mut do_apply = false;
    let mut do_cancel = false;

    let (_, backdrop) = modal_card(ctx, theme, "lexicon_import_modal", vec2(842.0, 546.0), 16, |ui| {
        Frame::new().inner_margin(Margin::same(20)).show(ui, |ui| {
            let iw = ui.available_width();
            ui.set_width(iw);
            ui.spacing_mut().item_spacing.y = 12.0;

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(ui_text("批量导入词库（带预览）"))
                            .font(theme.font_bold(TypeScale::Heading))
                            .color(theme.ink),
                    );
                    ui.label(
                        RichText::new(ui_text("支持纯词、误识别 -> 标准词、TSV、CSV 和清语 JSON（只导入词条，不导入联想）。"))
                            .font(theme.font(TypeScale::Action))
                            .color(theme.ink_secondary),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, theme, &ui_text("从文件读取…"), Some(Icon::Folder)).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Lexicon", &["txt", "tsv", "csv", "json"])
                            .pick_file()
                        {
                            match std::fs::read_to_string(&path) {
                                Ok(text) => {
                                    modal.raw_text = text;
                                    modal.text_version = modal.text_version.wrapping_add(1);
                                    modal.file_extension = path.extension().and_then(|e| e.to_str()).map(str::to_string);
                                    modal.read_error = None;
                                }
                                Err(_) => {
                                    modal.raw_text.clear();
                                    modal.text_version = modal.text_version.wrapping_add(1);
                                    modal.file_extension = None;
                                    modal.read_error = Some(ui_text("无法读取文件，请检查 UTF-8 编码"));
                                }
                            }
                        }
                    }
                });
            });

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                ui.label(RichText::new(ui_text("默认分类：")).font(theme.font(TypeScale::Action)).color(theme.ink));
                egui::ComboBox::from_id_salt("lex_import_cat").icon(combo_chevron)
                    .width(120.0)
                    .selected_text(RichText::new(modal.category.title()).font(theme.font(TypeScale::Action)))
                    .show_ui(ui, |ui| {
                        for cat in LexiconCategory::ALL {
                            ui.selectable_value(&mut modal.category, cat, cat.title());
                        }
                    });
                checkbox_row(ui, theme, &mut modal.skip_conflicts, &ui_text("跳过冲突行"), false);
                checkbox_row(ui, theme, &mut modal.merge_existing, &ui_text("已有词条合并新增别名"), false);
            });

            let left_w = 270.0;
            let right_w = (iw - left_w - 12.0).max(280.0);
            let button_h = theme.control_height();
            // The panes take what the rows above and the buttons below leave.
            const PANE_TITLE_H: f32 = 26.0;
            let pane_h = (ui.available_height() - PANE_TITLE_H - 12.0 - button_h).max(120.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.allocate_ui_with_layout(vec2(left_w, pane_h + PANE_TITLE_H), Layout::top_down(Align::LEFT), |ui| {
                    ui.set_width(left_w);
                    ui.set_max_width(left_w);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(ui_text("输入内容")).font(theme.font_bold(TypeScale::Action)).color(theme.ink_secondary));
                        if let Some(ref err) = modal.read_error {
                            ui.label(RichText::new(err).font(theme.font(TypeScale::Caption)).color(theme.danger));
                        }
                        if styled_multiline_edit(
                            ui,
                            theme,
                            "lex_import_raw",
                            &mut modal.raw_text,
                            &ui_text("词条1\n误识别 -> 标准词"),
                            pane_h,
                            theme.surface,
                            TypeScale::Action,
                            true,
                        )
                        .changed()
                        {
                            modal.text_version = modal.text_version.wrapping_add(1);
                        }
                    });
                });

                ui.allocate_ui_with_layout(vec2(right_w, pane_h + PANE_TITLE_H), Layout::top_down(Align::LEFT), |ui| {
                    ui.set_width(right_w);
                    ui.set_max_width(right_w);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(ui_text("导入预览")).font(theme.font_bold(TypeScale::Action)).color(theme.ink_secondary));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let bad = preview.conflict_count() + preview.invalid_count();
                                if bad > 0 {
                                    pill_tag(ui, theme, &ui_text_fmt("异常 {0}", &[&bad.to_string()]), theme.warning, theme.warning_soft, Color32::TRANSPARENT, None);
                                }
                                pill_tag(ui, theme, &ui_text_fmt("跳过 {0}", &[&preview.duplicate_count().to_string()]), theme.ink_secondary, theme.surface_subtle, Color32::TRANSPARENT, None);
                                pill_tag(ui, theme, &ui_text_fmt("合并 {0}", &[&preview.merge_count().to_string()]), theme.accent, theme.accent_soft, Color32::TRANSPARENT, None);
                                pill_tag(ui, theme, &ui_text_fmt("新增 {0}", &[&preview.add_count().to_string()]), theme.success, theme.success_soft, Color32::TRANSPARENT, None);
                            });
                        });
                        Frame::new()
                            .fill(theme.surface)
                            .stroke(Stroke::new(1.0_f32, theme.border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(6))
                            .show(ui, |ui| {
                                ui.set_min_size(vec2(right_w - 12.0, pane_h - 12.0));
                                ScrollArea::vertical()
                                    .id_salt("lex_import_preview_scroll")
                                    .max_height(pane_h - 12.0)
                                    .show(ui, |ui| {
                                        ui.set_width(right_w - 12.0);
                                        ui.spacing_mut().item_spacing.y = 4.0;
                                        for row in &preview.rows {
                                            let (fg, bg, ic) = match row.status {
                                                ImportRowStatus::Add => (theme.success, theme.success_soft, Icon::Plus),
                                                ImportRowStatus::Merge => (theme.accent, theme.accent_soft, Icon::Refresh),
                                                ImportRowStatus::Duplicate => (theme.ink_tertiary, theme.surface_subtle, Icon::Info),
                                                ImportRowStatus::Conflict => (theme.warning, theme.warning_soft, Icon::AlertTriangle),
                                                ImportRowStatus::Invalid => (theme.danger, theme.danger_soft, Icon::XCircle),
                                            };
                                            Frame::new()
                                                .fill(with_alpha(theme.surface_subtle, 0.65))
                                                .corner_radius(CornerRadius::same(7))
                                                .inner_margin(Margin::same(7))
                                                .show(ui, |ui| {
                                                    ui.set_width(right_w - 26.0);
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(format!("L{}", row.line_number))
                                                                .font(theme.font_mono(TypeScale::Caption))
                                                                .color(theme.ink_tertiary),
                                                        );
                                                        pill_tag(ui, theme, &row.status.label(), fg, bg, Color32::TRANSPARENT, Some(ic));
                                                        ui.vertical(|ui| {
                                                            let heading = if row.term.is_empty() { &row.raw_line } else { &row.term };
                                                            ui.label(RichText::new(heading).font(theme.font_bold(TypeScale::Action)).color(theme.ink));
                                                            ui.label(RichText::new(&row.detail).font(theme.font(TypeScale::Caption)).color(theme.ink_secondary));
                                                        });
                                                    });
                                                });
                                        }
                                    });
                            });
                    });
                });
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let lbl = ui_text_fmt("确认导入 {0} 项", &[&effective_count.to_string()]);
                if primary_button_enabled(ui, theme, &lbl, None, effective_count > 0).clicked() {
                    do_apply = true;
                }
                if secondary_button(ui, theme, &ui_text("取消"), None).clicked() {
                    do_cancel = true;
                }
            });
        });
    });

    if do_apply {
        let apply_preview = if cached.text_version == modal.text_version
            && cached.file_extension == modal.file_extension
            && cached.category == modal.category
            && cached.entries_len == entries_len
        {
            cached.preview.clone()
        } else {
            let guard = state.store.lock().expect("store lock");
            guard.preview_import(&modal.raw_text, modal.category, modal.file_extension.as_deref())
        };
        state.apply_import_preview(&apply_preview, modal.skip_conflicts, modal.merge_existing);
        state.lexicon_import = None;
    } else if do_cancel || (backdrop && modal.raw_text.trim().is_empty()) {
        state.lexicon_import = None;
    } else {
        state.lexicon_import = Some(modal);
    }
}

/// Alias chips of one entry. They wrap inside the column and are all laid out on the same line,
/// centered in the row when a single line is enough.
/// The aliases of an entry, wrapped to the width of their column.
struct AliasChips {
    /// Position from the top left, whether the alias is risky, and its text.
    chips: Vec<(Rect, bool, Arc<Galley>)>,
    height: f32,
}

impl AliasChips {
    const GAP: f32 = 4.0;
    const PAD_X: f32 = 7.0;
    const RISK_ICON: f32 = 11.5;

    fn layout(ui: &Ui, theme: &Theme, entry: &LexiconEntry, width: f32) -> Self {
        let mut chips = Vec::new();
        let (mut x, mut y, mut height) = (0.0, 0.0, 0.0);
        for alias in &entry.aliases {
            let risky = ChineseFormatter::classify_alias_risk(alias, entry).0 == EditRisk::High;
            let ink = if risky { theme.warning } else { theme.ink_secondary };
            let extra = 2.0 * Self::PAD_X + if risky { Self::RISK_ICON + 3.0 } else { 0.0 };
            let galley = elided_galley(ui.painter(), alias, theme.font(TypeScale::Caption), ink, width - extra);
            let size = vec2(galley.size().x + extra, galley.size().y + 6.0).ceil();
            if x > 0.0 && x + size.x > width {
                x = 0.0;
                y = height + Self::GAP;
            }
            chips.push((Rect::from_min_size(pos2(x, y), size), risky, galley));
            x += size.x + Self::GAP;
            height = y + size.y;
        }
        Self { chips, height }
    }

    fn paint(self, ui: &Ui, theme: &Theme, origin: Pos2, row: &Response, fade: &dyn Fn(Color32) -> Color32) {
        let p = ui.painter();
        for (rect, risky, galley) in self.chips {
            let rect = rect.translate(origin.to_vec2());
            let (fill, ink) = if risky {
                (theme.warning_soft, theme.warning)
            } else {
                (theme.surface_subtle, theme.ink_secondary)
            };
            p.rect_filled(rect, CornerRadius::same(6), fade(fill));
            let mut x = rect.left() + Self::PAD_X;
            if risky {
                let icon = Rect::from_center_size(pos2(x + Self::RISK_ICON * 0.5, rect.center().y), Vec2::splat(Self::RISK_ICON));
                paint_icon(p, icon, Icon::ShieldAlert, fade(ink));
                x += Self::RISK_ICON + 3.0;
            }
            p.galley_with_override_text_color(pos2(x, rect.center().y - galley.size().y * 0.5), galley, fade(ink));
            if ui.rect_contains_pointer(rect) {
                row.clone().on_hover_text(ui_text(if risky {
                    "高风险别名：命中时仅作为建议，不静默替换"
                } else {
                    "低风险别名：命中时自动替换并可撤销"
                }));
            }
        }
    }
}
