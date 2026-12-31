// SPDX-License-Identifier: AGPL-3.0-only
use crate::look::{BACK, EDGE, FIELD, GOLD, MUTED, PANEL, TEXT, hex};
use crate::stash_state::now_secs;
use gpui::{AnyElement, FontWeight, div, prelude::*, px};

mod sales;
mod settings;
mod todo;
mod wealth;
pub use sales::{SALES_BUTTONS, SalesState};
pub use settings::{SETTINGS_BUTTONS, SettingsForm, assistant_command, format_settings_status};
pub use todo::{TODO_BUTTONS, ToDoState, TodoItem};
pub use wealth::WealthState;

/// Modal dialog state inside the GPUI window (the app).
#[derive(Debug, Clone)]
pub enum ActiveDialog {
    Price { title: String, action: String, item_idx: usize, leaves: bool, amount: String, currency: String },
    Input { title: String, prompt: String, value: String, kind: String },
    Text { title: String, body: String },
    Mods { title: String, item_text: String, choices: Vec<(String, Option<f64>, bool)> },
}

pub fn render_dialog_backdrop(title: &str, body: AnyElement, footer: AnyElement) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .bg(crate::look::hex_alpha(0x000000, 175))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(460.0))
                .bg(hex(PANEL))
                .border_1()
                .border_color(hex(GOLD))
                .rounded(px(6.0))
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(GOLD)).child(title.to_owned()))
                .child(div().bg(hex(BACK)).border_1().border_color(hex(EDGE)).rounded(px(4.0)).p(px(10.0)).child(body))
                .child(div().flex().flex_row().justify_end().gap(px(8.0)).child(footer)),
        )
        .into_any_element()
}

pub fn text_box(value: &str, active: bool, placeholder: &str) -> AnyElement {
    let shown = if value.is_empty() { placeholder } else { value };
    let color = if value.is_empty() { MUTED } else { TEXT };
    div()
        .px(px(8.0))
        .py(px(5.0))
        .rounded(px(4.0))
        .bg(hex(FIELD))
        .border_1()
        .border_color(hex(if active { GOLD } else { EDGE }))
        .text_size(px(12.5))
        .text_color(hex(color))
        .child(if active { format!("{shown}|") } else { shown.to_owned() })
        .into_any_element()
}

pub fn _touch_now() -> f64 {
    now_secs()
}
