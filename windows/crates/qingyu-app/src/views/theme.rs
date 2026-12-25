use egui::{
    vec2, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, Ui,
};
use qingyu_core::{ui_text, AppearanceMode};

use crate::hud::render_candidate_hud;
use crate::pearl_views::gallery;
use crate::state::AppState;
use crate::theme::{with_alpha, Theme, TypeScale};
use crate::widgets::{
    page_subtitle, page_title_bar, section_card, segmented_control, split_row, text_width, title_row, wrapped_height, PAGE_MARGIN,
};

pub fn title_bar(ui: &mut Ui, theme: &Theme, _state: &mut AppState) {
    page_title_bar(ui, theme, &ui_text("主题"), |_| {});
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    let preview_session = state.theme_preview_session().clone();

    ScrollArea::vertical()
        .id_salt("theme_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new().inner_margin(PAGE_MARGIN).show(ui, |ui| {
                let w = ui.available_width().max(560.0);
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 18.0;

                page_subtitle(ui, theme, &ui_text("选颜色和深浅。下面能看到浮窗的样子。"));

                // 1. The pearls
                gallery(ui, theme, state);

                // 2. Light or dark
                section_card(ui, theme, 18, |ui| {
                    const TABS: f32 = 360.0;
                    let title = ui_text("深浅外观");
                    let note = ui_text("选择「跟随系统」时会随系统浅深色自动切换");
                    let (title_font, note_font) = (theme.font_bold(TypeScale::Section), theme.font(TypeScale::Note));
                    split_row(
                        ui,
                        vec2(TABS, 38.0),
                        |ui, w| wrapped_height(ui, &title, title_font.clone(), w) + 4.0 + wrapped_height(ui, &note, note_font.clone(), w),
                        |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.label(RichText::new(&title).font(title_font.clone()).color(theme.ink));
                                ui.add(egui::Label::new(RichText::new(&note).font(note_font.clone()).color(theme.ink_tertiary)).wrap());
                            });
                        },
                        |ui| {
                            let mut mode = state.settings.appearance_mode;
                            let items = [AppearanceMode::System, AppearanceMode::Light, AppearanceMode::Dark].map(|m| (m, m.title()));
                            if segmented_control(ui, theme, &mut mode, &items, TABS, 38.0) {
                                state.settings.appearance_mode = mode;
                                state.persist_settings();
                            }
                        },
                    );
                });

                // 3. Static floating HUD style preview
                section_card(ui, theme, 18, |ui| {
                    let iw = ui.available_width();
                    ui.spacing_mut().item_spacing.y = 12.0;
                    let title = ui_text("浮窗样式预览");
                    let note = ui_text("预览会随上方设置变化");
                    let note_w = text_width(ui, &note, theme.font(TypeScale::Note));
                    let note_rt = RichText::new(note)
                        .font(theme.font(TypeScale::Note))
                        .color(theme.ink_tertiary);
                    if text_width(ui, &title, theme.font_bold(TypeScale::Section)) + note_w + 24.0 <= iw {
                        title_row(ui, theme, None, &title, vec2(note_w, 18.0), |ui| {
                            ui.label(note_rt);
                        });
                    } else {
                        ui.label(
                            RichText::new(title)
                                .font(theme.font_bold(TypeScale::Section))
                                .color(theme.ink),
                        );
                        ui.add(egui::Label::new(note_rt).wrap());
                    }

                    Frame::new()
                        .fill(with_alpha(theme.sidebar, 0.65))
                        .stroke(Stroke::new(1.0_f32, theme.border))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::symmetric(16, 22))
                        .show(ui, |ui| {
                            let avail = ui.available_width();
                            ui.set_width(avail);
                            ui.style_mut().interaction.selectable_labels = false;
                            let mut dummy = Vec::new();

                            ui.vertical_centered(|ui| {
                                ui.spacing_mut().item_spacing.y = 8.0;
                                ui.label(
                                    RichText::new(ui_text("候选浮窗"))
                                        .font(theme.font(TypeScale::Caption))
                                        .color(theme.ink_tertiary),
                                );
                            });
                            let hud_w = theme.hud_width();
                            let pad_left = ((avail - hud_w) * 0.5).max(0.0);
                            ui.horizontal(|ui| {
                                if pad_left > 0.0 {
                                    ui.add_space(pad_left);
                                }
                                render_candidate_hud(
                                    ui,
                                    theme,
                                    state.logo_texture.as_ref(),
                                    &preview_session,
                                    None,
                                    None,
                                    false,
                                    false,
                                    "theme_preview_cand",
                                    &mut dummy,
                                );
                            });

                        });
                });
            });
        });
}
