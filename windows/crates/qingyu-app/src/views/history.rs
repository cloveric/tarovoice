use chrono::{Datelike, Local, NaiveDate};
use egui::{pos2, text::LayoutJob, vec2, Color32, CursorIcon, Frame, Id, Margin, Rect, RichText, ScrollArea, Sense, TextEdit, TextFormat, Ui};
use qingyu_core::{resolved_interface_language, ui_text, ui_text_fmt, HistoryRecord, InterfaceLanguage, TextDiff};
use uuid::Uuid;

use crate::icons::{paint_icon, paint_tarobird_silhouette, Icon};
use crate::state::{AppState, HISTORY_UNDO};
use crate::theme::{Theme, TypeScale};
use crate::widgets::{
    danger_button, elided_galley, icon_button, inline_diff_view, page_title_bar, row_divider, search_field, secondary_button, section_card,
    PAGE_MARGIN,
};

pub fn title_bar(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    page_title_bar(ui, theme, &ui_text("历史记录"), |ui| {
        if state.latest_undo_label() == Some(HISTORY_UNDO)
            && secondary_button(ui, theme, &ui_text("撤销学习"), None).clicked() {
            state.undo_lexicon_action();
        }
        if state.history.is_empty() {
            return;
        }
        if state.history_confirm_clear {
            if danger_button(ui, theme, &ui_text("确认清空"), Some(Icon::Trash)).clicked() {
                state.clear_history();
            }
            if secondary_button(ui, theme, &ui_text("取消"), None).clicked() {
                state.history_confirm_clear = false;
            }
        } else {
            if icon_button(ui, theme, Icon::Trash, 32.0, 15.0, theme.ink_secondary, Color32::TRANSPARENT, false, &ui_text("清空历史")).clicked() {
                state.history_confirm_clear = true;
            }
            search_field(ui, theme, Id::new("history_search_input"), &mut state.history_query, &ui_text("搜索内容或应用"), 220.0);
        }
    });
}

fn day_name(day: NaiveDate) -> String {
    let today = Local::now().date_naive();
    if day == today {
        return ui_text("今天");
    }
    if day.succ_opt() == Some(today) {
        return ui_text("昨天");
    }
    let weekday = day.weekday().num_days_from_sunday() as usize;
    match resolved_interface_language() {
        InterfaceLanguage::En => day.format("%a, %b %-d").to_string(),
        InterfaceLanguage::Ja => format!("{}月{}日({})", day.month(), day.day(), ["日", "月", "火", "水", "木", "金", "土"][weekday]),
        _ => format!("{}月{}日 周{}", day.month(), day.day(), ["日", "一", "二", "三", "四", "五", "六"][weekday]),
    }
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    Frame::new().inner_margin(Margin { top: 12, bottom: 0, ..PAGE_MARGIN }).show(ui, |ui| {
        let w = ui.available_width().max(520.0);
        ui.set_width(w);

        let q = state.history_query.trim().to_lowercase();
        let open_draft = state.history_draft.as_ref().map(|v| v.0);
        let filtered: Vec<_> = state
            .history
            .iter()
            .filter(|rec| {
                // A revision being written stays in sight whatever is searched for.
                q.is_empty() || open_draft == Some(rec.id) || rec.display_text().to_lowercase().contains(&q)
                    || rec.final_text.to_lowercase().contains(&q)
                    || rec.raw_text.to_lowercase().contains(&q)
                    || rec.active_app_name.to_lowercase().contains(&q)
            })
            .cloned()
            .collect();

        if filtered.is_empty() {
            section_card(ui, theme, 42, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    let (sr, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                    paint_tarobird_silhouette(ui.painter(), sr, theme.ink_tertiary);
                    ui.label(
                        RichText::new(ui_text(if state.history.is_empty() {
                            "还没有上屏记录"
                        } else {
                            "没有匹配的历史记录"
                        }))
                        .font(theme.font_bold(TypeScale::Section))
                        .color(theme.ink_secondary),
                    );
                    ui.label(
                        RichText::new(ui_text(if state.history.is_empty() {
                            "说过的每一句都会留在这里，点开能看到原文。"
                        } else {
                            "换个词试试，或清除搜索。"
                        }))
                            .font(theme.font(TypeScale::Action))
                            .color(theme.ink_tertiary),
                    );
                });
            });
            return;
        }

        let mut picked = None;
        ScrollArea::vertical().id_salt("history_list_scroll").auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(w);
            section_card(ui, theme, 0, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut last = None;
                for rec in &filtered {
                    let day = rec.timestamp.with_timezone(&Local).date_naive();
                    if last != Some(day) {
                        let above = if last.is_none() { 13.0 } else { 20.0 };
                        Frame::new().inner_margin(Margin { left: PAD as i8, right: 0, top: above as i8, bottom: 2 }).show(ui, |ui| {
                            ui.label(RichText::new(day_name(day)).font(theme.font_bold(TypeScale::Note)).color(theme.accent));
                        });
                        last = Some(day);
                    } else {
                        row_divider(ui, theme);
                    }
                    ui.push_id(rec.id, |ui| picked = record_row(ui, theme, state, rec).or(picked.take()));
                }
                ui.add_space(4.0);
            });
            ui.add_space(24.0);
        });

        match picked {
            Some(Picked::Toggle(id)) => state.history_open = if state.history_open == Some(id) { None } else { Some(id) },
            Some(Picked::Copy(id, text)) => state.copy_history_item(id, &text),
            Some(Picked::Revise(id, text)) => state.history_draft = Some((id, text, Vec::new())),
            Some(Picked::Delete(id)) => {
                state.history_draft.take_if(|draft| draft.0 == id);
                state.delete_history_item(id);
            }
            Some(Picked::Cancel) => state.history_draft = None,
            Some(Picked::Save(id, text, pairs)) => state.revise_history(id, &text, &pairs),
            None => {}
        }
    });
}

const PAD: f32 = 16.0;
const META_W: f32 = 136.0;
const TOOL_W: f32 = 28.0;

enum Picked {
    Toggle(Uuid),
    Copy(Uuid, String),
    Revise(Uuid, String),
    Delete(Uuid),
    Cancel,
    Save(Uuid, String, Vec<qingyu_core::history::Correction>),
}

/// What was written, where and when. A click shows how it came about.
fn record_row(ui: &mut Ui, theme: &Theme, state: &mut AppState, rec: &HistoryRecord) -> Option<Picked> {
    let mut picked = None;
    let revising = state.history_draft.as_ref().is_some_and(|v| v.0 == rec.id);
    let open = state.history_open == Some(rec.id);
    let width = ui.available_width();
    let text_w = width - PAD * 2.0 - META_W - TOOL_W * 3.0 - 28.0;
    // Folded to two lines, so blank ones must not count.
    let text = if open { rec.display_text().to_owned() } else { rec.display_text().lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("  ") };
    let font = theme.font(TypeScale::Body);
    let line_h = (font.size * 1.5).round();
    let mut job = LayoutJob::single_section(text, TextFormat { font_id: font, color: theme.ink, line_height: Some(line_h), ..Default::default() });
    job.wrap.max_width = text_w;
    if !open {
        job.wrap.max_rows = 2;
    }
    let words = ui.painter().layout_job(job);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, words.size().y + 22.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, open, rec.display_text()));
    if resp.clicked() {
        picked = Some(Picked::Toggle(rec.id));
    }
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let top = rect.top() + 11.0;
        p.galley(pos2(rect.left() + PAD, top), words, theme.ink);
        // The time is always whole. A long name makes way for it.
        let small = theme.font(TypeScale::Note);
        let middle = top + line_h * 0.5;
        let clock = rec.timestamp.with_timezone(&Local).format("%H:%M").to_string();
        let clock = p.layout_no_wrap(clock, small.clone(), theme.ink_tertiary);
        let x = rect.right() - PAD - clock.size().x;
        let app = elided_galley(p, &rec.active_app_name, small, theme.ink_tertiary, META_W - clock.size().x - 8.0);
        p.galley(pos2(x - 8.0 - app.size().x, middle - app.size().y * 0.5), app, theme.ink_tertiary);
        p.galley(pos2(x, middle - clock.size().y * 0.5), clock, theme.ink_tertiary);

        if open || resp.contains_pointer() || resp.has_focus() {
            let copied = state.copied_history_id.is_some_and(|(id, _)| id == rec.id);
            let copy = if copied { (Icon::CheckCircle, "已复制", theme.ready()) } else { (Icon::Copy, "复制", theme.ink_secondary) };
            let tools = [Some(copy), state.history_draft.is_none().then_some((Icon::Edit, "修订", theme.ink_secondary)), Some((Icon::Trash, "删除", theme.ink_secondary))];
            let left = rect.right() - PAD - META_W - 14.0 - TOOL_W * 3.0;
            for (i, tool) in tools.into_iter().enumerate() {
                let Some((icon, name, ink)) = tool else { continue };
                let at = Rect::from_center_size(pos2(left + TOOL_W * (i as f32 + 0.5), middle), vec2(TOOL_W, 24.0));
                let name = ui_text(name);
                let button = ui.interact(at, ui.id().with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&name);
                button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
                let ink = if button.hovered() { theme.ink } else { ink };
                paint_icon(ui.painter(), Rect::from_center_size(at.center(), vec2(14.0, 14.0)), icon, ink);
                if button.clicked() {
                    picked = Some(match i {
                        0 => Picked::Copy(rec.id, rec.display_text().to_owned()),
                        1 => Picked::Revise(rec.id, rec.display_text().to_owned()),
                        _ => Picked::Delete(rec.id),
                    });
                }
            }
        }
    }
    if open || revising {
        Frame::new().inner_margin(Margin { left: PAD as i8, right: PAD as i8, top: 0, bottom: 12 }).show(ui, |ui| {
            ui.set_width(width - PAD * 2.0);
            ui.spacing_mut().item_spacing.y = 5.0;
            details(ui, theme, rec);
            if revising {
                ui.add_space(5.0);
                picked = revision(ui, theme, state, rec).or(picked.take());
            }
        });
    }
    picked
}

fn details(ui: &mut Ui, theme: &Theme, rec: &HistoryRecord) {
    let mut how = vec![rec.asr_engine_label.clone()];
    if rec.asr_latency_ms > 0 {
        how.push(format!("{} ms", rec.asr_latency_ms));
    }
    how.push(rec.selected_style.title());
    let lines = [
        rec.revised_text.is_some().then(|| ui_text_fmt("上屏时：{0}", &[&rec.final_text])),
        (rec.raw_text != rec.final_text).then(|| ui_text_fmt("原文：{0}", &[&rec.raw_text])),
        Some(how.join(" · ")),
    ];
    for line in lines.into_iter().flatten() {
        ui.add(egui::Label::new(RichText::new(line).font(theme.font(TypeScale::Note)).color(theme.ink_tertiary)).selectable(true).wrap());
    }
}

fn revision(ui: &mut Ui, theme: &Theme, state: &mut AppState, rec: &HistoryRecord) -> Option<Picked> {
    let (_, text, excluded) = state.history_draft.as_mut()?;
    let mut picked = None;
    ui.spacing_mut().item_spacing.y = 8.0;
    ui.add(TextEdit::multiline(text).desired_width(f32::INFINITY).font(theme.font(TypeScale::Body)).desired_rows(3));
    inline_diff_view(ui, theme, &TextDiff::diff(rec.display_text(), text));
    let mut pairs = qingyu_core::history::Correction::review_with_learning(rec, text, &state.entries, &state.learned);
    let replay = text == rec.display_text() && rec.revised_text.is_some() && !pairs.is_empty();
    if pairs.is_empty() && text != rec.display_text() {
        ui.weak(ui_text("这次只保存文字，没有可学习的词条"));
    }
    if !pairs.is_empty() {
        ui.strong(ui_text("记住以下纠正"));
    }
    for pair in &pairs {
        let mut checked = !excluded.contains(pair);
        ui.horizontal_wrapped(|ui| {
            if ui.checkbox(&mut checked, format!("{}  →  {}", pair.from, pair.to)).changed() {
                if checked { excluded.retain(|v| v != pair); } else { excluded.push(pair.clone()); }
            }
            ui.weak(ui_text(if pair.appears_in_transcript(&rec.raw_text) {
                "识别原文中已有"
            } else if rec.selected_style == qingyu_core::CandidateStyle::AiPolished {
                "润色后出现"
            } else {
                "仅在整理后出现"
            }));
        });
    }
    pairs.retain(|p| !excluded.contains(p));
    ui.horizontal(|ui| {
        let can_save = !text.trim().is_empty() && (text != rec.display_text() || (replay && !pairs.is_empty()));
        if crate::widgets::primary_button_enabled(ui, theme, &ui_text(if replay { "记入词库" } else { "保存修订" }), None, can_save).clicked() {
            picked = Some(Picked::Save(rec.id, text.clone(), pairs));
        }
        if secondary_button(ui, theme, &ui_text("取消"), None).clicked() {
            picked = Some(Picked::Cancel);
        }
    });
    picked
}
