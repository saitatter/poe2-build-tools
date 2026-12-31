// SPDX-License-Identifier: AGPL-3.0-only
//! An HTML page with upgrades or search listings and short links, properly HTML-escaped.
use crate::store;
use chrono::{Local, TimeZone};
use serde_json::{Map, Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const STYLE: &str = ":root{color-scheme:light dark}body{font:15px system-ui,sans-serif;margin:2rem auto;max-width:70rem;padding:0 1rem}\ntable{border-collapse:collapse;width:100%}th,td{text-align:left;vertical-align:top;padding:.4rem .6rem;border-bottom:1px solid #8886}\ntd.n{text-align:right;white-space:nowrap}small{opacity:.75}";

pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn rows_doc(data: &Path) -> PathBuf {
    data.join("upgrades_report")
}

pub fn page_path(data: &Path) -> PathBuf {
    data.join("upgrades_report.html")
}

pub fn page(slots: &Map<String, Value>, skills: &[String]) -> String {
    let esc = escape_html;
    let mut out = vec![
        format!("<!DOCTYPE html><html lang=en><meta charset=utf-8><title>ExileKit upgrades</title><style>{STYLE}</style>"),
        "<h1>Upgrades found</h1><p>Every item is measured alone. Before buying several, check them together with check_set.</p>".into(),
    ];
    let mut ordered: Vec<(&String, &Value)> = slots.iter().collect();
    ordered.sort_by(|a, b| b.1["time"].as_f64().unwrap_or(0.0).total_cmp(&a.1["time"].as_f64().unwrap_or(0.0)));
    for (name, kept) in ordered {
        let ts = kept["time"].as_f64().unwrap_or(0.0) as i64;
        let when = Local.timestamp_opt(ts, 0).single().map_or_else(String::new, |dt| dt.format("%Y-%m-%d %H:%M").to_string());
        out.push(format!("<h2>{}</h2><p><small>searched {when}, build {}</small></p>", esc(name), esc(kept["build"].as_str().unwrap_or(""))));
        if let Some(weighted) = kept["weighted"].as_str().filter(|s| !s.is_empty()) {
            out.push(format!(
                "<p><a href=\"{}\">Search the trade site by total value for this build</a> (every useful modifier at once; the site only allows it when you are logged in)</p>",
                esc(weighted)
            ));
        }
        let rows = kept["rows"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        if rows.is_empty() {
            out.push("<p>No upgrade found.</p>".into());
            continue;
        }
        let skill_headers: String = skills.iter().map(|s| format!("<th>{}</th>", esc(s))).collect();
        out.push(format!("<table><tr><th>Item</th><th>Replaces</th><th>Price</th>{skill_headers}<th>EHP</th><th>Modifiers</th></tr>"));
        for row in rows {
            let mut notes = vec![row["base"].as_str().unwrap_or("").to_owned()];
            if let Some(r) = row["runes"].as_str().filter(|s| !s.is_empty()) {
                notes.push(format!("with {r}"));
            }
            if let Some(b) = row["broken"].as_str().filter(|s| !s.is_empty()) {
                notes.push(format!("BREAKS: {b}"));
            }
            let dps_cells: String = row["dps"].as_array().into_iter().flatten().filter_map(Value::as_f64).map(|d| format!("<td class=n>{d:+.1}%</td>")).collect();
            let mods_html: String = row["mods"].as_array().into_iter().flatten().filter_map(Value::as_str).map(esc).collect::<Vec<_>>().join("<br>");
            out.push(format!(
                "<tr><td><a href=\"{}\">{}</a><br><small>{}</small></td><td>{}<br><small>{}</small></td><td class=n>{}<br><small>~{:.0} ex</small></td>{dps_cells}<td class=n>{:+.1}%</td><td>{mods_html}</td></tr>",
                esc(row["link"].as_str().unwrap_or("")),
                esc(row["name"].as_str().unwrap_or("")),
                esc(&notes.join("; ")),
                esc(row["old"].as_str().unwrap_or("")),
                esc(row["slot"].as_str().unwrap_or("")),
                esc(row["price"].as_str().unwrap_or("")),
                row["ex"].as_f64().unwrap_or(0.0),
                row["ehp"].as_f64().unwrap_or(0.0),
            ));
        }
        out.push("</table>".into());
    }
    out.join("\n")
}

pub fn update(data: &Path, name: &str, build: &str, rows: &[Value], skills: &[String], weighted: Option<&str>) -> Result<PathBuf, String> {
    let doc = rows_doc(data);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    let slots: Map<String, Value> = store::transaction(&doc, || {
        let mut slots = store::load(&doc)?.as_object().cloned().unwrap_or_default();
        slots.insert(name.into(), json!({"time": now, "build": build, "rows": rows, "weighted": weighted}));
        store::save(&doc, &Value::Object(slots.clone()))?;
        Ok(slots)
    })
    .map_err(|e| e.to_string())?;
    let path = page_path(data);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, page(&slots, skills)).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn listings_page(path: &Path, title: &str, rows: &[(&str, &str, &[String], &str)]) -> io::Result<()> {
    let mut body = String::new();
    for (name, price, mods, link) in rows {
        let joined = mods.iter().map(|m| escape_html(m)).collect::<Vec<_>>().join("<br>");
        body.push_str(&format!("<tr><td><a href=\"{}\">{}</a></td><td class=n>{}</td><td>{joined}</td></tr>", escape_html(link), escape_html(name), escape_html(price)));
    }
    let now = Local::now().format("%Y-%m-%d %H:%M");
    let html = format!(
        "<!DOCTYPE html><html lang=en><meta charset=utf-8><title>ExileKit search</title><style>{STYLE}</style><h1>{}</h1><p><small>searched {now}</small></p><table><tr><th>Item</th><th>Price</th><th>Modifiers</th></tr>{body}</table>",
        escape_html(title)
    );
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, html)
}
