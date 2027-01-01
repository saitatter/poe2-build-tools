// SPDX-License-Identifier: AGPL-3.0-only
//! Update a saved PoB build from the live character, without any window or clicking.
use crate::{
    config::Settings,
    pob_engine::{self, Runner},
};
use chrono::Local;
use regex::Regex;
use std::{
    collections::{BTreeMap, HashMap},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::LazyLock,
};

pub const STALE: &str = "\nNOTHING CHANGED since the last import. If you just changed something in the game, the server may not have it yet: change area or go to the character selection and import again. Until then use wear_items for what is missing here.";

macro_rules! pat {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}
pat!(BUILD_LEVEL, r#"<Build[^>]*\blevel="([^"]+)""#);
pat!(ITEM_TAG, r#"(?s)<Item\b[^>]*\bid="([^"]+)"[^>]*>(.*?)</Item>"#);
pat!(ACTIVE_ITEM_SET, r#"<Items[^>]*\bactiveItemSet="([^"]+)""#);
pat!(ITEM_SET, r#"(?s)<ItemSet\b([^>]*)>(.*?)</ItemSet>"#);
pat!(SLOT_TAG, r#"<Slot\b([^>]*)/?>"#);
pat!(SKILL_TAG, r#"(?s)<Skill\b[^>]*>(.*?)</Skill>"#);
pat!(GEM_NAME, r#"<Gem\b[^>]*\bnameSpec="([^"]+)""#);
pat!(TREE_ACTIVE, r#"<Tree[^>]*\bactiveSpec="(\d+)""#);
pat!(SPEC_NODES, r#"<Spec\b[^>]*\bnodes="([^"]*)""#);
pat!(ATTR_ID, r#"\bid="([^"]+)""#);
pat!(ATTR_NAME, r#"\bname="([^"]+)""#);
pat!(ATTR_ITEM_ID, r#"\bitemId="([^"]+)""#);

pub fn user_dir() -> PathBuf {
    let home = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")).unwrap_or_default();
    PathBuf::from(home).join("Documents").join(crate::games::current::POB_DOCUMENTS)
}

pub fn pob_is_open() -> bool {
    Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq Path of Building-PoE2.exe"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("Path of Building"))
        .unwrap_or(false)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildSummary {
    pub level: String,
    pub node_count: usize,
    pub slots: BTreeMap<String, String>,
    pub skills: Vec<String>,
}

/// Level, passive node count, `{slot: item}`, skill setups of the active sets.
pub fn summary(path: &Path) -> Result<BuildSummary, String> {
    let xml = fs::read_to_string(path).map_err(|e| e.to_string())?;
    summary_xml(&xml)
}

pub fn summary_xml(xml: &str) -> Result<BuildSummary, String> {
    let level = BUILD_LEVEL.captures(xml).map(|c| c[1].to_owned()).ok_or_else(|| "missing <Build level=...>".to_owned())?;
    let mut items: HashMap<String, String> = HashMap::new();
    for cap in ITEM_TAG.captures_iter(xml) {
        let lines: Vec<&str> = cap[2].trim().lines().map(str::trim).collect();
        if lines.is_empty() {
            continue;
        }
        let rarity = lines[0].rsplit(": ").next().unwrap_or("").to_uppercase();
        let named = matches!(rarity.as_str(), "RARE" | "UNIQUE");
        let mut extra: Vec<String> = lines.iter().filter_map(|l| l.strip_prefix("Rune: ")).map(str::to_owned).collect();
        extra.extend(lines.iter().filter(|l| l.starts_with("{enchant}Allocates ")).filter_map(|l| l.split_once('}').map(|(_, r)| r.to_owned())));
        let title = if named && lines.len() >= 3 { format!("{}, {}", lines[1], lines[2]) } else { lines.get(1).copied().unwrap_or("").to_owned() };
        let desc = if extra.is_empty() { title } else { format!("{title} [{}]", extra.join(", ")) };
        items.insert(cap[1].to_owned(), desc);
    }
    let active_id = ACTIVE_ITEM_SET.captures(xml).map(|c| c[1].to_owned());
    let sets: Vec<(Option<String>, String)> = ITEM_SET.captures_iter(xml).map(|c| (ATTR_ID.captures(&c[1]).map(|m| m[1].to_owned()), c[2].to_owned())).collect();
    let mut slots = BTreeMap::new();
    if let Some((_, body)) = active_id.as_ref().and_then(|aid| sets.iter().find(|(id, _)| id.as_ref() == Some(aid))).or_else(|| sets.first()) {
        for cap in SLOT_TAG.captures_iter(body) {
            if let (Some(name), Some(id)) = (ATTR_NAME.captures(&cap[1]).map(|c| c[1].to_owned()), ATTR_ITEM_ID.captures(&cap[1]).map(|c| c[1].to_owned()))
                && id != "0"
                && let Some(desc) = items.get(&id)
            {
                slots.insert(name, desc.clone());
            }
        }
    }
    let mut skills: Vec<String> =
        SKILL_TAG.captures_iter(xml).map(|cap| GEM_NAME.captures_iter(&cap[1]).map(|g| g[1].to_owned()).collect::<Vec<_>>().join(" + ")).collect();
    skills.sort();
    let active_spec: usize = TREE_ACTIVE.captures(xml).and_then(|c| c[1].parse().ok()).unwrap_or(1);
    let specs: Vec<String> = SPEC_NODES.captures_iter(xml).map(|c| c[1].to_owned()).collect();
    let node_str = specs.get(active_spec.saturating_sub(1)).or_else(|| specs.first()).map_or("", String::as_str);
    let node_count = if node_str.is_empty() { 0 } else { node_str.split(',').count() };
    Ok(BuildSummary { level, node_count, slots, skills })
}

pub fn diff(old: &Path, new: &Path) -> Result<String, String> {
    let s0 = summary(old)?;
    let s1 = summary(new)?;
    let mut lines = vec![format!("level {} -> {}, passive nodes {} -> {}", s0.level, s1.level, s0.node_count, s1.node_count)];
    let mut all_slots: Vec<&String> = s0.slots.keys().chain(s1.slots.keys()).collect();
    all_slots.sort();
    all_slots.dedup();
    for slot in all_slots {
        if s0.slots.get(slot) != s1.slots.get(slot) {
            lines.push(format!("{slot}: {} -> {}", s0.slots.get(slot).map_or("empty", String::as_str), s1.slots.get(slot).map_or("empty", String::as_str)));
        }
    }
    for s in &s0.skills {
        if !s.is_empty() && !s1.skills.contains(s) {
            lines.push(format!("skill removed: {s}"));
        }
    }
    for s in &s1.skills {
        if !s.is_empty() && !s0.skills.contains(s) {
            lines.push(format!("skill added: {s}"));
        }
    }
    let mut out = lines.join("\n");
    if s0 == s1 {
        out.push_str(STALE);
    }
    Ok(out)
}

/// RAII guard for scripts that use `login.lua`; keeps a renewed `Settings.xml` on drop.
pub struct LoginGuard {
    pub settings: PathBuf,
    pub renewed: PathBuf,
    pub norefresh: bool,
}

impl LoginGuard {
    pub fn open(user: &Path) -> Self {
        let settings = user.join("Settings.xml");
        let renewed = PathBuf::from(format!("{}.new", settings.display()));
        LoginGuard { settings, renewed, norefresh: pob_is_open() }
    }

    pub fn args(&self) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("settings".into(), self.settings.to_string_lossy().replace('\\', "/")),
            ("newsettings".into(), self.renewed.to_string_lossy().replace('\\', "/")),
            ("norefresh".into(), if self.norefresh { "1" } else { "0" }.into()),
        ])
    }
}

impl Drop for LoginGuard {
    fn drop(&mut self) {
        if self.renewed.is_file() {
            let _ = fs::rename(&self.renewed, &self.settings);
        }
    }
}

pub fn sync(engine: &mut dyn Runner, name: &str, character: &str, settings: &Settings) -> Result<String, String> {
    let user = user_dir();
    let path = user.join("Builds").join(format!("{name}.xml"));
    if !path.is_file() {
        return Err(format!("no such build: {}", path.display()));
    }
    let folder = env::temp_dir().join(format!("pob_sync_{}", std::process::id()));
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let updated = folder.join("build.xml");
    let text = {
        let guard = LoginGuard::open(&user);
        let mut args = guard.args();
        args.insert("character".into(), character.into());
        args.insert("out".into(), updated.to_string_lossy().replace('\\', "/"));
        engine.run("sync.lua", &pob_engine::load_build(&path)?, &args)?
    };
    summary(&updated)?;
    let backup = settings.home.join("data").join("backup").join(format!("{name} {}.xml", Local::now().format("%Y%m%d-%H%M%S")));
    if let Some(parent) = backup.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::copy(&path, &backup).map_err(|e| e.to_string())?;
    fs::copy(&updated, &path).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(&folder);
    let diff_text = diff(&backup, &path)?;
    let effect = match (pob_engine::load_build(&backup), pob_engine::load_build(&path)) {
        (Ok(old_b), Ok(new_b)) => match super::effects::report(engine, &old_b, &new_b, settings) {
            Ok(t) if !t.is_empty() => format!("\n{t}"),
            Ok(_) => String::new(),
            Err(e) => format!("\nThe effect of the changes could not be measured: {e}"),
        },
        _ => String::new(),
    };
    let note = if pob_is_open() { "\nPoB is open: reopen the build there before saving, or it overwrites this import." } else { "" };
    Ok(format!("{}\nsaved {}\nbackup {}\n{diff_text}{effect}{note}", text.trim(), path.display(), backup.display()))
}
