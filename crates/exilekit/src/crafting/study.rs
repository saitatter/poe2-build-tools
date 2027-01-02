// SPDX-License-Identifier: AGPL-3.0-only
//! What an item is for crafting: its modifiers, those that it can get, and what each of them is worth on the build, measured in
//! Path of Building.
use super::{AffixDef, Identified, Judge, Mod, RESISTED, Shield, identify, middle, one_by_one, ranges, spawn_weights, template};
use crate::{config::Settings, measure::CAP, pob_engine::Runner};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct Studied {
    pub slot: String,
    pub rarity: String,
    pub base: String,
    pub class: String,
    pub level: u32,
    pub limit: usize,
    pub worn_name: String,
    pub head: String,
    pub worn: Vec<f64>,
    pub start: Vec<f64>,
    pub shield: Shield,
    pub mods: Vec<Mod>,
    pub pool: Vec<Mod>,
    pub essences: Vec<(String, Mod)>,
    pub upgrades: Vec<(String, Mod)>,
    pub desecrated: Vec<(String, Mod)>,
    pub bloodforged: Vec<Mod>,
    pub notes: Vec<String>,
}

impl Studied {
    pub fn build_item(&self, lines: &[String]) -> String {
        let mut all = vec![self.head.clone()];
        all.extend_from_slice(lines);
        all.join("\n")
    }
}

/// The lines of craft.lua: the first field of each says what the others are.
struct Parts(Vec<Vec<String>>);

impl Parts {
    fn rows<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [String]> {
        self.0.iter().filter(move |row| row.first().is_some_and(|first| first == name)).map(|row| &row[1..])
    }

    fn word(&self, name: &str) -> String {
        self.rows(name).next().and_then(|row| row.first()).cloned().unwrap_or_default()
    }

    /// The modifiers of this kind that an item of this level can have. The name of what brings one is missing for some kinds.
    fn affixes(&self, name: &str, level: u32) -> Vec<Affix> {
        let usable = self.rows(name).filter(|row| row.len() >= 4 && (level == u32::MAX || row[2].parse::<u32>().unwrap_or(999) <= level));
        usable
            .map(|row| Affix { of: (row[0].clone(), row[1].clone(), row[2].parse().unwrap_or(0), row[3].clone()), from: row.get(4).cloned().unwrap_or_default() })
            .collect()
    }
}

/// (side, group, level, text)
type Key = (String, String, u32, String);

/// A modifier that an essence, a bone or an orb brings.
struct Affix {
    of: Key,
    from: String,
}

/// The text of the item as a Rare one without modifiers.
fn rare_head(parts: &Parts, rarity: &str, base: &str) -> String {
    let head = parts.word("head").replace('\x1f', "\n").trim_end().to_owned();
    if rarity == "RARE" {
        return head;
    }
    let body: Vec<&str> = head.split('\n').collect();
    let after = body.iter().position(|l| l.contains(base)).map_or(0, |i| i + 1);
    let mut rebuilt = vec!["Rarity: RARE", "New Item", base];
    rebuilt.extend_from_slice(&body[after..]);
    rebuilt.join("\n")
}

fn with_lines(head: &str, lines: &[String]) -> String {
    let mut all = vec![head.to_owned()];
    all.extend_from_slice(lines);
    all.join("\n")
}

const ELEMENTS: [&str; 3] = ["Fire", "Cold", "Lightning"];

/// How the life pool grows with each resistance. bare: the item without modifiers; probes: with more and more of one resistance.
fn shield_of(bare: &[f64], probes: &[Vec<f64>], skills: usize) -> Shield {
    let points = (0..ELEMENTS.len()).map(|n| {
        let at = skills + 4 + n;
        let mut by_res: HashMap<i64, (f64, f64)> = HashMap::new();
        for row in std::iter::once(bare).chain(probes[n * RESISTED.len()..(n + 1) * RESISTED.len()].iter().map(Vec::as_slice)) {
            let r = row[at].min(CAP);
            by_res.insert((r * 100.0).round() as i64, (r, row[skills]));
        }
        let mut pts: Vec<(f64, f64)> = by_res.into_values().collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        pts
    });
    Shield { skills, points: points.collect() }
}

/// The modifiers of the item. removed: what it is without each of them.
fn own_mods(own: &[Identified], now: &[f64], removed: &[Vec<f64>], notes: &mut Vec<String>) -> Vec<Mod> {
    let mut mods: Vec<Mod> = vec![];
    for (i, (affix, lines, flags)) in own.iter().enumerate() {
        let side = match affix {
            Some(affix) => affix.0.clone(),
            None => {
                let prefixes = mods.iter().filter(|m| m.side == "Prefix").count();
                let picked = if prefixes <= mods.len() - prefixes { "Prefix" } else { "Suffix" };
                notes.push(format!("Not recognised, taken as a {}: {}", picked.to_lowercase(), lines.join(" / ")));
                picked.to_owned()
            }
        };
        mods.push(Mod {
            id: i + 1,
            side,
            group: affix.as_ref().map_or_else(|| format!("unknown {i}"), |affix| affix.1.clone()),
            level: affix.as_ref().map_or(0, |affix| affix.2),
            weight: 0.0,
            lines: lines.clone(),
            effect: less(now, &removed[i]),
            fractured: flags.contains("fractured"),
            made: ["crafted", "desecrated"].into_iter().find(|made| flags.contains(made)).unwrap_or("").into(),
            tags: vec![],
        });
    }
    mods
}

fn split_lines(text: &str) -> Vec<String> {
    middle(text).split('\x1f').map(str::to_owned).collect()
}

/// Turns what was measured into modifiers, and numbers them.
struct Maker {
    effects: HashMap<Key, Vec<f64>>,
    next_id: usize,
    /// How many numbers an effect has.
    size: usize,
}

impl Maker {
    fn make(&mut self, (side, group, level, text): &Key, weight: f64, effect: Vec<f64>, made: &str, tags: Vec<String>) -> Mod {
        let id = self.next_id;
        self.next_id += 1;
        Mod {
            id,
            side: side.clone(),
            group: group.clone(),
            level: *level,
            weight,
            lines: split_lines(text),
            effect,
            fractured: made == "bloodforged",
            made: made.into(),
            tags,
        }
    }

    fn special(&mut self, affix: &Affix, weight: f64, made: &str) -> (String, Mod) {
        let effect = self.effects.get(&affix.of).cloned().unwrap_or_else(|| vec![0.0; self.size]);
        (affix.from.clone(), self.make(&affix.of, weight, effect, made, vec![]))
    }
}

/// The tiers of each modifier that orbs can roll on the item.
type Groups = HashMap<(String, String, String), Vec<AffixDef>>;

/// The lowest, the middle and the highest tier of each: the others lie between them.
fn measured_tiers(groups: &mut Groups) -> Vec<Key> {
    let mut asked = vec![];
    for tiers in groups.values_mut() {
        tiers.sort_by_key(|a| a.2);
        let mut picked = vec![0, tiers.len() / 2, tiers.len() - 1];
        picked.dedup();
        asked.extend(picked.into_iter().map(|i| &tiers[i]).map(|a| (a.0.clone(), a.1.clone(), a.2, a.3.clone())));
    }
    asked
}

pub fn study(
    engine: &mut dyn Runner,
    xml: &[u8],
    market: &mut crate::trade::Market,
    text: &str,
    slot: &str,
    runes: &str,
    conditions: &str,
    settings: &Settings,
) -> Result<Studied, String> {
    let mut args = BTreeMap::from([("item".into(), one_by_one(text)), ("runes".into(), runes.into()), ("off".into(), settings.disabled_skills.clone())]);
    if !slot.is_empty() {
        args.insert("slot".into(), slot.into());
    }
    let out = engine.run("craft.lua", xml, &args)?;
    let parts = Parts(out.lines().map(|l| l.split('\t').map(str::to_owned).collect()).collect());
    let item = parts.rows("item").next().ok_or_else(|| "craft.lua returned no item line".to_owned())?;
    let (slot, base, class, rarity) = (item[0].clone(), item[1].clone(), item[2].clone(), item[3].clone());
    let level = item[4].parse::<u32>().unwrap_or(0);
    if item[5] == "1" {
        return Err("this item is corrupted: orbs and essences cannot change it".into());
    }
    if !matches!(rarity.as_str(), "NORMAL" | "MAGIC" | "RARE") {
        return Err(format!("a {} item cannot be crafted with orbs", rarity.to_lowercase()));
    }
    if level == 0 {
        return Err("the item text has no item level: copy it with Ctrl+C in the game".into());
    }
    let limit = if class == "Jewel" { 2 } else { 3 };
    let head = rare_head(&parts, &rarity, &base);
    let mut notes = vec![];

    // what the item has and what it can get
    let weights = spawn_weights(market, &base)?;
    let weight_of = |a: &AffixDef| -> f64 { weights.get(&format!("{}|{}|{}", a.0.to_lowercase(), template(&a.3), a.2)).copied().unwrap_or(0.0) };
    let mut affixes: Vec<AffixDef> =
        parts.rows("affix").filter(|a| a.len() >= 5).map(|a| (a[0].clone(), a[1].clone(), a[2].parse().unwrap_or(0), a[3].clone(), a[4].clone())).collect();
    affixes.sort_by_key(|a| a.4 != "roll");
    let tags: HashMap<(String, u32, String), Vec<String>> = parts
        .rows("affix")
        .filter(|a| a.len() > 5)
        .map(|a| ((a[1].clone(), a[2].parse().unwrap_or(0), a[3].clone()), a[5].split(',').map(str::to_owned).collect()))
        .collect();
    let item_lines: Vec<(String, String)> = parts.rows("line").filter(|l| l.len() >= 2).map(|l| (l[0].clone(), l[1].clone())).collect();
    let own = identify(&item_lines, &affixes, limit, Some(&mut notes));
    let mut groups = Groups::new();
    for a in affixes.iter().filter(|a| a.4 == "roll" && a.2 <= level && weight_of(a) > 0.0) {
        groups.entry((a.0.clone(), a.1.clone(), template(&a.3))).or_default().push(a.clone());
    }
    let essences = parts.affixes("essence", u32::MAX);
    let upgrades = if rarity == "RARE" { vec![] } else { parts.affixes("upgrade", level) };
    let (abyss, blood) = (parts.affixes("desecrated", level), parts.affixes("bloodforged", level));

    // the item as it is, without each of its modifiers, with each new one, and with each resistance
    let lines_but = |left_out: &dyn Fn(usize, &Identified) -> bool| -> Vec<String> {
        own.iter().enumerate().filter(|(i, of)| !left_out(*i, of)).flat_map(|(_, (_, lines, _))| lines.iter().cloned()).collect()
    };
    let mut texts = vec![with_lines(&head, &lines_but(&|_, _| false))];
    texts.extend((0..own.len()).map(|i| with_lines(&head, &lines_but(&|j, _| j == i))));
    let mut asked = measured_tiers(&mut groups);
    asked.extend([&essences, &abyss, &blood, &upgrades].into_iter().flatten().map(|affix| affix.of.clone()));
    for (_, group, _, text) in &asked {
        let mut lines = lines_but(&|_, (affix, ..)| affix.as_ref().is_some_and(|affix| affix.1 == *group));
        lines.extend(split_lines(text));
        texts.push(with_lines(&head, &lines));
    }
    let bare_at = texts.len() + 1; // the first row is the worn item
    texts.push(head.clone());
    texts.extend(ELEMENTS.iter().flat_map(|element| RESISTED.iter().map(move |more| format!("+{more}% to {element} Resistance"))).map(|line| with_lines(&head, &[line])));
    let measured = measure_vectors(engine, xml, &texts, &slot, runes, conditions, settings)?;

    let shield = shield_of(&measured[bare_at], &measured[bare_at + 1..], settings.skills.len());
    let worn = measured[0].clone();
    let rows: Vec<Vec<f64>> = measured[1..bare_at].iter().map(|row| shield.without(row)).collect();
    let now = rows[0].clone();
    let (removed, added) = rows[1..].split_at(own.len());
    let before: HashMap<&str, &Vec<f64>> = own.iter().zip(removed).filter_map(|((affix, ..), row)| Some((affix.as_ref()?.1.as_str(), row))).collect();
    let effects = asked.iter().zip(added).map(|(of, row)| (of.clone(), less(row, before.get(of.1.as_str()).copied().unwrap_or(&now)))).collect();
    let mods = own_mods(&own, &now, removed, &mut notes);

    let size_of = |text: &str| -> f64 { ranges(text).iter().map(|(a, b)| a + b).sum() };
    let mut maker = Maker { effects, next_id: mods.len() + 1, size: now.len() };
    let mut pool = vec![];
    for tiers in groups.values() {
        let of = |a: &AffixDef| (a.0.clone(), a.1.clone(), a.2, a.3.clone());
        let points: Vec<(f64, Vec<f64>)> = tiers.iter().filter_map(|a| Some((size_of(&a.3), maker.effects.get(&of(a))?.clone()))).collect();
        for a in tiers {
            let tags = tags.get(&(a.1.clone(), a.2, a.3.clone())).cloned().unwrap_or_default();
            pool.push(maker.make(&of(a), weight_of(a), between_vec(&points, size_of(&a.3)), "", tags));
        }
    }
    if pool.is_empty() {
        return Err(format!("craftofexile.com has no spawn weights that match {base}"));
    }
    let mut start = now;
    for m in &mods {
        start.iter_mut().zip(&m.effect).for_each(|(sum, effect)| *sum -= effect);
    }
    // a desecrated modifier that orbs can roll too shares the group of that one
    let plain_group: HashMap<&str, &str> = groups.keys().map(|(_, group, text)| (text.as_str(), group.as_str())).collect();
    let crafted = |affix: &Affix, maker: &mut Maker| maker.special(affix, 0.0, "crafted");
    let essences = essences.iter().map(|affix| crafted(affix, &mut maker)).collect();
    let upgrades = upgrades.iter().map(|affix| crafted(affix, &mut maker)).collect();
    let desecrated = abyss.iter().map(|affix| {
        let (from, mut made) = maker.special(affix, 1.0, "desecrated");
        if let Some(group) = plain_group.get(template(affix.of.3.split('\x1f').next().unwrap_or("")).as_str()) {
            made.group = (*group).to_owned();
        }
        (from, made)
    });
    let desecrated = desecrated.collect();
    let bloodforged = blood.iter().map(|affix| maker.special(affix, 1.0, "bloodforged").1).collect();
    let worn_name = parts.word("worn");
    Ok(Studied { slot, rarity, base, class, level, limit, worn_name, head, worn, start, shield, mods, pool, essences, upgrades, desecrated, bloodforged, notes })
}

fn measure_vectors(
    engine: &mut dyn Runner,
    xml: &[u8],
    texts: &[String],
    slot: &str,
    runes: &str,
    conditions: &str,
    settings: &Settings,
) -> Result<Vec<Vec<f64>>, String> {
    use crate::measure::{Numbers, TempTextFile, boss};
    let temp = TempTextFile::write(texts).map_err(|e| e.to_string())?;
    let slash = temp.slash();
    let mut rows: HashMap<usize, Vec<(Numbers, Vec<f64>)>> = HashMap::new();
    for skill in &settings.skills {
        let out = engine.run(
            "craft_measure.lua",
            xml,
            &boss(skill, &settings.disabled_skills, &[("items", &slash), ("slot", slot), ("runes", runes), ("conditions", conditions)]),
        )?;
        for line in out.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 8 {
                continue;
            }
            let idx: usize = parts[0].parse().unwrap_or(0);
            let num_end = parts.len() - 6;
            let row = Numbers::from_str_fields(&parts[1..num_end]);
            let mut tail: Vec<f64> = parts[num_end..].iter().map(|s| s.parse().unwrap_or(0.0)).collect();
            tail.push(row.move_speed);
            tail.push(row.spirit);
            rows.entry(idx).or_default().push((row, tail));
        }
    }
    let zero = rows.get(&0).ok_or_else(|| "craft_measure.lua returned no baseline".to_owned())?;
    if zero.iter().any(|(r, _)| r.dps.first().copied().unwrap_or(0.0) == 0.0) {
        return Err("PoB has no DPS for the skills in config.json with the worn item".into());
    }
    let mut out = vec![];
    for i in 0..=texts.len() {
        let per = rows.get(&i).ok_or_else(|| format!("craft_measure.lua missing row {i}"))?;
        let mut vec: Vec<f64> = per.iter().map(|(r, _)| r.dps.first().copied().unwrap_or(0.0).max(1e-9).ln()).collect();
        vec.push(per[0].0.ehp.max(1e-9).ln());
        vec.extend_from_slice(&per[0].1);
        out.push(vec);
    }
    Ok(out)
}

fn less(a: &[f64], b: &[f64]) -> Vec<f64> {
    a.iter().zip(b).map(|(x, y)| x - y).collect()
}

fn between_vec(points: &[(f64, Vec<f64>)], at: f64) -> Vec<f64> {
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    for w in pts.windows(2) {
        let ((a, low), (b, high)) = (&w[0], &w[1]);
        if at <= *b {
            let share = if *b > *a { (at - a) / (b - a) } else { 0.0 };
            return low.iter().zip(high).map(|(x, y)| x + (y - x) * share).collect();
        }
    }
    pts.last().map(|p| p.1.clone()).unwrap_or_default()
}

pub fn confirm(
    engine: &mut dyn Runner,
    xml: &[u8],
    item: &Studied,
    judge: &Judge,
    results: &[Vec<Mod>],
    goal: f64,
    runes: &str,
    conditions: &str,
    settings: &Settings,
    most: usize,
) -> Result<(usize, usize, f64), String> {
    let mut seen: HashSet<Vec<usize>> = HashSet::new();
    let mut tried = vec![];
    for mods in results {
        let mut key: Vec<usize> = mods.iter().map(|m| m.id).collect();
        key.sort();
        if seen.insert(key) {
            tried.push(mods.clone());
            if tried.len() >= most {
                break;
            }
        }
    }
    if tried.is_empty() {
        return Ok((0, 0, 0.0));
    }
    let texts: Vec<String> = tried.iter().map(|mods| item.build_item(&mods.iter().flat_map(|m| m.lines.iter().cloned()).collect::<Vec<_>>())).collect();
    let rows: Vec<Vec<f64>> =
        measure_vectors(engine, xml, &texts, &item.slot, runes, conditions, settings)?.into_iter().skip(1).map(|r| item.shield.without(&r)).collect();
    let err: f64 = rows.iter().zip(&tried).map(|(row, mods)| (judge.score(row) - judge.score(&judge.total(mods))).abs()).sum::<f64>() / tried.len() as f64;
    let ok = rows.iter().filter(|row| judge.score(row) >= goal && judge.missing(row).is_empty()).count();
    Ok((ok, tried.len(), err))
}
