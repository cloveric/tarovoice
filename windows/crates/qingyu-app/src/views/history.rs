use chrono::Local;
use egui::{
    vec2, Align, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, RichText, ScrollArea,
    Sense, Stroke, TextEdit, Ui,
};
use qingyu_core::{ui_text, ui_text_fmt, TextDiff};
use uuid::Uuid;

use crate::icons::{draw_icon, icon_for_scene, paint_tarobird_silhouette, Icon};
use crate::state::{AppState, HISTORY_UNDO};
use crate::theme::{Theme, TypeScale};
use crate::widgets::{
    danger_button, engine_location_badge, fit_text, icon_button, inline_diff_view, page_subtitle, page_title_bar, pill_tag,
    secondary_button, section_card, PAGE_MARGIN,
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
        } else if danger_button(ui, theme, &ui_text("清空历史"), Some(Icon::Trash)).clicked() {
            state.history_confirm_clear = true;
        }
    });
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let full_h = ui.available_height();
    Frame::new().inner_margin(PAGE_MARGIN).show(ui, |ui| {
        let w = ui.available_width().max(520.0);
        ui.set_width(w);
        ui.set_min_height((full_h - PAGE_MARGIN.sum().y).max(360.0));
        ui.spacing_mut().item_spacing.y = 16.0;

        page_subtitle(ui, theme, &ui_text("仅保存在本机独立目录中，方便回查、复制，以及为续写联想提供个人习惯参考。"));

        // Search box
        Frame::new()
            .fill(theme.surface)
            .stroke(Stroke::new(1.0_f32, theme.border))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(w - 26.0);
                ui.horizontal(|ui| {
                    draw_icon(ui, Icon::Search, 15.0, theme.ink_tertiary);
                    ui.add(
                        TextEdit::singleline(&mut state.history_query)
                            .frame(false)
                            .font(theme.font(TypeScale::Body))
                            .text_color(theme.ink)
                            .hint_text(
                                RichText::new(ui_text("搜索历史转写内容或目标应用…"))
                                    .font(theme.font(TypeScale::Body))
                                    .color(theme.ink_tertiary),
                            )
                            .desired_width((w - 84.0).max(160.0)),
                    );
                    if !state.history_query.is_empty() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if draw_icon(ui, Icon::XCircle, 16.0, theme.ink_tertiary)
                                .interact(Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text(ui_text("清除搜索词"))
                                .clicked()
                            {
                                state.history_query.clear();
                            }
                        });
                    }
                });
            });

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
                            "在「试写与浮窗」中确认一次候选上屏后，这里会保留原文与润色结果对比。"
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

        let mut save = None;
        let mut copy_req: Option<(Uuid, String)> = None;
        let mut del_req: Option<Uuid> = None;
        let mut toggle_diff: Option<Uuid> = None;
        let copied_id = state.copied_history_id.map(|(id, _)| id);

        ScrollArea::vertical()
            .id_salt("history_list_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 10.0;
                for rec in &filtered {
                    let is_copied = copied_id == Some(rec.id);
                    let has_diff = rec.raw_text != rec.display_text();
                    let show_diff = state.history_diff_ids.contains(&rec.id);
                    let ts = rec.timestamp.with_timezone(&Local).format("%m-%d %H:%M:%S").to_string();

                    section_card(ui, theme, 14, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                if icon_button(ui, theme, Icon::Trash, 24.0, 13.5, theme.ink_tertiary, Color32::TRANSPARENT, false, &ui_text("删除")).clicked() {
                                    del_req = Some(rec.id);
                                }
                                let cp_resp = ui
                                    .horizontal(|ui| {
                                        ui.style_mut().interaction.selectable_labels = false;
                                        ui.spacing_mut().item_spacing.x = 3.0;
                                        if is_copied {
                                            draw_icon(ui, Icon::CheckCircle, 13.0, theme.success);
                                        }
                                        ui.label(
                                            RichText::new(ui_text(if is_copied { "已复制" } else { "复制" }))
                                                .font(theme.font(TypeScale::Note))
                                                .color(if is_copied { theme.success } else { theme.accent }),
                                        );
                                    })
                                    .response
                                    .interact(Sense::click())
                                    .on_hover_cursor(CursorIcon::PointingHand);
                                if cp_resp.clicked() {
                                    copy_req = Some((rec.id, rec.display_text().to_owned()));
                                }
                                if has_diff {
                                    let d_resp = ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new(ui_text(if show_diff { "隐藏对比" } else { "对比原文" }))
                                                    .font(theme.font(TypeScale::Note))
                                                    .color(theme.ink_secondary),
                                            )
                                            .sense(Sense::click()),
                                        )
                                        .on_hover_cursor(CursorIcon::PointingHand);
                                    if d_resp.clicked() {
                                        toggle_diff = Some(rec.id);
                                    }
                                }
                                ui.label(RichText::new(&ts).font(theme.font(TypeScale::Caption)).color(theme.ink_tertiary));
                                // Whatever the names, the time and the buttons keep their place.
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 7.0;
                                    let mut engine = rec.asr_engine_label.clone();
                                    if rec.asr_latency_ms > 0 {
                                        engine += &format!(" · {} ms", rec.asr_latency_ms);
                                    }
                                    let app_w = ui.available_width() * 0.4;
                                    let app = fit_text(ui, &rec.active_app_name, theme.font(TypeScale::Caption), app_w);
                                    pill_tag(ui, theme, &app, theme.accent, theme.accent_soft, Color32::TRANSPARENT, Some(icon_for_scene(rec.scene)))
                                        .on_hover_text(&rec.active_app_name);
                                    pill_tag(ui, theme, &rec.selected_style.title(), theme.ink_secondary, theme.surface_subtle, Color32::TRANSPARENT, None);
                                    engine_location_badge(ui, theme, rec.engine_location, true);
                                    let engine = RichText::new(engine).font(theme.font(TypeScale::Caption)).color(theme.ink_tertiary);
                                    ui.add(egui::Label::new(engine).truncate());
                                });
                            });
                        });

                        ui.add(
                            egui::Label::new(
                                RichText::new(rec.display_text())
                                    .font(theme.font_bold(TypeScale::Body))
                                    .color(theme.ink),
                            )
                            .selectable(true)
                            .wrap(),
                        );

                        if rec.revised_text.is_some() {
                            ui.label(RichText::new(ui_text_fmt("上屏时：{0}", &[&rec.final_text]))
                                .font(theme.font(TypeScale::Note)).color(theme.ink_secondary));
                        }
                        if state.history_draft.as_ref().is_some_and(|v| v.0 == rec.id) {
                            let (_, text, excluded) = state.history_draft.as_mut().unwrap();
                            let mut cancel = false;
                            ui.push_id(rec.id, |ui| {
                                ui.add(TextEdit::multiline(text).desired_width(f32::INFINITY)
                                    .font(theme.font(TypeScale::Body)).desired_rows(3));
                                inline_diff_view(ui, theme, &TextDiff::diff(rec.display_text(), text));
                                let mut pairs = qingyu_core::history::Correction::review_with_learning(rec, text, &state.entries, &state.learned);
                                let replay = text == rec.display_text() && rec.revised_text.is_some() && !pairs.is_empty();
                                if pairs.is_empty() && text != rec.display_text() {
                                    ui.weak(ui_text("这次只保存文字，没有可学习的词条"));
                                }
                                if !pairs.is_empty() { ui.strong(ui_text("记住以下纠正")); }
                                for pair in &pairs {
                                    let mut checked = !excluded.contains(pair);
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.checkbox(&mut checked, format!("{}  →  {}",pair.from,pair.to)).changed() {
                                            if checked { excluded.retain(|v|v!=pair); } else { excluded.push(pair.clone()); }
                                        }
                                        ui.weak(ui_text(if pair.appears_in_transcript(&rec.raw_text) { "识别原文中已有" } else if rec.selected_style == qingyu_core::CandidateStyle::AiPolished { "润色后出现" } else { "仅在整理后出现" }));
                                    });
                                }
                                ui.horizontal(|ui| {
                                    if crate::widgets::primary_button_enabled(ui,theme,&ui_text(if replay { "记入词库" } else { "保存修订" }),None,
                                        !text.trim().is_empty() && (text != rec.display_text() || (replay && pairs.iter().any(|p| !excluded.contains(p))))).clicked() {
                                        pairs.retain(|p|!excluded.contains(p));
                                        save = Some((rec.id,text.clone(),pairs));
                                    }
                                    cancel = secondary_button(ui,theme,&ui_text("取消"),None).clicked();
                                });
                            });
                            if cancel { state.history_draft = None; }
                        } else if state.history_draft.is_none() && ui.link(ui_text("修订")).clicked() {
                            state.history_draft = Some((rec.id,rec.display_text().to_owned(),Vec::new()));
                        }
                        if has_diff {
                            if show_diff {
                                let segs = TextDiff::diff(&rec.raw_text, rec.display_text());
                                Frame::new()
                                    .fill(theme.surface_subtle)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        inline_diff_view(ui, theme, &segs);
                                    });
                            } else {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(ui_text_fmt("原文：{0}", &[&rec.raw_text]))
                                            .font(theme.font(TypeScale::Note))
                                            .color(theme.ink_tertiary),
                                    )
                                    .wrap(),
                                );
                            }
                        }
                    });
                }
            });

        if let Some((id, text, pairs)) = save { state.revise_history(id, &text, &pairs); }
        if let Some((id, text)) = copy_req {
            state.copy_history_item(id, &text);
        }
        if let Some(id) = del_req {
            if state.history_draft.as_ref().is_some_and(|v| v.0 == id) { state.history_draft = None; }
            state.delete_history_item(id);
        }
        if let Some(id) = toggle_diff {
            if !state.history_diff_ids.remove(&id) {
                state.history_diff_ids.insert(id);
            }
        }
    });
}
