// SPDX-License-Identifier: AGPL-3.0-only
//! Items measured in Path of Building: what changes and what breaks.
use crate::pob_engine::Runner;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

pub const CAP: f64 = 75.0;
pub const HIT: &str = "conditionBeenHitRecently";
pub const UPTIME: f64 = 0.3;

pub const FIELDS: [&str; 23] = [
    "dps",
    "ehp",
    "fire",
    "cold",
    "lightning",
    "chaos",
    "short",
    "spirit",
    "life",
    "move",
    "charmslots",
    "charms",
    "str",
    "dex",
    "int",
    "mana",
    "es",
    "manacost",
    "manaregen",
    "physhit",
    "chaoshit",
    "elementhit",
    "over",
];

#[derive(Debug, Clone, Default)]
pub struct Numbers {
    pub dps: Vec<f64>,
    pub ehp: f64,
    pub fire: f64,
    pub cold: f64,
    pub lightning: f64,
    pub chaos: f64,
    pub short: f64,
    pub spirit: f64,
    pub life: f64,
    pub move_speed: f64,
    pub charmslots: f64,
    pub charms: f64,
    pub str_stat: f64,
    pub dex: f64,
    pub int_stat: f64,
    pub mana: f64,
    pub es: f64,
    pub manacost: f64,
    pub manaregen: f64,
    pub physhit: f64,
    pub chaoshit: f64,
    pub elementhit: f64,
    pub over: f64,
    pub equip: Option<i32>,
}

impl Numbers {
    pub fn from_str_fields(parts: &[&str]) -> Self {
        let vals: Vec<f64> = parts.iter().map(|s| s.parse().unwrap_or(0.0)).collect();
        Self::from_fields(&vals)
    }

    pub fn from_fields(vals: &[f64]) -> Self {
        let g = |i: usize| vals.get(i).copied().unwrap_or(0.0);
        Numbers {
            dps: vec![g(0)],
            ehp: g(1),
            fire: g(2),
            cold: g(3),
            lightning: g(4),
            chaos: g(5),
            short: g(6),
            spirit: g(7),
            life: g(8),
            move_speed: g(9),
            charmslots: g(10),
            charms: g(11),
            str_stat: g(12),
            dex: g(13),
            int_stat: g(14),
            mana: g(15),
            es: g(16),
            manacost: g(17),
            manaregen: g(18),
            physhit: g(19),
            chaoshit: g(20),
            elementhit: g(21),
            over: g(22),
            equip: None,
        }
    }

    pub fn field(&self, name: &str) -> f64 {
        match name {
            "ehp" => self.ehp,
            "fire" => self.fire,
            "cold" => self.cold,
            "lightning" => self.lightning,
            "chaos" => self.chaos,
            "short" => self.short,
            "spirit" => self.spirit,
            "life" => self.life,
            "move" => self.move_speed,
            "charmslots" => self.charmslots,
            "charms" => self.charms,
            "str" => self.str_stat,
            "dex" => self.dex,
            "int" => self.int_stat,
            "mana" => self.mana,
            "es" => self.es,
            "manacost" => self.manacost,
            "manaregen" => self.manaregen,
            "physhit" => self.physhit,
            "chaoshit" => self.chaoshit,
            "elementhit" => self.elementhit,
            "over" => self.over,
            _ => 0.0,
        }
    }
}

pub struct TempTextFile {
    pub path: PathBuf,
}

impl TempTextFile {
    pub fn write(texts: &[String]) -> std::io::Result<Self> {
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let dir = std::env::temp_dir().join(format!("items_{}_{ns}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let path = dir.join("items.txt");
        fs::write(&path, texts.join("\x1e"))?;
        Ok(TempTextFile { path })
    }

    pub fn slash(&self) -> String {
        self.path.to_string_lossy().replace('\\', "/")
    }
}

impl Drop for TempTextFile {
    fn drop(&mut self) {
        if let Some(dir) = self.path.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

pub fn boss(skill: &str, disabled: &str, extra: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut args = BTreeMap::from([("skill".into(), skill.into()), ("off".into(), disabled.into()), ("boss".into(), "Pinnacle".into())]);
    for &(k, v) in extra {
        if !v.is_empty() {
            args.insert(k.into(), v.into());
        }
    }
    args
}

pub fn gains(new: &Numbers, old: &Numbers, ehp_weight: f64) -> (Vec<f64>, f64, f64) {
    let dps: Vec<f64> = new.dps.iter().zip(&old.dps).map(|(&n, &o)| if o != 0.0 { (n / o - 1.0) * 100.0 } else { 0.0 }).collect();
    let ehp = if old.ehp != 0.0 { (new.ehp / old.ehp - 1.0) * 100.0 } else { 0.0 };
    let avg = if dps.is_empty() { 0.0 } else { dps.iter().sum::<f64>() / dps.len() as f64 };
    (dps, ehp, avg + ehp_weight * ehp)
}

/// Whether such a change is worth taking: the average counts, but no skill and not the EHP may lose much.
pub fn upgrade(score: f64, least_dps: f64, ehp: f64) -> bool {
    score >= 2.0 && least_dps > -3.0 && ehp > -5.0
}

pub fn problems(new: &Numbers, old: &Numbers) -> Vec<String> {
    let mut found = vec![];
    for (name, nv, ov) in [("fire", new.fire, old.fire), ("cold", new.cold, old.cold), ("lightning", new.lightning, old.lightning)] {
        if nv < ov {
            found.push(format!("{name} res {} -> {}", ov as i64, nv as i64));
        }
    }
    if new.short > old.short {
        found.push(format!("{} attribute points short", new.short as i64));
    }
    if new.spirit < old.spirit.min(0.0) {
        found.push(format!("spirit {}", new.spirit as i64));
    }
    if new.move_speed <= old.move_speed - 1.0 {
        found.push(format!("move speed {}% -> {}%", old.move_speed as i64, new.move_speed as i64));
    }
    if new.over > old.over {
        found.push(format!("{} more of a jewel than its limit allows", new.over as i64));
    }
    if new.charmslots < old.charmslots.min(new.charms) {
        found.push(format!("only {} charm slots for {} charms", new.charmslots as i64, new.charms as i64));
    }
    found
}

pub fn cautions(new: &Numbers, old: &Numbers) -> Vec<String> {
    let mut found = vec![];
    let before = old.manaregen - old.manacost;
    let after = new.manaregen - new.manacost;
    if after < 0.0 && after < before - (3.0_f64).max(0.05 * old.manacost) {
        found.push(format!("mana {before:+.0}/s -> {after:+.0}/s while attacking (regeneration minus cost, leech and flasks not counted)"));
    }
    for (name, nv, ov) in [("physical", new.physhit, old.physhit), ("chaos", new.chaoshit, old.chaoshit), ("elemental", new.elementhit, old.elementhit)] {
        if nv < 0.9 * ov {
            found.push(format!("largest {name} hit survived {ov:.0} -> {nv:.0}"));
        }
    }
    found
}

pub fn combined(lines_per_skill: &[Vec<String>], at: usize) -> Numbers {
    let vals: Vec<f64> = lines_per_skill[0][at..].iter().filter_map(|s| s.parse().ok()).collect();
    let mut row = Numbers::from_fields(&vals);
    row.dps = lines_per_skill.iter().map(|line| line.get(at).and_then(|s| s.parse().ok()).unwrap_or(0.0)).collect();
    row
}

pub fn states(conditions: &str, sometimes: &str) -> Vec<String> {
    let mut out = vec![conditions.to_owned()];
    if !sometimes.is_empty() {
        let both = if conditions.is_empty() { sometimes.to_owned() } else { format!("{conditions},{sometimes}") };
        out.push(both);
    }
    out
}

pub type TableLines = Vec<Vec<String>>;
pub type TablesResult = Vec<Vec<TableLines>>;
pub type MeasuredSlots = (HashMap<(usize, String), Numbers>, HashMap<String, (String, String)>);

pub fn tables(
    engine: &mut dyn Runner,
    xml: &[u8],
    script: &str,
    skills: &[String],
    disabled: &str,
    conditions: &str,
    sometimes: &str,
    extra: &[(&str, &str)],
) -> Result<TablesResult, String> {
    let mut all = vec![];
    for state in states(conditions, sometimes) {
        let mut per_skill = vec![];
        for skill in skills {
            let mut args = boss(skill, disabled, extra);
            if !state.is_empty() {
                args.insert("conditions".into(), state.clone());
            }
            let out = engine.run(script, xml, &args)?;
            per_skill.push(out.lines().map(|l| l.split('\t').map(str::to_owned).collect()).collect());
        }
        all.push(per_skill);
    }
    Ok(all)
}

pub fn measure_items(engine: &mut dyn Runner, xml: &[u8], texts: &[String], slots: &str, skills: &[String], disabled: &str) -> Result<MeasuredSlots, String> {
    let temp = TempTextFile::write(texts).map_err(|e| e.to_string())?;
    let slash = temp.slash();
    let mut results: HashMap<(usize, String), Numbers> = HashMap::new();
    let mut worn = HashMap::new();
    for skill in skills {
        let args = boss(skill, disabled, &[("items", &slash), ("slots", slots)]);
        let out = engine.run("upgrades.lua", xml, &args)?;
        for line in out.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.first() == Some(&"worn") && parts.len() >= 4 {
                worn.insert(parts[1].to_owned(), (parts[2].to_owned(), parts[3].to_owned()));
                continue;
            }
            if parts.first() == Some(&"equip") && parts.len() >= 4 {
                if let (Ok(idx), Ok(eq)) = (parts[1].parse::<usize>(), parts[3].parse::<i32>())
                    && let Some(entry) = results.get_mut(&(idx, parts[2].to_owned()))
                {
                    entry.equip = Some(eq);
                }
                continue;
            }
            if parts.len() >= 4
                && let Ok(idx) = parts[1].parse::<usize>()
            {
                let vals: Vec<f64> = parts[3..].iter().filter_map(|s| s.parse().ok()).collect();
                let row = Numbers::from_fields(&vals);
                let dps_val = row.dps.first().copied().unwrap_or(0.0);
                let key = (idx, parts[2].to_owned());
                results.entry(key).and_modify(|e| e.dps.push(dps_val)).or_insert(row);
            }
        }
    }
    Ok((results, worn))
}

pub fn change(new: &[Vec<f64>], old: &[Vec<f64>]) -> Vec<f64> {
    new.iter()
        .zip(old)
        .map(|(a, b)| {
            let sum: f64 = a.iter().zip(b).map(|(&n, &o)| if o != 0.0 { (n / o - 1.0) * 100.0 } else { 0.0 }).sum();
            sum / b.len().max(1) as f64
        })
        .collect()
}

pub fn average(per_state: &[f64], uptime: f64) -> f64 {
    if per_state.len() == 1 { per_state[0] } else { (1.0 - uptime) * per_state[0] + uptime * per_state[1] }
}

pub fn breakeven(new: &[f64], old: &[f64]) -> String {
    let low = new[0] - old[0];
    let high = *new.last().unwrap() - *old.last().unwrap();
    if low >= 0.0 && high >= 0.0 && (low != 0.0 || high != 0.0) {
        return "always".into();
    }
    if low <= 0.0 && high <= 0.0 {
        return "never".into();
    }
    let dir = if high > 0.0 { "above" } else { "below" };
    format!("{dir} {:.0}% uptime", 100.0 * low / (low - high))
}

pub fn percent(per_state: &[f64]) -> String {
    per_state.iter().map(|v| format!("{v:+.1}%")).collect::<Vec<_>>().join(" / ")
}

pub fn legend(conditions: &str, sometimes: &str, uptime: f64, disabled: &str, ehp_weight: f64) -> String {
    let mut text = format!("Always on: {}.", if conditions.is_empty() { "no extra condition" } else { conditions });
    if !sometimes.is_empty() {
        text.push_str(&format!(
            " Two damage numbers are without / with {sometimes}; the order assumes it is on {}% of the time, which is an assumption, not a measurement.",
            (uptime * 100.0).round() as i64
        ));
    }
    let off = if disabled.is_empty() { "nothing" } else { disabled };
    text.push_str(&format!(" PoB numbers against a Pinnacle boss with {off} off; score = damage % + {ehp_weight} x EHP %."));
    text
}

/// The lines of `script` for the first skill with `HIT` added to `conditions`.
pub fn after_hit(
    engine: &mut dyn Runner,
    xml: &[u8],
    script: &str,
    skills: &[String],
    disabled: &str,
    conditions: &str,
    extra: &[(&str, &str)],
) -> Result<TableLines, String> {
    let cond = if conditions.is_empty() { HIT.to_owned() } else { format!("{conditions},{HIT}") };
    let first: Vec<String> = skills.iter().take(1).cloned().collect();
    let mut found = tables(engine, xml, script, &first, disabled, &cond, "", extra)?;
    Ok(found.pop().and_then(|mut s| s.pop()).unwrap_or_default())
}

/// `(lasting EHP %, calm EHP %)`: only the part that survives after a hit counts.
pub fn lasting(calm: f64, after: f64) -> (f64, f64) {
    (calm.min(after), calm)
}

/// Note when calm EHP is noticeably higher than EHP after a hit.
pub fn unless_hit(ehp: f64, calm: f64) -> String {
    if calm > ehp + 3.0 { format!(" (EHP {calm:+.1}% before a hit)") } else { String::new() }
}
