// SPDX-License-Identifier: AGPL-3.0-only
//! Offline tests ported from tests/test_upgrades.py, tests/test_convert.py, and character/trade optimization helpers.
use poe2::{
    character::{build_to_pob, effects, passives, pob_sync, requirements, sockets, supports, what_next},
    measure::{FIELDS, Numbers, problems},
    pob_engine::Runner,
    store,
    trade::{Clock, Error, Limits, Market, Reply, Wire, best_set, check_set, find_upgrades as fu, flasks, kinds, listings, report, searches, trade_login, uniques},
};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tempfile::tempdir;

struct FakeClock {
    now: Mutex<f64>,
    slept: Mutex<Vec<f64>>,
}

impl FakeClock {
    fn new(t: f64) -> Self {
        FakeClock { now: Mutex::new(t), slept: Mutex::new(vec![]) }
    }
}

impl Clock for FakeClock {
    fn now(&self) -> f64 {
        *self.now.lock().unwrap()
    }
    fn sleep(&self, seconds: f64) {
        self.slept.lock().unwrap().push(seconds);
        *self.now.lock().unwrap() += seconds;
    }
}

type FilterResult = Result<(Vec<(String, Option<f64>)>, Vec<String>), String>;

fn fake_filter(_cls: &str, mods: &[String]) -> FilterResult {
    let m = &mods[0];
    if m.contains("nonsense") {
        Ok((vec![], vec![m.clone()]))
    } else {
        let rest = m.split_once(' ').map_or(m.as_str(), |(_, r)| r);
        Ok((vec![(format!("explicit.{rest}"), Some(3.0))], vec![]))
    }
}

#[test]
fn searches_and_restrict_match_python() {
    let life = ("+80 to maximum Life".into(), "explicit.life".into(), 0.025, 2.0);
    let speed = ("4% increased Attack Speed".into(), "explicit.speed".into(), 0.8, 3.1);
    let crit = ("15% increased Critical Damage Bonus".into(), "explicit.crit".into(), 0.07, 1.0);
    let proj = ("12% increased Projectile Damage".into(), "explicit.proj".into(), 0.15, 1.8);
    let needs = searches::Needs {
        res: 40.0,
        spirit: 0.0,
        base: "Covert Hood".into(),
        have: [("str".into(), 45), ("dex".into(), 149), ("int".into(), 67)].into_iter().collect(),
        move_speed: 0.0,
        low: [("lightning".into(), 21.0)].into_iter().collect(),
        attribute: None,
    };

    let found = searches::queries("helmet", &[life.clone(), crit.clone(), proj.clone()], &needs, 81, &[20, 150]).unwrap();
    let must: HashMap<String, i64> =
        found[0].1["stats"][0]["filters"].as_array().unwrap().iter().filter_map(|f| Some((f["id"].as_str()?.to_owned(), f["value"]["min"].as_i64()?))).collect();
    assert_eq!(must.get("pseudo.pseudo_total_lightning_resistance"), Some(&3));
    assert_eq!(must.get(searches::RES), Some(&22));
    assert_eq!(found[0].1["filters"]["req_filters"]["filters"]["int"], json!({"max": 67}));

    let wide = searches::restrict(&found, &searches::SearchOptions { min_es: Some(30), min_ev: Some(100), ..Default::default() }, fake_filter, "Helmets", true).unwrap();
    assert!(wide.iter().all(|(_, q, _)| q["stats"].as_array().unwrap().len() == 1));
    let sorts: Vec<&Value> = wide.iter().map(|(_, _, s)| s).collect();
    assert_eq!(sorts, vec![&json!({"price": "asc"}), &json!({"es": "desc"}), &json!({"ev": "desc"})]);
    assert_eq!(wide[0].1["filters"]["equipment_filters"]["filters"], json!({"es": {"min": 30}, "ev": {"min": 100}}));
    assert_eq!(wide[0].1["filters"]["trade_filters"]["filters"]["price"]["max"], json!(150));

    let based = searches::restrict(
        &found,
        &searches::SearchOptions { base: Some("Kamasan Tiara".into()), require: vec!["3% increased Attack Speed".into()], ..Default::default() },
        fake_filter,
        "Helmets",
        true,
    )
    .unwrap();
    assert!(based.iter().all(|(_, q, _)| q["type"] == "Kamasan Tiara" && q["filters"]["req_filters"]["filters"].as_object().unwrap().len() == 1));
    assert!(based.last().unwrap().1["stats"][0]["filters"].as_array().unwrap().contains(&json!({"id": "explicit.increased Attack Speed", "value": {"min": 3.0}})));
    assert!(found[0].1.get("type").is_none() && found[0].1["filters"]["req_filters"]["filters"].get("int").is_some());

    let err =
        searches::restrict(&found, &searches::SearchOptions { require: vec!["5% nonsense".into()], ..Default::default() }, fake_filter, "Helmets", true).unwrap_err();
    assert!(err.contains("nonsense"));

    let jewels =
        searches::queries("jewel", &[speed.clone(), proj.clone(), crit.clone(), ("x".into(), "explicit.weak".into(), 0.1, 0.2)], &needs, 81, &[20, 150, 1000]).unwrap();
    assert_eq!(jewels[0].1["stats"][1]["value"], json!({"min": 3}));
    assert_eq!(jewels.len(), 6);
    assert_eq!(jewels.last().unwrap().2, json!({"price": "asc"}));

    let mut full = vec![("+2 to Level of all Projectile Skills".into(), "explicit.level".into(), 5.2, 10.4)];
    for n in 0..60 {
        full.push((format!("m{n}"), format!("explicit.m{n}"), 0.1, 1.0));
    }
    let query = searches::weighted_query("gloves", &full, 30.0, Some(&needs), 81, 150);
    let total_filters: usize = query["stats"].as_array().unwrap().iter().map(|g| g["filters"].as_array().unwrap().len()).sum();
    assert!(54 + 4 * total_filters + 14 <= 200);
    assert_eq!(query["stats"][0]["value"], json!({"min": 15.0}));
    let cut = &searches::restrict(
        &[("w".into(), query, json!({}))],
        &searches::SearchOptions { base: Some("Fine Bracers".into()), require: vec!["3% increased Attack Speed".into()], min_es: Some(5), min_ev: None },
        fake_filter,
        "Gloves",
        false,
    )
    .unwrap()[0]
        .1;
    let cut_total: usize = cut["stats"].as_array().unwrap().iter().map(|g| g["filters"].as_array().unwrap().len()).sum();
    assert!(cut_total + 2 <= searches::WEIGHTED_MODS);

    let missed = searches::overlooked("gloves", &full, std::slice::from_ref(&speed), Some(&needs), 81, 150);
    assert_eq!(missed[0].2, json!({"stat.explicit.level": "desc"}));
    assert!(searches::overlooked("gloves", &full[1..], std::slice::from_ref(&speed), Some(&needs), 81, 150).is_empty());
    assert!(
        searches::overlooked("belt", &[("Legacy".into(), "explicit.a|7".into(), 1.0, 9.0)], &[("life".into(), "explicit.b".into(), 1.0, 5.0)], None, 80, 50).is_empty()
    );

    assert_eq!(searches::price_steps(&[20, 150, 1000], 95000.0), vec![20, 150, 1000, 3122, 9747, 30429, 95000]);
    assert_eq!(searches::price_steps(&[20, 150, 1000], 1200.0), vec![20, 150, 1000, 1200]);
    assert_eq!(searches::price_steps(&[20, 150], 10.0), vec![10]);

    let levels = ("+3 to Level of all Projectile Skills".into(), "explicit.stat_1".into(), 4.0, 12.0);
    let local = ("120% increased Physical Damage".into(), "explicit.stat_2".into(), 0.2, 24.0);
    let asked = searches::weapon_queries("crossbow", &[local, levels], (400.0, 300.0), 80, &[50, 500], |s| !s.starts_with("fractured"));
    assert_eq!(asked[0].1["filters"]["equipment_filters"]["filters"], json!({"dps": {"min": 400}}));
    assert_eq!(asked[1].1["filters"]["equipment_filters"]["filters"], json!({"dps": {"min": 500}}));
    let ids: Vec<Vec<&str>> = asked
        .iter()
        .filter(|(_, q, _)| q["stats"].as_array().unwrap().len() > 1)
        .map(|(_, q, _)| q["stats"][1]["filters"].as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap()).collect())
        .collect();
    assert_eq!(ids, vec![vec!["explicit.stat_1", "desecrated.stat_1"]]);
    let rare = searches::rare_only(searches::weapon_queries("bow", &[], (0.0, 0.0), 80, &[100], |s| s.starts_with("explicit.")));
    assert!(rare.iter().all(|(_, q, _)| q["filters"]["type_filters"]["filters"]["rarity"] == json!({"option": "nonunique"})));
    assert_eq!(searches::plain_queries("focus", 80, &[50, 500])[0].2, json!({"price": "asc"}));
}

#[test]
fn upgrades_runes_steps_pairs_and_report() {
    let dir = tempdir().unwrap();
    let res = |fire: f64, cold: f64| Numbers { fire, cold, lightning: 75.0, ..Default::default() };
    let mut map = HashMap::new();
    map.insert((0, "Ring 1".into()), res(75.0, 75.0));
    map.insert((1, "Ring 1".into()), res(40.0, 75.0));
    map.insert((0, "Ring 2".into()), res(75.0, 75.0));
    map.insert((1, "Ring 2".into()), res(75.0, 70.0));
    assert_eq!(fu::least_needed(&map, &["Ring 1".into(), "Ring 2".into()]), "Ring 2");

    let mk = |price: f64, score: f64, dmg: f64, slot: &str, index: usize| fu::OfferRow {
        price,
        score,
        index,
        slot: slot.into(),
        dps: vec![dmg],
        ehp: 0.0,
        numbers: Numbers::default(),
        broken: vec![],
    };
    let cheap = mk(1.0, 4.6, 2.9, "Jewel 1", 1);
    let strong = mk(14.0, 5.2, 5.2, "Jewel 1", 1);
    let same = mk(20.0, 5.5, 5.3, "Jewel 1", 1);
    let other = mk(14.0, 3.0, 3.0, "Jewel 2", 2);
    let stepped = fu::steps(&[same, strong.clone(), cheap.clone()]);
    assert_eq!(stepped.len(), 2);
    assert_eq!(stepped[0].price, 1.0);
    assert_eq!(stepped[1].price, 14.0);
    let pair = fu::steps(&[mk(1.0, 3.0, 2.0, "Jewel 2", 1), cheap.clone(), other.clone()]);
    assert_eq!(pair.len(), 2);
    assert_eq!(pair[0].slot, "Jewel 1");
    assert_eq!(pair[1].slot, "Jewel 2");

    let old = Numbers { fire: 75.0, cold: 75.0, lightning: 75.0, short: 0.0, spirit: 5.0, move_speed: 100.0, charmslots: 2.0, charms: 2.0, ..Default::default() };
    let broken = Numbers { lightning: 54.0, short: 3.0, ..old.clone() };
    assert_eq!(problems(&broken, &old), vec!["lightning res 75 -> 54", "3 attribute points short"]);
    assert_eq!(check_set::faults(&Numbers { cold: 60.0, ..old.clone() }, &Numbers { cold: 54.0, ..old.clone() }), vec!["cold res still 60"]);

    let item = json!({
        "id": "a", "name": "Dusk <Joy>", "typeLine": "Covert Hood", "baseType": "Covert Hood",
        "sockets": [{}, {}], "socketedItems": [{}],
        "implicitMods": ["+1 [Life|to maximum Life]"], "explicitMods": ["+5 to Strength"]
    });
    let (count, text) = fu::with_rune(&item, "Greater Storm Rune");
    let text = text.unwrap();
    assert_eq!(count, 1);
    assert!(text.contains("Implicits: 2") && text.matches("{rune}+18% to Lightning").count() == 1);
    let mut corr = item.clone();
    corr["corrupted"] = json!(true);
    assert_eq!(fu::with_rune(&corr, "Greater Storm Rune"), (0, None));
    let mine = (vec!["Rune A".into()], vec!["{enchant}{rune}15% of Damage is taken from Mana before Life".into()]);
    let moved: Vec<String> = fu::variants(&item, "body", &mine).into_iter().filter(|(r, _)| r.contains("worn runes")).map(|(_, t)| t).collect();
    assert_eq!(moved.len(), 1);
    assert!(moved[0].contains(&mine.1[0]));
    assert!(fu::with_worn(&corr, &mine).is_none());
    assert_eq!(fu::variants(&item, "ring", &(vec![], vec![])).len(), 1);
    assert_eq!(fu::variants(&item, "helmet", &(vec![], vec![])).len(), 4);

    let entry = json!({"id": "a", "item": item, "listing": {"price": {"amount": 1, "currency": "chaos"}, "account": {"name": "x#1"}}});
    store::save(dir.path().join("upgrades_helmet"), &json!({"listings": {"a": entry}})).unwrap();
    let (_, slot, body, listing) = check_set::parse("dusk <joy> + greater storm rune @ Helmet", dir.path()).unwrap();
    assert_eq!(slot, "Helmet");
    assert!(body.contains("Lightning") && listing.unwrap()["id"] == "a");
    assert!(check_set::parse("Nobody", dir.path()).unwrap_err().contains("find_upgrades"));
    let (lbl, sl, bd, _) = check_set::parse("slot: Ring 2\nItem Class: Rings\nRarity: Rare\nGood Ring\nLazuli Ring", dir.path()).unwrap();
    assert_eq!((lbl.as_str(), sl.as_str()), ("Good Ring", "Ring 2"));
    assert!(bd.starts_with("Item Class"));

    let mut slots_map = Map::new();
    slots_map.insert(
        "helmet".into(),
        json!({"time": 0, "build": "b", "rows": [{
            "slot": "Helmet", "old": "Old", "name": "Dusk <Joy>", "base": "Covert Hood", "price": "1 chaos", "ex": 14, "dps": [1.0],
            "ehp": 2.0, "runes": "", "broken": "", "link": "https://x/?q=\"a\"&b", "mods": ["<b>"]
        }]}),
    );
    let html = report::page(&slots_map, &["Lightning Arrow".into()]);
    assert!(html.contains("Dusk &lt;Joy&gt;") && html.contains("&lt;b&gt;") && !html.contains("\"a\""));

    let guide = b"<P><Tree><Spec title=\"A\" nodes=\"1,2\"/><Spec title=\"B\" nodes=\"3\"/></Tree></P>";
    assert_eq!(passives::guide_nodes(guide, Some("B")).unwrap(), ("B".into(), "3".into()));
    assert!(passives::guide_nodes(guide, None).unwrap_err().contains("A, B"));

    let sold = json!({"item": {"name": "N", "typeLine": "B", "explicitMods": ["+1 [X|to Y]"], "extended": {"dps": 99.6}}, "listing": {"price": {"amount": 2, "currency": "chaos"}}});
    assert_eq!(listings::summary(&sold), "  2 chaos | N B | quality 0 | DPS 100 | +1 to Y");
    assert_eq!(
        listings::drawbacks(&json!({"implicitMods": [{"description": "50% reduced Projectile Range"}], "explicitMods": ["+5 to Dexterity"]})),
        vec!["50% reduced Projectile Range, which PoB ignores"]
    );
    assert!(
        listings::pob_text(&json!({"typeLine": "Diamond", "name": "Heart", "rarity": "Unique", "properties": [{"name": "Limited to", "values": [["1", 0]]}]}), false)
            .contains("Limited to: 1")
    );
    assert_eq!(kinds::of_base(&[vec!["Breach Ring".into(), "Ring".into(), "".into(), "40".into()]], "breach ring").unwrap(), ("ring".into(), "Breach Ring".into()));
    assert_eq!(
        kinds::of_base(&[vec!["Ultimate Mana Flask".into(), "Flask".into(), "Mana".into(), "60".into()]], "x").unwrap(),
        ("mana flask".into(), "Ultimate Mana Flask".into())
    );
    assert!(kinds::of_base(&[], "Djinn Barya").unwrap_err().contains("search_item"));

    assert!(
        flasks::queries("mana flask", 80, 100, None)
            .iter()
            .all(|(_, q, _)| q["stats"].as_array().unwrap().contains(&json!({"type": "not", "filters": [{"id": flasks::COSTS_LIFE}]})))
    );
    let charms = flasks::queries("charm", 80, 100, Some("Ruby Charm"));
    assert_eq!(charms.len(), 1);
    assert_eq!(charms[0].1["type"], "Ruby Charm");
    assert!(charms[0].1.get("name").is_none());
    assert_eq!(flasks::queries("charm", 80, 100, None).len(), 4);
}

#[test]
fn uniques_best_set_and_rate_limit_waiting() {
    struct Calm;
    impl Runner for Calm {
        fn run(&mut self, _script: &str, _xml: &[u8], args: &BTreeMap<String, String>) -> Result<String, String> {
            let ehp = if args.get("conditions").is_some_and(|c| c.contains("conditionBeenHitRecently")) { 100 } else { 130 };
            let row = |e: i32| {
                FIELDS
                    .iter()
                    .map(|&f| {
                        if f == "dps" {
                            "100"
                        } else if f == "ehp" {
                            if e == 100 { "100" } else { "130" }
                        } else {
                            "0"
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\t")
            };
            Ok(format!("base\t{}\nunique\tBelt\tCalm\tLinen Belt\t\t\t0\t{}", row(100), row(ehp)))
        }
    }
    let rows = uniques::shortlist(&mut Calm, b"", "belt", 90, &["LA".into()], "", 0.5).unwrap();
    assert!(rows[0].ehp.abs() < 1e-9);

    struct Known;
    impl Runner for Known {
        fn run(&mut self, _script: &str, _xml: &[u8], _args: &BTreeMap<String, String>) -> Result<String, String> {
            let row = |dps: i32, fire: i32| {
                let mut v = vec![dps.to_string(), "100".into(), fire.to_string(), "75".into(), "75".into()];
                v.resize(FIELDS.len(), "0".into());
                v.join("\t")
            };
            Ok(format!(
                "base\t{}\nunique\tRing 1\tU\tB\tStrong\tGrants X\t0\t{}\nunique\tRing 2\tU\tB\tSafe\tGain (9-15)% Y\t1\t{}\nunique\tRing 1\tW\tB\t\t\t0\t{}",
                row(100, 75),
                row(130, 60),
                row(110, 75),
                row(90, 75)
            ))
        }
    }
    let urows = uniques::shortlist(&mut Known, b"", "ring", 80, &["LA".into()], "", 0.5).unwrap();
    assert_eq!(urows[0].title, "U");
    assert_eq!(urows[0].variant, "Safe");
    assert_eq!(urows[0].score.round() as i32, 10);
    let worth = uniques::worth_it(&urows);
    assert_eq!(worth.len(), 1);
    let q = uniques::queries(
        |_, ms| Ok((ms.iter().map(|m| if m.contains("Grants") { ("explicit.a|7".into(), None) } else { ("explicit.b".into(), Some(9.0)) }).collect(), vec![])),
        &worth,
        80,
        500,
    )
    .unwrap();
    assert_eq!(q[0].1["stats"][0]["filters"], json!([{"id": "explicit.b"}]));

    struct Passives;
    impl Runner for Passives {
        fn run(&mut self, _script: &str, _xml: &[u8], args: &BTreeMap<String, String>) -> Result<String, String> {
            let hit = args.get("conditions").is_some_and(|c| c.contains("BeenHit"));
            let rows =
                [("1", "Mark", 110, 100), ("2", "Good", 100, if hit { 100 } else { 130 }), ("3", "Weak", 101, 100), ("4", "Power", 107, 100), ("5", "Rare", 150, 100)];
            let mut out = vec!["base\t100\t100\t0\t0".to_owned()];
            for (n, name, d, e) in rows {
                out.push(format!("node\t{n}\t{name}\t{d}\t{e}\t0\t0"));
            }
            Ok(out.join("\n"))
        }
    }
    let mut mega_input = urows[0].clone();
    mega_input.title = "Megalomaniac".into();
    let mega = uniques::with_megalomaniac(vec![mega_input], &mut Passives, b"", &["LA".into()], "", 0.5, |s| s != format!("{}5", uniques::ALLOCATES)).unwrap();
    assert_eq!(mega[0].stats, vec![format!("{}1", uniques::ALLOCATES), format!("{}4", uniques::ALLOCATES)]);

    // best_set assemble & improve
    let offer = |num: usize, price: f64, score: f64, fire: f64| best_set::Candidate {
        price,
        entry: json!({"id": num.to_string()}),
        runes: String::new(),
        text: num,
        score,
        change: vec![(1.0 + score / 100.0).ln(), 0.0, fire, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        short: 0,
    };
    let mut slots = BTreeMap::new();
    slots.insert("Ring 1".into(), vec![offer(1, 10.0, 10.0, -20.0), offer(2, 10.0, 4.0, 0.0)]);
    slots.insert("Belt".into(), vec![offer(3, 10.0, 1.0, 25.0), offer(4, 60.0, 9.0, 0.0)]);
    slots.insert("Ring 2".into(), vec![offer(1, 10.0, 10.0, -20.0)]);
    let sets = best_set::assemble(&slots, 0.0, 50.0, 1, 0.5, false);
    let top = sets.iter().max_by(|a, b| (a.0 - 0.7 * a.1).total_cmp(&(b.0 - 0.7 * b.1))).unwrap();
    assert_eq!(top.1, 0.0);
    assert!(top.3.values().any(|c| c.text == 1) && top.3.values().any(|c| c.text == 3));
    assert!(sets.iter().all(|s| s.2 <= 50.0 && s.3.values().map(|c| c.id()).collect::<HashSet<_>>().len() == s.3.len()));

    let mut start = BTreeMap::new();
    start.insert("Belt".into(), slots["Belt"][0].clone());
    let (climbed, _) = best_set::improve(start, 1.0, &slots, 100.0, 4, |some| Ok(some.to_vec()), |_, items| items.values().map(|c| c.score).sum()).unwrap();
    assert!(climbed["Belt"].text == 4 && climbed.values().any(|c| c.text == 1));

    // rate limit waiting in listings::search
    struct Refusing(AtomicUsize);
    impl Wire for Refusing {
        fn send(&self, _url: &str, _body: Option<&Value>) -> Result<Reply, String> {
            let n = self.0.fetch_add(1, Ordering::SeqCst) + 1;
            if n == 2 {
                return Ok(Reply { status: 429, headers: vec![("Retry-After".into(), "600".into())], body: vec![] });
            }
            Ok(Reply { status: 200, headers: vec![], body: br#"{"result":[],"total":0,"id":"s"}"#.to_vec() })
        }
    }
    let dir = tempdir().unwrap();
    let clock = Arc::new(FakeClock::new(1_000_000.0));
    let wire = Arc::new(Refusing(AtomicUsize::new(0)));
    let mut market = Market::new(dir.path(), "Test", dir.path(), wire.clone(), clock.clone()).unwrap();
    market.site.limits = Limits { search: 0.0, fetch: 0.0, quick_search: 0.0, quick_fetch: 0.0, quick_under: 100, total: 100, careful: 100 };
    market.site.state.rules.insert("search".into(), vec![(100, 1)]);
    market.patience = 700.0;
    let three: Vec<(String, Value, Value)> = ["a", "b", "c"].into_iter().map(|n| (n.into(), json!({}), json!({}))).collect();
    let mut failed = vec![];
    listings::search(&mut market, &three, |_| {}, Some(&mut failed), 10, None);
    assert!(failed.is_empty());
    assert_eq!(*clock.slept.lock().unwrap(), vec![605.0]);
    assert!((market.patience - 95.0).abs() < 1e-6);
    assert_eq!(wire.0.load(Ordering::SeqCst), 4);
}

#[test]
fn convert_build_to_pob_and_trade_login() {
    let dir = tempdir().unwrap();
    let write = |rel: &str, text: &str| {
        let p = dir.path().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
        p
    };
    let tree = "return {\n\tnodes={\n\t\t[11]={\n\t\t\tname=\"Attribute\",\n\t\t\tstringId=\"attributes1\"\n\t\t},\n\t\t[12]={\n\t\t\tname=\"Point Blank\",\n\t\t\tisMultipleChoiceVariant=true,\n\t\t\toptions={ { effectId=501 }, { effectId=502 } },\n\t\t\tstringId=\"choice1\"\n\t\t},\n\t\t[13]={\n\t\t\tname=\"Sharp\",\n\t\t\tstringId=\"notable1\"\n\t\t}\n\t}\n}\n";
    let gems = "return {\n\t[\"Metadata/Items/Gems/SkillGemArrow\"] = {\n\t\tname = \"Lightning Arrow\",\n\t\tgameId = \"Metadata/Items/Gem/SkillGemArrow\",\n\t\tvariantId = \"Arrow\",\n\t\tgrantedEffectId = \"ArrowPlayer\",\n\t},\n\t[\"Metadata/Items/Gems/SupportGemMore\"] = {\n\t\tname = \"More\",\n\t\tgameId = \"Metadata/Items/Gems/SupportGemMore\",\n\t\tvariantId = \"MoreSupport\",\n\t\tgrantedEffectId = \"SupportMorePlayer\",\n\t},\n}\n";
    let guide = json!({
        "ascendancy": "Ranger1",
        "passives": [{"id": "attributes1"}, {"id": "choice1", "weapon_set": 2}, {"id": "notable1", "weapon_set": 1}, {"id": "gone"}],
        "skills": [{"id": "Metadata/Items/Gems/SkillGemArrow", "support_skills": ["Metadata/Items/Gem/SupportGemMore", "Metadata/Items/Gems/New"]}],
        "inventory_slots": [{"inventory_id": "Ring1", "additional_text": "<b>{Life}</b> first"}, {"inventory_id": "Flask1"}]
    });
    let variant = json!({"attributes": {"11": 1, "12": 1}, "jewels": {"900": 5, "901": 5, "902": 6}, "history": []});
    let planner = json!({"data": json!({
        "profiles": [
            {"name": "Early", "passives": {"variants": [variant]}},
            {"name": "Hybrid Endgame", "passives": {"variants": [variant]}},
        ],
        "items": {
            "5": {"base": "x/JewelDex", "rarity": "rare", "stats": {"explicit": {"attack_speed_+%": 4}}},
            "6": {"base": "x/JewelDex", "rarity": "rare", "stats": {"explicit": {"new_stat": 4}}},
        }
    }).to_string()});
    let ring = "Item Class: Rings\nRarity: Rare\nDire Loop\nRuby Ring\n--------\n{ Implicit Modifier }\n+25(20-30)% to Fire Resistance\n--------\n+80 to maximum Life";
    write(&format!("pob/TreeData/{}/tree.lua", build_to_pob::TREE_VERSION), tree);
    write("pob/Data/Gems.lua", gems);
    let planner_path = write("planner.json", &planner.to_string());
    let gear_path = write("gear.txt", &format!("===== ring1 =====\n{ring}\n"));
    write("builds/Guide - Hybrid Endgame.build", &guide.to_string());
    write("builds/Guide - Early.build", &guide.to_string());
    let out_xml = dir.path().join("out.xml");
    let said = build_to_pob::convert_dir(
        &dir.path().join("pob"),
        &dir.path().join("builds"),
        Some(&gear_path),
        &out_xml,
        100,
        planner_path.to_str().unwrap(),
        "test",
        "Hybrid Endgame",
    )
    .unwrap();
    let xml = fs::read_to_string(&out_xml).unwrap();
    assert!(xml.contains("activeSpec=\"2\"") && xml.contains("activeItemSet=\"2\""));
    assert!(xml.contains("nodes=\"11,12,13,34570,"));
    assert!(xml.contains("dexNodes=\"11\"") && xml.contains("nodeId=\"12\" effectId=\"502\""));
    assert!(xml.contains("<WeaponSet1 nodes=\"13\"/>") && xml.contains("<WeaponSet2 nodes=\"12\"/>"));
    assert!(xml.contains("nameSpec=\"Lightning Arrow\"") && xml.contains("nameSpec=\"More\""));
    assert!(xml.contains("4% increased Attack Speed") && xml.contains("itemId=\"2\""));
    assert!(xml.contains("+25% to Fire Resistance (implicit)") && xml.contains("note=\"Life first\""));
    assert!(said.contains("Unresolved: 6") && said.contains("passive gone") && said.contains("jewel 6"));

    write("builds/Guide - Unknown.build", &guide.to_string());
    let err = build_to_pob::convert_dir(
        &dir.path().join("pob"),
        &dir.path().join("builds"),
        Some(&gear_path),
        &out_xml,
        100,
        planner_path.to_str().unwrap(),
        "test",
        "Hybrid Endgame",
    )
    .unwrap_err();
    assert!(err.contains("Unknown") && err.contains("Hybrid Endgame"));

    // trade_login
    type SeenCall = Arc<Mutex<Option<(String, BTreeMap<String, String>)>>>;
    struct LoginEngine {
        status: Arc<Mutex<u16>>,
        reply: Arc<Mutex<Vec<u8>>>,
        error: Arc<Mutex<Option<String>>>,
        seen: SeenCall,
    }
    impl Runner for LoginEngine {
        fn run(&mut self, script: &str, _xml: &[u8], args: &BTreeMap<String, String>) -> Result<String, String> {
            *self.seen.lock().unwrap() = Some((script.into(), args.clone()));
            if let Some(err) = self.error.lock().unwrap().clone() {
                return Err(err);
            }
            fs::write(Path::new(&args["out"]), &*self.reply.lock().unwrap()).unwrap();
            let st = *self.status.lock().unwrap();
            Ok(format!(
                "status\t{st}\nheader\tx-rate-limit-rules\tAccount\nheader\tX-Rate-Limit-Account\t3:5:60\nheader\tX-Rate-Limit-Account-State\t1:5:0\nheader\tRetry-After\t90\n"
            ))
        }
    }
    let status = Arc::new(Mutex::new(200u16));
    let reply = Arc::new(Mutex::new(br#"{"result":[]}"#.to_vec()));
    let error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let seen = Arc::new(Mutex::new(None));
    let eng = LoginEngine { status: status.clone(), reply: reply.clone(), error: error.clone(), seen: seen.clone() };
    let login = Arc::new(trade_login::Login::with_args(
        eng,
        b"build".to_vec(),
        BTreeMap::from([("settings".into(), "S".into()), ("newsettings".into(), "N".into()), ("norefresh".into(), "1".into())]),
    ));
    let db = dir.path().join("db");
    let clock = Arc::new(FakeClock::new(1000.0));
    let mut market = Market::new(&db, "Test", dir.path(), login.clone(), clock.clone()).unwrap();
    market.site.login = Some(login.clone());
    market.site.limits = Limits { search: 0.0, fetch: 0.0, quick_search: 0.0, quick_fetch: 0.0, quick_under: 100, total: 100, careful: 100 };
    let url = "https://www.pathofexile.com/api/trade2/search/poe2/Test";
    assert_eq!(market.site.get(url, Some(&json!({"query": 1})), Some("search")).unwrap(), json!({"result": []}));
    let (script, args) = seen.lock().unwrap().clone().unwrap();
    assert_eq!(script, "trade.lua");
    assert_eq!(args["settings"], "S");
    assert!(!Path::new(&args["out"]).exists());
    assert_eq!(market.site.state.rules.get("search"), Some(&vec![(3, 5)]));

    *status.lock().unwrap() = 400;
    *reply.lock().unwrap() = br#"{"error":"bad query"}"#.to_vec();
    let err400 = market.site.get(url, Some(&json!({})), Some("fetch")).unwrap_err().to_string();
    assert!(err400.contains("HTTP 400") && err400.contains("bad query"));

    *error.lock().unwrap() = Some("the PoB login expired: open PoB".into());
    let exp = login.send(url, None).unwrap_err();
    assert_eq!(exp, "PoB login: the PoB login expired: open PoB");

    *error.lock().unwrap() = None;
    *status.lock().unwrap() = 429;
    let limited = market.site.get(url, Some(&json!({})), Some("search")).unwrap_err();
    assert!(matches!(limited, Error::Limited { wait, .. } if (wait - 90.0).abs() < 1e-6));
}

#[test]
fn character_helpers_smoke() {
    // effects::variants & pob_sync::summary_xml
    let old = br#"<PathOfBuilding2><Build level="80"/><Tree activeSpec="1"><Spec nodes="1,2"><Sockets/></Spec></Tree><Skills activeSkillSet="1"><SkillSet id="1"><Skill><Gem nameSpec="LA" level="18" quality="0" enabled="true"/></Skill></SkillSet></Skills><Items activeItemSet="1"><Item id="1">Rarity: RARE
Old Ring
Ruby Ring</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#;
    let new = br#"<PathOfBuilding2><Build level="81"/><Tree activeSpec="1"><Spec nodes="1,2,3"><Sockets/></Spec></Tree><Skills activeSkillSet="1"><SkillSet id="1"><Skill><Gem nameSpec="LA" level="19" quality="20" enabled="true"/></Skill></SkillSet></Skills><Items activeItemSet="1"><Item id="1">Rarity: RARE
New Ring
Ruby Ring</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#;
    let vars = effects::variants(old, new);
    assert_eq!(vars.len(), 3);
    assert!(vars[0].0.contains("Ring 1") && vars[1].0.contains("LA") && vars[2].0.contains("passive tree"));
    let s = pob_sync::summary_xml(std::str::from_utf8(new).unwrap()).unwrap();
    assert_eq!(s.level, "81");
    assert_eq!(s.node_count, 3);
    assert_eq!(s.slots.get("Ring 1").map(String::as_str), Some("New Ring, Ruby Ring"));

    // supports::holder
    let meta_xml = br#"<Skills activeSkillSet="1"><SkillSet id="1"><Skill><Gem nameSpec="Mirage Deadeye"/><Gem nameSpec="Lightning Arrow"/></Skill></SkillSet></Skills>"#;
    assert_eq!(supports::holder(meta_xml, "Lightning Arrow"), "Mirage Deadeye");
    assert_eq!(supports::holder(meta_xml, "Mirage Deadeye"), "Mirage Deadeye");

    // requirements::solve
    let facts = requirements::Facts {
        slot: None,
        have: [("Str".into(), (40, 55, 0)), ("Dex".into(), (120, 90, 0))].into_iter().collect(),
        empty: BTreeMap::new(),
        nodes: vec![("1".into(), "Dex".into(), "Notable".into()), ("2".into(), "Dex".into(), "Notable".into()), ("3".into(), "Dex".into(), "Notable".into())],
        switch: HashMap::new(),
        runes: vec![requirements::RuneOption {
            slot: "Body Armour".into(),
            socket: 1,
            old: "Iron Rune".into(),
            new: "Greater Robust Rune".into(),
            dps: vec![0.0],
            ehp: -0.5,
            score: -0.25,
            broken: vec![],
        }],
    };
    let ways = requirements::solve(&facts, "Str", 2, &HashMap::new());
    assert_eq!(ways.len(), 2);
    assert_eq!(ways[0].0, 0);
    assert_eq!(ways[0].2, vec![("Dex".into(), 3)]);
    assert_eq!(ways[1].0, 1);
    assert_eq!(ways[1].2, vec![("Dex".into(), 1)]);

    // sockets::jewels & what_next::choose
    let mut srows = BTreeMap::new();
    let sm = |score: f64| sockets::SocketMeasure { damage: score, ehp: 0.0, calm: 0.0, score, broken: vec![] };
    srows.insert(vec!["mod".into(), "Emerald".into(), "Prefix".into(), "g1".into(), "15% Attack".into()], sm(5.0));
    srows.insert(vec!["mod".into(), "Emerald".into(), "Prefix".into(), "g2".into(), "12% Proj".into()], sm(4.0));
    srows.insert(vec!["mod".into(), "Emerald".into(), "Prefix".into(), "g3".into(), "10% Ele".into()], sm(3.0));
    srows.insert(vec!["mod".into(), "Emerald".into(), "Suffix".into(), "g4".into(), "4% Speed".into()], sm(2.0));
    let j = sockets::jewels(&srows, 0.0);
    assert_eq!(j, vec![("Emerald".into(), vec!["15% Attack".into(), "12% Proj".into(), "4% Speed".into()])]);

    let chosen = what_next::choose(
        &[
            what_next::NextRow {
                kind: "instill".into(),
                name: "Stormkeeper".into(),
                place: String::new(),
                score: 5.0,
                damage: 5.0,
                ehp: 0.0,
                calm: 0.0,
                price: 30.0,
                cost: String::new(),
                how: String::new(),
                step: Some(("instill".into(), "Stormkeeper".into(), String::new())),
            },
            what_next::NextRow {
                kind: "passives".into(),
                name: "Stormkeeper".into(),
                place: String::new(),
                score: 4.0,
                damage: 4.0,
                ehp: 0.0,
                calm: 0.0,
                price: 0.0,
                cost: String::new(),
                how: String::new(),
                step: Some(("passives".into(), "1".into(), "2".into())),
            },
        ],
        100.0,
        false,
    );
    assert_eq!(chosen.len(), 1);
}
