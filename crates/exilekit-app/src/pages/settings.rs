// SPDX-License-Identifier: AGPL-3.0-only
use crate::look::{BAD, EDGE, GOLD, GOOD, MUTED, PANEL, hex, pob_install_dir, render_button_visual, render_icon_button, section_head, tooltip_view};
use crate::overlay;
use crate::pages::{ActiveDialog, text_box};
use crate::window::{AppWindow, TextFieldFocus};
use exilekit::stash_jobs::{self, Options};
use exilekit::stash_tab;
use exilekit::{config, pob_engine};
use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

pub const SETTINGS_BUTTONS: &[(&str, &str)] = &[
    ("Save", "Saves the settings to config.json and app options."),
    ("Undo", "Reverts unsaved changes back to the saved settings."),
    ("Copy MCP command", "Copies the Claude Code command to register the exilekit-cli MCP server."),
    ("Import character now", "Fetches your live character into Path of Building."),
];

/// Claude Code MCP registration command pointing to the Rust `exilekit-cli mcp` binary.
pub fn assistant_command(home: &Path) -> String {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(if cfg!(windows) { "exilekit-cli.exe" } else { "exilekit-cli" })))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| home.join("target").join("release").join("exilekit-cli.exe"));
    format!("claude mcp add --scope user pob -- \"{}\" mcp", exe.display())
}

#[derive(Debug, Clone)]
pub struct SettingsForm {
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub league: String,
    pub character: String,
    pub account: String,
    pub build: String,
    pub skills: String,
    pub budgets: String,
    pub ehp_weight: String,
    pub min_sell: String,
    pub max_cost: String,
    pub price_key: String,
    pub craft: bool,
    pub reuse_history: bool,
    pub price_after_collecting: bool,
    pub auto_import: bool,
    pub check_version: bool,
    pub models_status: String,
    pub said: String,
    pub error: bool,
}

impl SettingsForm {
    pub fn load(config_path: PathBuf, data_dir: PathBuf) -> Self {
        let raw = config::read(&config_path).unwrap_or_default();
        let opts = stash_jobs::options(&data_dir);
        let str_of = |k: &str, d: &str| raw.get(k).and_then(Value::as_str).unwrap_or(d).to_owned();
        let skills = raw.get("skills").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        let budgets = raw
            .get("budgets")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).map(|v| format!("{v}")).collect::<Vec<_>>().join(", "))
            .unwrap_or_else(|| "20, 100, 500".into());
        let ehp = raw.get("ehp_weight").and_then(Value::as_f64).map_or_else(|| "0.5".into(), |v| format!("{v}"));
        let league = str_of("league", "Standard");
        let models_status = Self::describe_models(&data_dir, &league);
        SettingsForm {
            config_path,
            data_dir,
            league,
            character: str_of("character", ""),
            account: str_of("account", ""),
            build: str_of("build", ""),
            skills,
            budgets,
            ehp_weight: ehp,
            min_sell: format!("{}", opts.min_sell),
            max_cost: format!("{}", opts.max_cost),
            price_key: opts.price_key,
            craft: opts.craft,
            reuse_history: opts.reuse_history,
            price_after_collecting: opts.price_after_collecting,
            auto_import: opts.auto_import,
            check_version: opts.check_version,
            models_status,
            said: String::new(),
            error: false,
        }
    }

    pub fn describe_models(data_dir: &Path, league: &str) -> String {
        if let Some(kept) = exilekit::estimates::ready(data_dir, league) {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
            let active = if kept.useful { "active" } else { "collecting more data" };
            format!(
                "Price models (Rust GBDT, {active}): trained on {} items ({} class models, order {:.2}, half within x{:.1}), {}.",
                kept.examples,
                kept.classes,
                kept.order,
                kept.half_within,
                stash_tab::age((now - kept.trained_at).max(0.0))
            )
        } else {
            "Price models (Rust GBDT): not trained for this league yet. Trains automatically once enough items are priced, or click Train price models.".into()
        }
    }

    pub fn save(&mut self) -> Result<Options, String> {
        let ehp: f64 = self.ehp_weight.trim().parse().map_err(|_| "ehp_weight must be a number".to_owned())?;
        let min_sell: f64 = self.min_sell.trim().parse().map_err(|_| "min_sell must be a number".to_owned())?;
        let max_cost: f64 = self.max_cost.trim().parse().map_err(|_| "max_cost must be a number".to_owned())?;
        let budgets: Vec<f64> = self
            .budgets
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.parse::<f64>().map_err(|_| format!("invalid budget: {s}")))
            .collect::<Result<Vec<_>, _>>()?;
        let skills = skill_names(&self.skills);
        let price_key = stash_jobs::hotkey(if self.price_key.trim().is_empty() { "Alt+E" } else { &self.price_key })?.0;

        let mut existing = config::read(&self.config_path).unwrap_or_default();
        existing.insert("league".into(), json!(self.league.trim()));
        existing.insert("character".into(), json!(self.character.trim()));
        existing.insert("account".into(), json!(self.account.trim()));
        existing.insert("build".into(), json!(self.build.trim()));
        existing.insert("skills".into(), json!(skills));
        existing.insert("budgets".into(), json!(budgets));
        existing.insert("ehp_weight".into(), json!(ehp));
        config::write(&self.config_path, &existing).map_err(|e| e.to_string())?;

        let mut opts = stash_jobs::options(&self.data_dir);
        opts.min_sell = min_sell;
        opts.max_cost = max_cost;
        opts.price_key = price_key;
        opts.craft = self.craft;
        opts.reuse_history = self.reuse_history;
        opts.price_after_collecting = self.price_after_collecting;
        opts.auto_import = self.auto_import;
        opts.check_version = self.check_version;
        let patch = Map::from_iter([
            ("min_sell".into(), json!(opts.min_sell)),
            ("max_cost".into(), json!(opts.max_cost)),
            ("price_key".into(), json!(opts.price_key)),
            ("craft".into(), json!(opts.craft)),
            ("reuse_history".into(), json!(opts.reuse_history)),
            ("price_after_collecting".into(), json!(opts.price_after_collecting)),
            ("auto_import".into(), json!(opts.auto_import)),
            ("check_version".into(), json!(opts.check_version)),
        ]);
        stash_jobs::remember(&self.data_dir, &patch).map_err(|e| e.to_string())?;

        self.models_status = Self::describe_models(&self.data_dir, self.league.trim());
        self.said = "Saved.".into();
        self.error = false;
        Ok(opts)
    }

    pub fn undo(&mut self) {
        *self = Self::load(self.config_path.clone(), self.data_dir.clone());
        self.said = "Reverted.".into();
    }
}

fn skill_names(typed: &str) -> Vec<String> {
    typed.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// The chosen skills with this one added at the end, or without it.
pub fn toggled_skill(typed: &str, name: &str) -> String {
    let mut all = skill_names(typed);
    let before = all.len();
    all.retain(|skill| skill != name);
    if all.len() == before {
        all.push(name.into());
    }
    all.join(", ")
}

pub fn format_settings_status(said: &str, is_err: bool) -> AnyElement {
    div()
        .text_size(px(12.5))
        .text_color(hex(if is_err {
            BAD
        } else if said == "Saved." {
            GOOD
        } else {
            MUTED
        }))
        .child(said.to_owned())
        .into_any_element()
}

impl AppWindow {
    pub(crate) fn poll_character_import(&mut self) -> bool {
        let Some(rx) = &self.import_rx else { return false };
        let Ok(res) = rx.try_recv() else { return false };
        self.import_rx = None;
        let body = match res {
            Ok(txt) => {
                self.stash.settings_changed();
                txt
            }
            Err(err) => format!("Import failed: {err}"),
        };
        self.dialog = Some(ActiveDialog::Text { title: "Import character".into(), body });
        true
    }

    pub(crate) fn poll_models_install(&mut self) -> bool {
        let Some(rx) = &self.models_rx else { return false };
        let Ok(res) = rx.try_recv() else { return false };
        self.models_rx = None;
        match res {
            Ok(msg) => {
                self.settings_form.said = msg;
                self.settings_form.error = false;
            }
            Err(err) => {
                self.settings_form.said = format!("no price models: {err}");
                self.settings_form.error = true;
            }
        }
        self.settings_form.models_status = SettingsForm::describe_models(&self.home.join("data"), &self.settings_form.league);
        true
    }

    fn start_models_install(&mut self) {
        if self.models_rx.is_some() {
            return;
        }
        self.settings_form.said = "Training Rust GBDT price models from your saved prices and sales...".into();
        self.settings_form.error = false;
        let (tx, rx) = mpsc::channel();
        let data_dir = self.home.join("data");
        let league = self.settings_form.league.clone();
        let _ = std::thread::Builder::new().name("train-price-models".into()).spawn(move || {
            let res = exilekit::estimates::train(&data_dir, &league)
                .map(|s| format!("Trained Rust GBDT on {} items ({} class models, order {:.2}, half within x{:.1}).", s.examples, s.classes, s.order, s.half_within));
            let _ = tx.send(res);
        });
        self.models_rx = Some(rx);
    }

    fn start_character_import(&mut self) {
        if self.import_rx.is_some() {
            return;
        }
        let pob_dir = pob_install_dir(&self.home);
        if !pob_engine::installed(&pob_dir) {
            self.settings_form.said = "Path of Building 2 is not installed.".into();
            self.settings_form.error = true;
            return;
        }
        self.settings_form.said = "Importing character...".into();
        self.settings_form.error = false;
        let (tx, rx) = mpsc::channel();
        let settings = self.stash.settings.clone();
        let build = self.settings_form.build.clone();
        let character = self.settings_form.character.clone();
        let _ = std::thread::Builder::new().name("import-character".into()).spawn(move || {
            let res = (|| -> Result<String, String> {
                let lua_dir = settings.home.join("lua");
                let cache_dir = settings.home.join("data").join("pob_cache");
                let mut eng = pob_engine::Engine::open(&pob_dir, &lua_dir, &cache_dir)?;
                exilekit::character::pob_sync::sync(&mut eng, &build, &character, &settings)
            })();
            let _ = tx.send(res);
        });
        self.import_rx = Some(rx);
    }

    /// The skills of the build as buttons: the chosen ones first, in their order.
    fn render_skill_choice(&self, label: &str, cx: &mut Context<Self>) -> AnyElement {
        let chosen = skill_names(&self.settings_form.skills);
        let known = &self.stash.fits.skills;
        let most = known.first().map_or(0.0, |(_, dps)| *dps);
        let others = known.iter().filter(|(name, dps)| !chosen.contains(name) && *dps >= most * 0.01).map(|(name, _)| name.clone());
        let mut row = div().flex_1().flex().flex_row().flex_wrap().gap(px(5.0));
        for (n, name) in chosen.iter().cloned().chain(others).enumerate() {
            let on = n < chosen.len();
            let words = match (on, known.iter().any(|(k, _)| *k == name)) {
                (true, true) => format!("{}. {name}", n + 1),
                (true, false) => format!("{}. {name} (not in this build)", n + 1),
                _ => name.clone(),
            };
            row = row.child(render_button_visual(&words, false, on, true).id(gpui::SharedString::from(format!("set-skill-{name}"))).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.settings_form.skills = toggled_skill(&this.settings_form.skills, &name);
                    cx.notify();
                },
            )));
        }
        let help = "Upgrades are measured by the damage of these; the first counts as the main one. Press Save after a change.";
        div()
            .flex()
            .flex_row()
            .gap(px(10.0))
            .child(div().w(px(200.0)).text_size(px(12.5)).text_color(hex(MUTED)).child(label.to_owned()))
            .child(div().flex_1().flex().flex_col().gap(px(4.0)).child(row).child(div().text_size(px(11.5)).text_color(hex(MUTED)).child(help)))
            .into_any_element()
    }

    pub(crate) fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let fields: &[(&'static str, &str, &str)] = &[
            ("league", "League", &self.settings_form.league),
            ("character", "Character", &self.settings_form.character),
            ("account", "Account (Name#1234)", &self.settings_form.account),
            ("build", "Build XML name", &self.settings_form.build),
            ("skills", "Your damage skills", &self.settings_form.skills),
            ("budgets", "Budgets (exalted)", &self.settings_form.budgets),
            ("ehp_weight", "EHP weight", &self.settings_form.ehp_weight),
            ("min_sell", "Minimum sell price (ex)", &self.settings_form.min_sell),
            ("max_cost", "Max crafting cost (ex)", &self.settings_form.max_cost),
            ("price_key", "Price check hotkey", &self.settings_form.price_key),
        ];

        let mut form = div().flex().flex_col().gap(px(8.0)).max_w(px(580.0));
        for &(key, label, val) in fields {
            if key == "skills" && !self.stash.fits.skills.is_empty() {
                form = form.child(self.render_skill_choice(label, cx));
                continue;
            }
            let active = self.focused_field == TextFieldFocus::Setting(key);
            form = form.child(
                div().flex().flex_row().items_center().gap(px(10.0)).child(div().w(px(200.0)).text_size(px(12.5)).text_color(hex(MUTED)).child(label.to_owned())).child(
                    div()
                        .id(gpui::SharedString::from(format!("set-{key}")))
                        .flex_1()
                        .cursor_text()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.focused_field = TextFieldFocus::Setting(key);
                            cx.notify();
                        }))
                        .child(text_box(val, active, "")),
                ),
            );
        }

        let mcp_cmd = assistant_command(&self.home);
        let mcp_copy = mcp_cmd.clone();

        div()
            .id("settings-scroll")
            .size_full()
            .overflow_y_scroll()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(div().text_size(px(16.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(GOLD)).child("Settings"))
            .child(form)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(render_button_visual("Craft while pricing", false, self.settings_form.craft, true).id("set-craft").on_click(cx.listener(|this, _, _, cx| {
                        this.settings_form.craft = !this.settings_form.craft;
                        cx.notify();
                    })))
                    .child(render_button_visual("Use learned prices", false, self.settings_form.reuse_history, true).id("set-reuse").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.settings_form.reuse_history = !this.settings_form.reuse_history;
                            cx.notify();
                        },
                    )))
                    .child(render_button_visual("Price after collecting", false, self.settings_form.price_after_collecting, true).id("set-pac").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.settings_form.price_after_collecting = !this.settings_form.price_after_collecting;
                            cx.notify();
                        },
                    )))
                    .child(render_button_visual("Auto-import public tabs", false, self.settings_form.auto_import, true).id("set-autoimp").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.settings_form.auto_import = !this.settings_form.auto_import;
                            cx.notify();
                        },
                    )))
                    .child(render_button_visual("Check for updates", false, self.settings_form.check_version, true).id("set-ver").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.settings_form.check_version = !this.settings_form.check_version;
                            cx.notify();
                        },
                    ))),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .items_center()
                    .child(render_button_visual("Save", true, false, true).id("set-save").on_click(cx.listener(|this, _, _, cx| {
                        match this.settings_form.save() {
                            Ok(opts) => {
                                this.stash.reload_options(&opts);
                                this.stash.settings_changed();
                            }
                            Err(err) => {
                                this.settings_form.said = err;
                                this.settings_form.error = true;
                            }
                        }
                        cx.notify();
                    })))
                    .child(render_button_visual("Undo", false, false, true).id("set-undo").on_click(cx.listener(|this, _, _, cx| {
                        this.settings_form.undo();
                        cx.notify();
                    })))
                    .child(render_icon_button("Import character now", Some("character"), false, false, self.import_rx.is_none()).id("set-impchar").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.start_character_import();
                            cx.notify();
                        },
                    )))
                    .child(format_settings_status(&self.settings_form.said, self.settings_form.error)),
            )
            .child(section_head("Price models (Rust GBDT)"))
            .child(
                div()
                    .p(px(10.0))
                    .bg(hex(PANEL))
                    .border_1()
                    .border_color(hex(EDGE))
                    .rounded(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(div().text_size(px(12.5)).text_color(hex(MUTED)).child(self.settings_form.models_status.clone()))
                    .child(
                        div().child(
                            render_icon_button("Train price models", Some("import"), false, false, self.models_rx.is_none())
                                .id("set-models")
                                .tooltip(|_, cx| {
                                    tooltip_view(
                                        "Train price models",
                                        "Trains pure-Rust Gradient Boosted Decision Trees from your saved searches, downloaded listings, combinations, and sales in data/exilekit.db. Retrains automatically as more prices accumulate.",
                                        "",
                                        cx,
                                    )
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_models_install();
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .child(section_head("Claude Code MCP"))
            .child(
                div()
                    .p(px(8.0))
                    .bg(hex(PANEL))
                    .border_1()
                    .border_color(hex(EDGE))
                    .rounded(px(4.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(div().text_size(px(12.0)).text_color(hex(MUTED)).child(mcp_cmd))
                    .child(render_button_visual("Copy MCP command", false, false, true).id("set-mcp").on_click(move |_, _, _| {
                        overlay::set_clipboard_text(&mcp_copy);
                    })),
            )
            .into_any_element()
    }
}
