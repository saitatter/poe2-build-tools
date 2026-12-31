// SPDX-License-Identifier: AGPL-3.0-only
//! Convert PoE2 in-game .build files (Maxroll export) into one Path of Building (PoE2) XML.
use crate::trade::report::escape_html;
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub const TREE_VERSION: &str = "1_0";
pub const QUEST_NODES: &[u32] = &[34570, 46213, 14354, 55625, 17386, 49123, 48343, 49308, 9654];
pub const ORDER: &[&str] = &["Early", "Hybrid", "Hybrid Endgame", "Mana Aspirational"];

macro_rules! pat {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}
pat!(NODE_HDR, r"^\t\t\[(\d+)\]=\{");
pat!(NODE_NAME, r#"^\t\t\tname="(.*)",?$"#);
pat!(NODE_STRID, r#"^\t\t\tstringId="([^"]+)""#);
pat!(EFFECT_ID, r"effectId=(\d+)");
pat!(GEM_FIELD, r#"\n\t\t(name|gameId|variantId|grantedEffectId) = "([^"]*)""#);
pat!(HTML_TAG, r"<[^>]*>");
pat!(ROLL_RANGE, r"\([\d.]+-[\d.]+\)");
pat!(GEAR_HEADER, r"(?m)^===== (\w+) =====$");

fn read_text(path: &Path) -> Result<String, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(raw.trim_start_matches('\u{feff}').to_owned())
}

/// `stringId -> (numeric node id, node name)`.
pub fn load_nodes(pob: &Path) -> Result<HashMap<String, (u32, String)>, String> {
    let text = read_text(&pob.join("TreeData").join(TREE_VERSION).join("tree.lua"))?;
    let mut nodes = HashMap::new();
    let (mut node_id, mut name) = (None, String::new());
    for line in text.lines() {
        if let Some(c) = NODE_HDR.captures(line) {
            node_id = c[1].parse::<u32>().ok();
            name.clear();
            continue;
        }
        if let Some(c) = NODE_NAME.captures(line) {
            name = c[1].to_owned();
        }
        if let Some(c) = NODE_STRID.captures(line)
            && let Some(id) = node_id
        {
            nodes.insert(c[1].to_owned(), (id, name.clone()));
        }
    }
    Ok(nodes)
}

/// `node id -> option effect ids`, for choice nodes (e.g. Point Blank / Far Shot).
pub fn load_choices(pob: &Path) -> Result<HashMap<u32, Vec<u32>>, String> {
    let text = read_text(&pob.join("TreeData").join(TREE_VERSION).join("tree.lua"))?;
    let mut choices = HashMap::new();
    let mut current_id: Option<u32> = None;
    let mut block = String::new();
    let flush = |id: Option<u32>, buf: &str, out: &mut HashMap<u32, Vec<u32>>| {
        if let Some(nid) = id
            && buf.contains("isMultipleChoiceVariant=true")
        {
            let effects: Vec<u32> = EFFECT_ID.captures_iter(buf).filter_map(|e| e[1].parse().ok()).collect();
            out.insert(nid, effects);
        }
    };
    for line in text.lines() {
        if let Some(c) = NODE_HDR.captures(line) {
            flush(current_id, &block, &mut choices);
            current_id = c[1].parse::<u32>().ok();
            block.clear();
        }
        block.push_str(line);
        block.push('\n');
    }
    flush(current_id, &block, &mut choices);
    Ok(choices)
}

pub type PlannerData = (BTreeMap<String, Value>, BTreeMap<String, Value>);

/// Maxroll planner data: `(profile name -> passive variant, items map)`.
pub fn load_planner(source: &str) -> Result<PlannerData, String> {
    let raw: Value = if Path::new(source).exists() {
        serde_json::from_str(&read_text(Path::new(source))?).map_err(|e| e.to_string())?
    } else {
        let url = format!("https://planners.maxroll.gg/profiles/poe2/{source}");
        let resp = ureq::get(&url).header("User-Agent", "build-converter").call().map_err(|e| e.to_string())?;
        let text = resp.into_body().read_to_string().map_err(|e| e.to_string())?;
        serde_json::from_str(&text).map_err(|e| e.to_string())?
    };
    let data: Value = match &raw["data"] {
        Value::String(s) => serde_json::from_str(s).map_err(|e| e.to_string())?,
        other => other.clone(),
    };
    let mut profiles = BTreeMap::new();
    for p in data["profiles"].as_array().into_iter().flatten() {
        if let (Some(name), Some(variant)) = (p["name"].as_str(), p["passives"]["variants"].get(0)) {
            profiles.insert(name.to_owned(), variant.clone());
        }
    }
    let items: BTreeMap<String, Value> = data["items"].as_object().map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    Ok((profiles, items))
}

pub fn final_nodes(variant: &Value) -> Vec<i64> {
    let mut nodes = vec![];
    for step in variant["history"].as_array().into_iter().flatten() {
        if let Some(id) = step.as_i64() {
            nodes.push(id);
            continue;
        }
        for id in step["add"].as_array().into_iter().flatten().filter_map(Value::as_i64) {
            nodes.push(id);
        }
        for id in step["remove"].as_array().into_iter().flatten().filter_map(Value::as_i64) {
            if let Some(pos) = nodes.iter().position(|&n| n == id) {
                nodes.remove(pos);
            }
        }
    }
    nodes
}

fn jewel_base(base_id: &str) -> Option<&'static str> {
    match base_id.rsplit('/').next()? {
        "JewelStr" => Some("Ruby"),
        "JewelDex" => Some("Emerald"),
        "JewelInt" => Some("Sapphire"),
        "JewelDiamond" => Some("Diamond"),
        _ => None,
    }
}

fn jewel_stat(key: &str, val: &Value) -> Option<String> {
    let v = val.as_i64().map(|n| n.to_string()).or_else(|| val.as_f64().map(|f| format!("{f}")))?;
    let tpl = match key {
        "maximum_mana_%_gained_on_kill" => "Recover {}% of maximum Mana on Kill",
        "base_damage_removed_from_mana_before_life_%" => "{}% of Damage is taken from Mana before Life",
        "elemental_damage_+%" => "{}% increased Elemental Damage",
        "maximum_energy_shield_+%" => "{}% increased maximum Energy Shield",
        "attack_damage_+%" => "{}% increased Attack Damage",
        "base_projectile_speed_+%" => "{}% increased Projectile Speed",
        "attack_speed_+%" => "{}% increased Attack Speed",
        _ => return None,
    };
    Some(tpl.replace("{}", &v))
}

/// Planner jewel -> PoB raw item text, or None if it cannot be translated.
pub fn jewel_to_pob(item: &Value) -> Option<String> {
    let base = jewel_base(item["base"].as_str().unwrap_or(""))?;
    let stats = item["stats"]["explicit"].as_object()?;
    if item["rarity"].as_str() == Some("unique") {
        let get_i = |k: &str| stats.get(k).and_then(Value::as_i64);
        if stats.len() == 2 && get_i("unique_jewel_specific_skill_level_+_skill") == Some(156) && get_i("unique_jewel_specific_skill_level_+_level") == Some(2) {
            return Some(format!("Rarity: Unique\nPrism of Belief\n{base}\n+2 to Level of all Lightning Arrow Skills\nCorrupted"));
        }
        if stats.len() == 3
            && get_i("unique_jewel_conquerors_demand_lesser_affinity_selection") == Some(15)
            && get_i("unique_jewel_conquerors_demand_medium_affinity_selection") == Some(25)
            && get_i("unique_jewel_conquerors_demand_greater_affinity_selection") == Some(8)
        {
            return Some(format!(
                "Rarity: Unique\nPale Sovereign's Demand\n{base}\nGrants Lesser Assault Affinity\nGrants Moderate Anima Affinity\nGrants Greater Anima Affinity"
            ));
        }
        return None;
    }
    let mut lines = vec!["Rarity: Rare".into(), "Guide Jewel".into(), base.into()];
    for (k, v) in stats {
        lines.push(jewel_stat(k, v)?);
    }
    Some(lines.join("\n"))
}

#[derive(Debug, Clone)]
pub struct GemInfo {
    pub name: String,
    pub game_id: String,
    pub variant_id: String,
    pub granted_effect_id: String,
}

pub fn load_gems(pob: &Path) -> Result<HashMap<String, GemInfo>, String> {
    let text = read_text(&pob.join("Data").join("Gems.lua"))?;
    let mut gems = HashMap::new();
    for block in text.split("\n\t[\"") {
        let mut fields: HashMap<&str, String> = HashMap::new();
        for cap in GEM_FIELD.captures_iter(block) {
            fields.insert(cap.get(1).unwrap().as_str(), cap[2].to_owned());
        }
        if let Some(gid) = fields.get("gameId") {
            gems.entry(gid.clone()).or_insert_with(|| GemInfo {
                name: fields.get("name").cloned().unwrap_or_default(),
                game_id: gid.clone(),
                variant_id: fields.get("variantId").cloned().unwrap_or_default(),
                granted_effect_id: fields.get("grantedEffectId").cloned().unwrap_or_default(),
            });
        }
    }
    Ok(gems)
}

pub fn find_gem<'a>(gems: &'a HashMap<String, GemInfo>, gem_id: &str) -> Option<&'a GemInfo> {
    gems.get(gem_id).or_else(|| gems.get(&gem_id.replace("/Gems/", "/Gem/"))).or_else(|| gems.get(&gem_id.replace("/Gem/", "/Gems/")))
}

pub fn plain(markup: &str) -> String {
    HTML_TAG.replace_all(markup, "").replace(['{', '}', '\r'], "")
}

pub fn game_item_to_pob(block: &str) -> String {
    let mut out: Vec<String> = vec![];
    let mut implicit = false;
    let unique = block.contains("Rarity: Unique");
    for raw in block.trim().lines() {
        let mut line = raw.trim_end().to_owned();
        if line.starts_with('{') {
            implicit = line.contains("Implicit");
            continue;
        }
        if line == "--------" {
            implicit = false;
        }
        if unique && out.last().map(String::as_str) == Some("--------") && line.starts_with("Fanatics") {
            break;
        }
        // strip "(low-high)" right after a digit
        let mut cleaned = String::with_capacity(line.len());
        let mut last = 0;
        for m in ROLL_RANGE.find_iter(&line) {
            let prev_is_digit = line[..m.start()].chars().next_back().is_some_and(|c| c.is_ascii_digit());
            if prev_is_digit {
                cleaned.push_str(&line[last..m.start()]);
                last = m.end();
            }
        }
        cleaned.push_str(&line[last..]);
        line = cleaned;
        if implicit && line != "--------" {
            line.push_str(" (implicit)");
        }
        out.push(line);
    }
    out.join("\n")
}

pub fn load_gear(path: &Path) -> Result<Vec<(String, String)>, String> {
    let text = read_text(path)?;
    let slot_name = |k: &str| match k {
        "bow" => Some("Weapon 1"),
        "quiver" => Some("Weapon 2"),
        "helmet" => Some("Helmet"),
        "body" => Some("Body Armour"),
        "gloves" => Some("Gloves"),
        "boots" => Some("Boots"),
        "belt" => Some("Belt"),
        "amulet" => Some("Amulet"),
        "ring1" => Some("Ring 1"),
        "ring2" => Some("Ring 2"),
        _ => None,
    };
    let matches: Vec<(usize, usize, String)> = GEAR_HEADER.captures_iter(&text).map(|c| (c.get(0).unwrap().start(), c.get(0).unwrap().end(), c[1].to_owned())).collect();
    let mut out = vec![];
    for i in 0..matches.len() {
        let (_, end, ref key) = matches[i];
        let body_end = matches.get(i + 1).map_or(text.len(), |m| m.0);
        if let Some(slot) = slot_name(key) {
            out.push((slot.to_owned(), game_item_to_pob(&text[end..body_end])));
        }
    }
    Ok(out)
}

pub fn title_of(path: &Path) -> String {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    stem.rsplit(" - ").next().unwrap_or(stem).trim().to_owned()
}

fn slot_map(inv: &str) -> Option<&'static str> {
    match inv {
        "Weapon1" => Some("Weapon 1"),
        "Offhand1" => Some("Weapon 2"),
        "Helm1" => Some("Helmet"),
        "BodyArmour1" => Some("Body Armour"),
        "Gloves1" => Some("Gloves"),
        "Boots1" => Some("Boots"),
        "Amulet1" => Some("Amulet"),
        "Belt1" => Some("Belt"),
        "Ring1" => Some("Ring 1"),
        "Ring2" => Some("Ring 2"),
        _ => None,
    }
}

const ALL_SLOTS: &[&str] = &["Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Amulet", "Belt", "Ring 1", "Ring 2"];

pub struct Converter {
    nodes: HashMap<String, (u32, String)>,
    gems: HashMap<String, GemInfo>,
    choices: HashMap<u32, Vec<u32>>,
    profiles: BTreeMap<String, Value>,
    planner_items: BTreeMap<String, Value>,
    pub gear: Vec<(String, String)>,
    pub jewel_ids: HashMap<String, usize>,
    pub missing: Vec<String>,
    level: u32,
    active: usize,
    specs_xml: Vec<String>,
    skill_sets_xml: Vec<String>,
    item_sets_xml: Vec<String>,
    items_xml: Vec<String>,
    notes: Vec<String>,
}

impl Converter {
    pub fn new(pob: &Path, source: &str, planner_id: &str, gear: Vec<(String, String)>, level: u32, active: usize) -> Result<Self, String> {
        let nodes = load_nodes(pob)?;
        let gems = load_gems(pob)?;
        let choices = load_choices(pob)?;
        let (profiles, planner_items) = load_planner(source)?;
        let items_xml = gear.iter().enumerate().map(|(i, (_, raw))| format!("<Item id=\"{}\">\n{}\n</Item>", i + 1, escape_html(raw))).collect();
        let src_id = if Path::new(source).exists() { planner_id } else { source };
        let notes = vec![
            format!("Source: https://maxroll.gg/poe2/planner/{src_id}"),
            "The items in every set are the ones you wear; the guide's priorities are in the slot notes.".into(),
            "Attributes: the planner's choices, the rest by requirements. Gem levels are assumed (18).".into(),
            "These are your items, not the guide's, so the DPS is not Maxroll's.".into(),
        ];
        Ok(Converter {
            nodes,
            gems,
            choices,
            profiles,
            planner_items,
            gear,
            jewel_ids: HashMap::new(),
            missing: vec![],
            level,
            active,
            specs_xml: vec![],
            skill_sets_xml: vec![],
            item_sets_xml: vec![],
            items_xml,
            notes,
        })
    }

    pub fn add(&mut self, number: usize, title: &str, data: &Value) -> Result<(), String> {
        if !self.profiles.contains_key(title) {
            let available: Vec<&str> = self.profiles.keys().map(String::as_str).collect();
            return Err(format!("the planner has no variant \"{title}\"; it has: {}", available.join(", ")));
        }
        self.add_tree(title, data);
        self.add_skills(number, title, data);
        self.add_items(number, title, data);
        Ok(())
    }

    fn add_tree(&mut self, title: &str, data: &Value) {
        let variant = self.profiles[title].clone();
        let mut ids: Vec<u32> = vec![];
        let mut set1: Vec<u32> = vec![];
        let mut set2: Vec<u32> = vec![];
        let (mut str_n, mut dex_n, mut int_n) = (vec![], vec![], vec![]);
        let mut chosen: Vec<(u32, u32)> = vec![];
        for p in data["passives"].as_array().into_iter().flatten() {
            let pid = p["id"].as_str().unwrap_or("");
            let Some(&(nid, ref nname)) = self.nodes.get(pid) else {
                self.missing.push(format!("{title}: passive {pid}"));
                continue;
            };
            ids.push(nid);
            let choice = variant["attributes"][nid.to_string()].as_u64().unwrap_or(0) as usize;
            if nname == "Attribute" {
                match choice {
                    0 => str_n.push(nid),
                    1 => dex_n.push(nid),
                    _ => int_n.push(nid),
                }
            }
            if let Some(opts) = self.choices.get(&nid)
                && let Some(&eff) = opts.get(choice)
            {
                chosen.push((nid, eff));
            }
            match p["weapon_set"].as_u64() {
                Some(1) => set1.push(nid),
                Some(2) => set2.push(nid),
                _ => {}
            }
        }
        ids.extend_from_slice(QUEST_NODES);
        let join = |v: &[u32]| v.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let asc = data["ascendancy"].as_str().unwrap_or("");
        let mut body = String::new();
        if !set1.is_empty() {
            body.push_str(&format!("<WeaponSet1 nodes=\"{}\"/>", join(&set1)));
        }
        if !set2.is_empty() {
            body.push_str(&format!("<WeaponSet2 nodes=\"{}\"/>", join(&set2)));
        }
        let mut ov = String::new();
        for (nid, eff) in chosen {
            ov.push_str(&format!("<VariantOverride nodeId=\"{nid}\" effectId=\"{eff}\"/>"));
        }
        ov.push_str(&format!("<AttributeOverride strNodes=\"{}\" dexNodes=\"{}\" intNodes=\"{}\"/>", join(&str_n), join(&dex_n), join(&int_n)));
        body.push_str(&format!("<Overrides>{ov}</Overrides>"));
        let mut socks = String::new();
        if let Some(jmap) = variant["jewels"].as_object() {
            let mut entries: Vec<(&String, &Value)> = jmap.iter().collect();
            entries.sort_by_key(|(k, _)| *k);
            for (socket, idx_val) in entries {
                let idx_key = idx_val.as_i64().map(|n| n.to_string()).or_else(|| idx_val.as_str().map(str::to_owned)).unwrap_or_default();
                match self.jewel(&idx_key) {
                    Some(id) => socks.push_str(&format!("<Socket nodeId=\"{}\" itemId=\"{id}\"/>", escape_html(socket))),
                    None => self.missing.push(format!("{title}: jewel {idx_key}")),
                }
            }
        }
        body.push_str(&format!("<Sockets>{socks}</Sockets>"));
        self.specs_xml.push(format!(
            "<Spec title=\"{}\" treeVersion=\"{TREE_VERSION}\" classInternalId=\"2\" ascendancyInternalId=\"{}\" nodes=\"{}\">{body}</Spec>",
            escape_html(title),
            escape_html(asc),
            join(&ids)
        ));
    }

    fn jewel(&mut self, index: &str) -> Option<usize> {
        if let Some(&id) = self.jewel_ids.get(index) {
            return Some(id);
        }
        let item = self.planner_items.get(index)?;
        let raw = jewel_to_pob(item)?;
        let id = self.gear.len() + self.jewel_ids.len() + 1;
        self.jewel_ids.insert(index.to_owned(), id);
        self.items_xml.push(format!("<Item id=\"{id}\">\n{}\n</Item>", escape_html(&raw)));
        Some(id)
    }

    fn add_skills(&mut self, number: usize, title: &str, data: &Value) {
        let mut skills_body = String::new();
        for group in data["skills"].as_array().into_iter().flatten() {
            let mut gems_xml = String::new();
            let mut ids: Vec<String> = vec![group["id"].as_str().unwrap_or("").to_owned()];
            for sup in group["support_skills"].as_array().into_iter().flatten() {
                if let Some(s) = sup.as_str() {
                    ids.push(s.to_owned());
                } else if let Some(s) = sup["id"].as_str() {
                    ids.push(s.to_owned());
                }
            }
            for (n, gid) in ids.iter().enumerate() {
                let Some(info) = find_gem(&self.gems, gid) else {
                    self.missing.push(format!("{title}: gem {gid}"));
                    continue;
                };
                let lvl = if n == 0 { "18" } else { "1" };
                gems_xml.push_str(&format!(
                    "<Gem nameSpec=\"{}\" gemId=\"{}\" variantId=\"{}\" skillId=\"{}\" level=\"{lvl}\" quality=\"0\" enabled=\"true\" enableGlobal1=\"true\" enableGlobal2=\"true\" count=\"1\"/>",
                    escape_html(&info.name),
                    escape_html(&info.game_id),
                    escape_html(&info.variant_id),
                    escape_html(&info.granted_effect_id),
                ));
            }
            skills_body.push_str(&format!("<Skill enabled=\"true\" mainActiveSkill=\"1\">{gems_xml}</Skill>"));
        }
        self.skill_sets_xml.push(format!("<SkillSet id=\"{number}\" title=\"{}\">{skills_body}</SkillSet>", escape_html(title)));
    }

    fn add_items(&mut self, number: usize, title: &str, data: &Value) {
        let item_ids: HashMap<&str, usize> = self.gear.iter().enumerate().map(|(i, (slot, _))| (slot.as_str(), i + 1)).collect();
        let mut slot_notes: Vec<(&'static str, String)> = vec![];
        for s in data["inventory_slots"].as_array().into_iter().flatten() {
            if let Some(inv) = s["inventory_id"].as_str()
                && let Some(slot) = slot_map(inv)
            {
                slot_notes.push((slot, plain(s["additional_text"].as_str().unwrap_or(""))));
            }
        }
        let notes_map: HashMap<&str, &str> = slot_notes.iter().map(|(s, t)| (*s, t.as_str())).collect();
        let mut slots_xml = String::new();
        for &slot in ALL_SLOTS {
            let iid = item_ids.get(slot).copied().unwrap_or(0);
            if let Some(note) = notes_map.get(slot) {
                slots_xml.push_str(&format!("<Slot name=\"{slot}\" itemId=\"{iid}\" note=\"{}\"/>", escape_html(note)));
            } else {
                slots_xml.push_str(&format!("<Slot name=\"{slot}\" itemId=\"{iid}\"/>"));
            }
        }
        self.item_sets_xml.push(format!("<ItemSet id=\"{number}\" title=\"{}\" weaponSet=\"1\">{slots_xml}</ItemSet>", escape_html(title)));
        let summary = slot_notes.iter().map(|(s, t)| format!("{s}:\n{t}\n")).collect::<Vec<_>>().join("\n");
        self.notes.push(format!("\n=== {title} ===\n{summary}"));
    }

    pub fn to_xml(&self) -> String {
        format!(
            "<?xml version='1.0' encoding='UTF-8'?>\n<PathOfBuilding2><Build level=\"{}\" targetVersion=\"0_1\" className=\"Ranger\" ascendClassName=\"Deadeye\" viewMode=\"TREE\" mainSocketGroup=\"1\"/><Tree activeSpec=\"{}\">{}</Tree><Skills activeSkillSet=\"{}\" defaultGemLevel=\"normalMaximum\" defaultGemQuality=\"0\">{}</Skills><Items activeItemSet=\"{}\">{}{}</Items><Notes>{}</Notes></PathOfBuilding2>",
            self.level,
            self.active,
            self.specs_xml.join(""),
            self.active,
            self.skill_sets_xml.join(""),
            self.active,
            self.items_xml.join(""),
            self.item_sets_xml.join(""),
            escape_html(&self.notes.join("\n"))
        )
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(path, self.to_xml()).map_err(|e| e.to_string())
    }
}

/// Convert all `*.build` files in `builds_dir` into one PoB XML at `out`.
#[allow(clippy::too_many_arguments)]
pub fn convert_dir(
    pob: &Path,
    builds_dir: &Path,
    gear_path: Option<&Path>,
    out: &Path,
    level: u32,
    planner_source: &str,
    planner_id: &str,
    active_title: &str,
) -> Result<String, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(builds_dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("build"))
        .collect();
    if files.is_empty() {
        return Err(format!("No .build files in {}", builds_dir.display()));
    }
    files.sort_by_key(|p| {
        let t = title_of(p);
        ORDER.iter().position(|&o| o == t).unwrap_or(99)
    });
    let active = files.iter().position(|p| title_of(p) == active_title).map_or(1, |i| i + 1);
    let gear = match gear_path.filter(|p| p.is_file()) {
        Some(p) => load_gear(p)?,
        None => vec![],
    };
    let mut made = Converter::new(pob, planner_source, planner_id, gear, level, active)?;
    for (i, path) in files.iter().enumerate() {
        let data: Value = serde_json::from_str(&read_text(path)?).map_err(|e| e.to_string())?;
        made.add(i + 1, &title_of(path), &data)?;
    }
    made.write(out)?;
    let titles: Vec<String> = files.iter().map(|p| title_of(p)).collect();
    let mut lines = vec![
        format!("Wrote {}", out.display()),
        format!("Variants: {} | gear items: {} | jewels: {}", titles.join(", "), made.gear.len(), made.jewel_ids.len()),
        format!("Unresolved: {}", made.missing.len()),
    ];
    for m in made.missing.iter().take(20) {
        lines.push(format!("   {m}"));
    }
    Ok(lines.join("\n"))
}
