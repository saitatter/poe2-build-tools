//! Game-accurate item plate logic and GPUI renderer matching `poe2/app/plate.py`.
use crate::look::{GOLD, MUTED, TEXT, hex, hex_alpha};
use gpui::{AnyElement, FontWeight, Rgba, div, prelude::*, px};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const BLUE: u32 = 0x8888ff;
pub const RANGE: u32 = 0x999999;
pub const CRAFTED: u32 = 0xb4b4ff;
pub const FRACTURED: u32 = 0xa29162;
pub const DESECRATED: u32 = 0x70e070;
pub const CORRUPTED: u32 = 0xd20000;
pub const FLAVOUR: u32 = 0xaf6025;
pub const AUGMENTED: u32 = 0x8888ff;
pub const NOTE_COLOR: u32 = 0xaa9e82;
pub const DIM: u32 = 0x7f7f7f;
pub const CARD_BG: u32 = 0x050608;

pub const RARITY_HEX: &[(&str, u32)] = &[("Unique", 0xaf6025), ("Rare", 0xffff77), ("Magic", 0x8888ff), ("Normal", 0xc8c8c8), ("Currency", 0xaa9e82), ("Gem", 0x1ba29b)];

pub fn rarity_color(rarity: &str) -> u32 {
    RARITY_HEX.iter().find(|(k, _)| *k == rarity).map_or(TEXT, |(_, c)| *c)
}

static RANGE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(-?[\d.]+--?[\d.]+\)").unwrap());
static LINK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new("\u{e000}([^\u{e001}]*)\u{e001}").unwrap());

/// Insert ZWNJ after `f` before `i`, `l`, or `f` so Fontin-SmallCaps does not collapse ligatures
/// it lacks glyphs for (`"Suffix of Life"` -> `"Suf\u{200c}f\u{200c}ix of Life"`).
pub fn whole(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 4);
    for i in 0..chars.len() {
        out.push(chars[i]);
        if chars[i] == 'f'
            && let Some(&next) = chars.get(i + 1)
            && matches!(next, 'f' | 'i' | 'l')
        {
            out.push('\u{200c}');
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub color: u32,
    pub linked: bool,
}

impl Span {
    pub fn new(text: impl Into<String>, color: u32, linked: bool) -> Self {
        Span { text: text.into(), color, linked }
    }
}

fn split_ranges(piece: &str, color: u32, linked: bool, out: &mut Vec<Span>) {
    let mut last = 0;
    for m in RANGE_RE.find_iter(piece) {
        if m.start() > last {
            out.push(Span::new(&piece[last..m.start()], color, linked));
        }
        out.push(Span::new(m.as_str(), RANGE, linked));
        last = m.end();
    }
    if last < piece.len() {
        out.push(Span::new(&piece[last..], color, linked));
    }
}

/// Split a modifier line into colored spans, coloring `(min-max)` ranges in `RANGE`
/// and marking `\u{e000}...\u{e001}` segments as `linked = true`.
pub fn spans(text: &str, color: u32) -> Vec<Span> {
    let mut out = vec![];
    let mut last = 0;
    for cap in LINK_RE.captures_iter(text) {
        let m = cap.get(0).unwrap();
        if m.start() > last {
            split_ranges(&text[last..m.start()], color, false, &mut out);
        }
        split_ranges(&cap[1], color, true, &mut out);
        last = m.end();
    }
    if last < text.len() {
        split_ranges(&text[last..], color, false, &mut out);
    }
    out
}

pub fn plain(parts: &[Span]) -> String {
    let mut out = String::new();
    for s in parts {
        out.push_str(&s.text);
    }
    out
}

/// Break `parts` into lines no wider than `max_width`, breaking between words while keeping
/// each span's color and `linked` flag. Trailing/separating space at a break is dropped.
pub fn wrap<F>(parts: &[Span], mut width_of: F, max_width: f64) -> Vec<Vec<Span>>
where
    F: FnMut(&str) -> f64,
{
    let mut tokens: Vec<Span> = vec![];
    for s in parts {
        let mut start = 0;
        let bytes = s.text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b' ' {
                if i > start {
                    tokens.push(Span::new(&s.text[start..i], s.color, s.linked));
                }
                tokens.push(Span::new(" ", s.color, s.linked));
                start = i + 1;
            }
            i += 1;
        }
        if start < bytes.len() {
            tokens.push(Span::new(&s.text[start..], s.color, s.linked));
        }
    }

    let mut lines: Vec<Vec<Span>> = vec![];
    let mut cur: Vec<Span> = vec![];
    let mut cur_w = 0.0;
    let mut pending_space: Option<Span> = None;

    for tok in tokens {
        if tok.text == " " {
            if !cur.is_empty() {
                pending_space = Some(tok);
            }
            continue;
        }
        let tw = width_of(&tok.text);
        let sw = pending_space.as_ref().map_or(0.0, |sp| width_of(&sp.text));
        if !cur.is_empty() && cur_w + sw + tw > max_width {
            lines.push(std::mem::take(&mut cur));
            cur_w = 0.0;
            pending_space = None;
        }
        if let Some(sp) = pending_space.take() {
            cur_w += width_of(&sp.text);
            cur.push(sp);
        }
        cur_w += tw;
        cur.push(tok);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(vec![]);
    }
    lines
}

/// Asset names for PoB item header (left, middle, right). Falls back from runic to rarity when any piece is missing.
pub fn header_assets<F>(rarity: &str, runic: bool, mut has_asset: F) -> Option<[String; 3]>
where
    F: FnMut(&str) -> bool,
{
    let r = rarity.to_ascii_lowercase();
    let r_key = match r.as_str() {
        "unique" | "rare" | "magic" | "normal" | "currency" | "gem" => r.as_str(),
        _ => "normal",
    };
    let try_prefix = |prefix: &str, check: &mut F| -> Option<[String; 3]> {
        let names = [format!("{prefix}left"), format!("{prefix}middle"), format!("{prefix}right")];
        names.iter().all(|n| check(n)).then_some(names)
    };
    if runic && let Some(found) = try_prefix(&format!("runicitemsheader{r_key}"), &mut has_asset) {
        return Some(found);
    }
    try_prefix(&format!("itemsheader{r_key}"), &mut has_asset)
}

pub fn pob_asset(pob_dir: &Path, name: &str) -> Option<PathBuf> {
    let p = pob_dir.join("Assets").join(format!("{name}.png"));
    p.is_file().then_some(p)
}

#[derive(Debug, Clone)]
pub struct PlateRow {
    pub kind: String,
    pub text: String,
    pub tier: Option<String>,
}

impl PlateRow {
    pub fn color(&self) -> u32 {
        match self.kind.as_str() {
            "mod" | "implicit" | "enchant" | "rune" => BLUE,
            "crafted" => CRAFTED,
            "fractured" => FRACTURED,
            "desecrated" => DESECRATED,
            "corrupted" => CORRUPTED,
            "flavour" => FLAVOUR,
            "note" => NOTE_COLOR,
            "prop" | "req" | "ilvl" => MUTED,
            _ => TEXT,
        }
    }
}

/// Convert `poe2::affixes::Rows` into `PlateRow`s for rendering.
pub fn rows_from_affixes(rows: &poe2::affixes::Rows) -> Vec<PlateRow> {
    use poe2::affixes::{Shown, Side, Style};
    let mut out = vec![];
    for (style, shown) in rows {
        let kind = match style {
            Style::Implicit => "implicit",
            Style::Enchant => "enchant",
            Style::Rune => "rune",
            Style::Crafted => "crafted",
            Style::Fractured => "fractured",
            Style::Desecrated => "desecrated",
            Style::Bad => "corrupted",
            Style::Flavour => "flavour",
            Style::Property | Style::Skill | Style::Plain | Style::Line => "prop",
            Style::Mod | Style::Affix => "mod",
        };
        match shown {
            Shown::Text(t) => out.push(PlateRow { kind: kind.into(), text: t.clone(), tier: None }),
            Shown::Values(name, vals) => {
                let joined = vals.iter().map(|(v, _)| v.as_str()).collect::<Vec<_>>().join(", ");
                let text = if joined.is_empty() { name.clone() } else { format!("{name}: {joined}") };
                out.push(PlateRow { kind: kind.into(), text, tier: None });
            }
            Shown::Affix(part) => {
                let side = match part.side {
                    Side::Prefix => "Prefix",
                    Side::Suffix => "Suffix",
                };
                let tier = match part.of {
                    Some(of) => Some(format!("{side} T{}/{of}", part.tier)),
                    None => Some(format!("{side} T{}", part.tier)),
                };
                out.push(PlateRow { kind: kind.into(), text: part.name.clone(), tier });
            }
        }
    }
    out
}

/// Render a game-styled item plate as a GPUI element.
pub fn render_plate(title: &str, base_line: Option<&str>, rarity: &str, rows: &[PlateRow], width_px: f32) -> AnyElement {
    let rc = rarity_color(rarity);
    let border_col: Rgba = hex_alpha(rc, 180);
    let header_bg: Rgba = hex_alpha(rc, 36);

    let mut header = div()
        .w_full()
        .px(px(10.0))
        .py(px(6.0))
        .bg(header_bg)
        .border_b_1()
        .border_color(border_col)
        .flex()
        .flex_col()
        .items_center()
        .child(div().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(hex(rc)).child(whole(title)));
    if let Some(base) = base_line
        && !base.is_empty()
        && base != title
    {
        header = header.child(div().text_size(px(12.5)).text_color(hex(rc)).child(whole(base)));
    }

    let mut body = div().w_full().px(px(10.0)).py(px(7.0)).flex().flex_col().gap(px(3.0));
    let mut prev_group = "";
    for row in rows {
        let group = match row.kind.as_str() {
            "prop" | "req" | "ilvl" => "meta",
            "enchant" | "rune" => "enchant",
            "implicit" => "implicit",
            "corrupted" => "corrupted",
            "flavour" => "flavour",
            "note" => "note",
            _ => "mod",
        };
        if !prev_group.is_empty() && prev_group != group {
            body = body.child(div().w_full().h(px(1.0)).my(px(3.0)).bg(hex_alpha(rc, 85)));
        }
        prev_group = group;

        let line_color = row.color();
        let line_spans = spans(&row.text, line_color);
        let mut line = div().w_full().flex().flex_row().justify_between().items_center().gap(px(8.0));

        let mut left = div().flex().flex_row().flex_wrap().items_center().flex_1();
        for sp in line_spans {
            let mut seg = div().text_size(px(12.5)).text_color(hex(sp.color)).child(whole(&sp.text));
            if sp.linked {
                seg = seg.underline();
            }
            left = left.child(seg);
        }
        line = line.child(left);
        if let Some(tier) = &row.tier {
            line = line.child(div().px(px(5.0)).py(px(1.0)).rounded(px(3.0)).bg(hex_alpha(GOLD, 30)).text_size(px(10.5)).text_color(hex(GOLD)).child(tier.clone()));
        }
        body = body.child(line);
    }

    div()
        .w(px(width_px))
        .bg(hex(CARD_BG))
        .border_1()
        .border_color(border_col)
        .rounded(px(4.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(header)
        .child(body)
        .into_any_element()
}
