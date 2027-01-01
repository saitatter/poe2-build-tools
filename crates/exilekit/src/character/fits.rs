// SPDX-License-Identifier: AGPL-3.0-only
//! What an item the user already has would do on the character: every slot it fits is tried in Path of Building, the best one counts.
use crate::{
    config::Settings,
    crafting::one_by_one,
    items::{Item, bare, parse},
    measure::{self, Numbers, boss, cautions, gains, measure_items, problems},
    pob_engine::Runner,
    store,
    trade::{find_upgrades::build_level, kinds},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Fit {
    pub slot: String,
    /// What is worn there now.
    pub replaced: String,
    /// (skill, change of its damage in percent), in the order of the settings.
    pub dps: Vec<(String, f64)>,
    pub ehp: f64,
    pub score: f64,
    /// What it would break, such as a resistance below its limit.
    pub broken: Vec<String>,
    pub notes: Vec<String>,
    /// The worn item is a unique, and Path of Building does not count everything those do: Headhunter loses to any belt with life.
    pub over_unique: bool,
    /// The level it needs, when the character does not have it yet.
    pub level: Option<u32>,
}

impl Fit {
    /// Worth wearing as it is: the same measure as for an offer of the trade site.
    pub fn better(&self) -> bool {
        let least = self.dps.iter().map(|d| d.1).fold(f64::INFINITY, f64::min);
        measure::upgrade(self.score, least, self.ehp) && self.broken.is_empty() && self.level.is_none() && !self.over_unique
    }

    /// "Ring 2, instead of Rune Grip".
    pub fn place(&self) -> String {
        let worn = if self.replaced == "nothing" { "which is empty".into() } else { format!("instead of {}", self.replaced) };
        format!("{}, {worn}", self.slot)
    }

    /// "Lightning Arrow +6.5% | EHP -3.2%".
    pub fn change(&self) -> String {
        let all = self.dps.iter().map(|(skill, change)| (skill.as_str(), *change)).chain([("EHP", self.ehp)]);
        all.map(|(name, change)| format!("{name} {:+.1}%", change + 0.0)).collect::<Vec<_>>().join(" | ")
    }

    /// What speaks against it, in one line; empty when nothing does.
    pub fn against(&self) -> String {
        let level = self.level.map(|level| format!("needs level {level}"));
        let unique = self.over_unique.then(|| "you wear a unique there, and not all it does is counted".to_owned());
        level.iter().chain(&self.broken).chain(&unique).chain(&self.notes).cloned().collect::<Vec<_>>().join("; ")
    }
}

/// The slots an item of this class can be worn in; None for what is not measured: flasks, charms, waystones and the like.
fn slots(class: &str) -> Option<String> {
    let mut found: Vec<&str> = vec![];
    for kind in kinds::KINDS.iter().filter(|kind| kind.class == class && !kinds::is_flask(kind.name)) {
        found.extend(kind.slots.iter().filter(|slot| !found.contains(slot)).copied().collect::<Vec<_>>());
    }
    (!found.is_empty()).then(|| found.join(","))
}

pub fn measurable(item: &Item) -> bool {
    !item.unidentified && ["Magic", "Rare", "Unique"].contains(&item.rarity.as_str()) && slots(&item.class).is_some()
}

/// One answer for every text: None when it cannot be worn or Path of Building does not know it.
pub fn of(engine: &mut dyn Runner, xml: &[u8], texts: &[String], settings: &Settings) -> Result<Vec<Option<Fit>>, String> {
    if settings.skills.is_empty() {
        return Err("choose your damage skills in the Settings first".into());
    }
    let level = build_level(xml);
    let build = String::from_utf8_lossy(xml).replace("\r\n", "\n");
    let mut found = vec![None; texts.len()];
    let mut kinds: BTreeMap<String, Vec<(usize, Item)>> = BTreeMap::new();
    for (n, item) in texts.iter().map(|text| parse(text)).enumerate().filter(|(_, item)| measurable(item)) {
        kinds.entry(slots(&item.class).unwrap_or_default()).or_default().push((n, item));
    }
    for (slots, items) in kinds {
        let plain: Vec<String> = items.iter().map(|(_, item)| one_by_one(&bare(&item.text))).collect();
        let (results, worn) = measure_items(engine, xml, &plain, &slots, &settings.skills, &settings.disabled_skills)?;
        let mut best: HashMap<usize, Fit> = HashMap::new();
        let mut rows: Vec<(&(usize, String), &Numbers)> = results.iter().filter(|((index, _), _)| *index > 0).collect();
        rows.sort_by_key(|(key, _)| *key);
        for ((index, slot), new) in rows {
            let Some(old) = results.get(&(0, slot.clone())) else { continue };
            if old.dps.iter().all(|dps| *dps == 0.0) {
                return Err(format!("Path of Building has no damage for {} in this build: choose the skills in the Settings", settings.skills.join(", ")));
            }
            let (dps, ehp, score) = gains(new, old, settings.ehp_weight);
            let item = &items[index - 1].1;
            let mut notes = cautions(new, old);
            notes.extend(new.equip.map(|short| format!("{short} attribute points short while you put it on")));
            let replaced = worn.get(slot).map_or_else(|| "nothing".into(), |w| w.0.clone());
            let name = replaced.split(", ").next().unwrap_or_default();
            let fit = Fit {
                slot: slot.clone(),
                over_unique: build.contains(&format!("Rarity: UNIQUE\n{name}\n")),
                replaced,
                dps: settings.skills.iter().cloned().zip(dps).collect(),
                ehp,
                score,
                broken: problems(new, old),
                notes,
                level: (item.level > level).then_some(item.level),
            };
            let order = |fit: &Fit| (fit.better(), fit.broken.is_empty());
            let better = best.get(index).is_none_or(|old| order(&fit).cmp(&order(old)).then(fit.score.total_cmp(&old.score)).is_gt());
            if better {
                best.insert(*index, fit);
            }
        }
        for (index, fit) in best {
            found[items[index - 1].0] = Some(fit);
        }
    }
    Ok(found)
}

/// (name, damage per second) of every skill of the build that deals damage, the strongest first.
pub fn damage_skills(engine: &mut dyn Runner, xml: &[u8], settings: &Settings) -> Result<Vec<(String, f64)>, String> {
    let out = engine.run("skills.lua", xml, &boss("", &settings.disabled_skills, &[]))?;
    let mut found: Vec<(String, f64)> = vec![];
    for parts in out.lines().map(|line| line.split('\t').collect::<Vec<_>>()).filter(|parts| parts.first() == Some(&"skill") && parts.len() > 5) {
        let (name, dps) = (parts[3], parts[5].parse().unwrap_or(0.0));
        match found.iter_mut().find(|(known, _)| known == name) {
            Some(known) => known.1 = known.1.max(dps),
            None => found.push((name.into(), dps)),
        }
    }
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok(found)
}

/// What was measured before on the same build with the same settings.
#[derive(Debug, Default)]
pub struct Kept {
    file: PathBuf,
    build: String,
    found: HashMap<String, Option<Fit>>,
}

impl Kept {
    pub fn load(data: &Path, xml: &[u8], settings: &Settings) -> Kept {
        let mut hash = Sha256::new();
        hash.update(xml);
        hash.update(format!("1 {:?} {} {}", settings.skills, settings.disabled_skills, settings.ehp_weight));
        let build = hash.finalize().iter().take(12).map(|b| format!("{b:02x}")).collect::<String>();
        let file = data.join("fits");
        let saved = store::load(&file).unwrap_or_default();
        let found = if saved["build"] == json!(build) { serde_json::from_value(saved["found"].clone()).unwrap_or_default() } else { HashMap::new() };
        Kept { file, build, found }
    }

    /// Two are the same when they are of the same build and settings.
    pub fn build(&self) -> &str {
        &self.build
    }

    /// None: not measured yet. Some(None): it cannot be worn.
    pub fn get(&self, text: &str) -> Option<Option<&Fit>> {
        self.found.get(&bare(text)).map(Option::as_ref)
    }

    pub fn add(&mut self, found: impl IntoIterator<Item = (String, Option<Fit>)>) -> store::Result<()> {
        self.found.extend(found.into_iter().map(|(text, fit)| (bare(&text), fit)));
        store::save(&self.file, &json!({"build": self.build, "found": self.found}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::FIELDS;

    /// Item n of a question changes the numbers by the n-th row.
    struct Pob(Vec<[i32; 3]>);

    impl Runner for Pob {
        fn run(&mut self, script: &str, _: &[u8], args: &BTreeMap<String, String>) -> Result<String, String> {
            if script == "skills.lua" {
                return Ok("skill\t1\t1\tBow Shot\tx\t10\t0\nskill\t1\t1\tSpark\tx\t90\t0\nskill\t1\t1\tBow Shot\tx\t20\t0".into());
            }
            let slot = args["slots"].split(',').next().unwrap_or_default();
            let row = |n: usize, [dps, ehp, fire]: [i32; 3]| {
                let mut all = vec![dps, ehp, fire, 75, 75];
                all.resize(FIELDS.len(), 0);
                format!("item\t{n}\t{slot}\t{}", all.iter().map(i32::to_string).collect::<Vec<_>>().join("\t"))
            };
            let mut out = vec![format!("worn\t{slot}\tOld Thing, Base\tBase"), row(0, [100, 100, 75])];
            out.extend(self.0.iter().enumerate().map(|(n, &numbers)| row(n + 1, numbers)));
            Ok(out.join("\n"))
        }
    }

    fn item(class: &str, rarity: &str, more: &str) -> String {
        format!("Item Class: {class}\nRarity: {rarity}\nDire Loop\nRuby Ring\n--------\n{more}Item Level: 80\n--------\n+30 to maximum Life")
    }

    fn settings(home: &Path) -> Settings {
        let mut settings = Settings::of(home).unwrap();
        settings.skills = vec!["Spark".into()];
        settings
    }

    #[test]
    fn only_what_is_better_and_can_be_worn_counts() {
        let dir = tempfile::tempdir().unwrap();
        let settings = settings(dir.path());
        let xml = br#"<PathOfBuilding2><Build level="70"/></PathOfBuilding2>"#;
        let ring = item("Rings", "Rare", "");
        let texts =
            [ring.clone(), item("Life Flasks", "Magic", ""), ring.clone(), item("Rings", "Rare", "Requires: Level 78\n--------\n"), item("Rings", "Normal", ""), ring];
        let found = of(&mut Pob(vec![[120, 100, 75], [130, 100, 40], [120, 100, 75], [101, 100, 75]]), xml, &texts, &settings).unwrap();
        assert_eq!(found.iter().map(|f| f.as_ref().map(Fit::better)).collect::<Vec<_>>(), [Some(true), None, Some(false), Some(false), None, Some(false)]);
        let first = found[0].as_ref().unwrap();
        assert_eq!((first.place().as_str(), first.change().as_str(), first.against().as_str()), ("Ring 1, instead of Old Thing, Base", "Spark +20.0% | EHP +0.0%", ""));
        assert!(!found[2].as_ref().unwrap().broken.is_empty());
        assert!(found[3].as_ref().unwrap().against().contains("needs level 78"));
    }

    #[test]
    fn a_worn_unique_is_never_beaten_by_numbers_alone() {
        let dir = tempfile::tempdir().unwrap();
        let xml = b"<Build level=\"90\"/><Item>\nRarity: UNIQUE\nOld Thing\nBase\n</Item>";
        let found = of(&mut Pob(vec![[150, 150, 75]]), xml, &[item("Belts", "Rare", "")], &settings(dir.path())).unwrap();
        let fit = found[0].as_ref().unwrap();
        assert!(!fit.better() && fit.against().contains("unique"));
    }

    #[test]
    fn a_skill_without_damage_is_told() {
        let dir = tempfile::tempdir().unwrap();
        struct Nothing;
        impl Runner for Nothing {
            fn run(&mut self, _: &str, _: &[u8], _: &BTreeMap<String, String>) -> Result<String, String> {
                Ok("item\t0\tBelt\t0\t100\nitem\t1\tBelt\t0\t100".into())
            }
        }
        let said = of(&mut Nothing, b"<Build level=\"90\"/>", &[item("Belts", "Rare", "")], &settings(dir.path())).unwrap_err();
        assert!(said.contains("no damage for Spark"));
        let skills = damage_skills(&mut Pob(vec![]), b"", &settings(dir.path())).unwrap();
        assert_eq!(skills, [("Spark".to_owned(), 90.0), ("Bow Shot".to_owned(), 20.0)]);
    }

    #[test]
    fn what_was_measured_is_kept_until_the_build_changes() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = settings(dir.path());
        let mut kept = Kept::load(dir.path(), b"one", &settings);
        kept.add([("ring".to_owned(), Some(Fit { score: 3.0, ..Fit::default() })), ("flask".to_owned(), None)]).unwrap();
        let again = Kept::load(dir.path(), b"one", &settings);
        assert_eq!((again.get("ring").flatten().map(|f| f.score), again.get("flask"), again.get("bow")), (Some(3.0), Some(None), None));
        assert!(Kept::load(dir.path(), b"two", &settings).get("ring").is_none());
        settings.skills.push("Arc".into());
        assert!(Kept::load(dir.path(), b"one", &settings).get("ring").is_none());
    }
}
