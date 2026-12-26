use egui::{Frame, Margin, ScrollArea, Ui};
use qingyu_core::{ui_text, AppearanceMode};

use crate::icons::Icon;
use crate::pearl_views::gallery;
use crate::state::AppState;
use crate::theme::Theme;
use crate::widgets::{page_title_bar, section_card, segments_row, PAGE_MARGIN};

pub fn title_bar(ui: &mut Ui, theme: &Theme, _state: &mut AppState) {
    page_title_bar(ui, theme, &ui_text("主题"), |_| {});
}

pub fn render(ui: &mut Ui, theme: &Theme, state: &mut AppState) {
    ScrollArea::vertical().id_salt("theme_scroll").auto_shrink([false, false]).show(ui, |ui| {
        Frame::new().inner_margin(Margin { top: 8, ..PAGE_MARGIN }).show(ui, |ui| {
            let w = ui.available_width().max(560.0);
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 14.0;
            gallery(ui, theme, state);
            ui.add_space(6.0);
            section_card(ui, theme, 0, |ui| {
                let items = [AppearanceMode::System, AppearanceMode::Light, AppearanceMode::Dark].map(|m| (m, m.title()));
                let now = state.settings.appearance_mode;
                if let Some(mode) = segments_row(ui, theme, Icon::Contrast, &ui_text("深浅外观"), "", now, &items, 76.0) {
                    state.settings.appearance_mode = mode;
                    state.persist_settings();
                }
            });
        });
    });
}
