// SPDX-License-Identifier: AGPL-3.0-only
//! Offline tests of builds, PoB engine helpers, measure, crafting, craft_plan, sell_plan, corruption,
//! trade report/finish/check_set/best_set, and character analysis tools.
use exilekit::{
    builds,
    character::{augments, changes, instills, polish, skills, weak_spots, wear},
    crafting::{
        self, Bench, Judge, Mod, Shield, corruption,
        plan::{self as craft_plan, Step, Steps, Try},
        sell_plan::{self, Buyers},
    },
    measure::{self, Numbers},
    pob_engine::{self, PURE, SCRATCH},
    trade::{combos::Combo, finish, listings, report},
};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
};

const BUILD_A: &str = r#"<PathOfBuilding2><Items activeItemSet="2"><Item id="1">Old Hat</Item><Item id="2">Guide Jewel</Item><Item id="3">New Hat</Item>
<ItemSet id="1" title="A"><Slot name="Helmet" itemId="1"/><Slot name="Belt" itemId="1"/><Slot name="Jewel 5" itemId="2"/></ItemSet>
<ItemSet id="2" title="B"><Slot name="Helmet" itemId="3"/><Slot name="Jewel 5" itemId="1"/></ItemSet></Items>
<Config><Input name="guide"/></Config></PathOfBuilding2>"#;

const BUILD_MINE: &str = r#"<PathOfBuilding2><Items activeItemSet="2"><Item id="1">Old Hat</Item><Item id="2">Guide Jewel</Item><Item id="3">New Hat</Item>
<ItemSet id="1" title="A"><Slot name="Helmet" itemId="1"/><Slot name="Belt" itemId="1"/><Slot name="Jewel 5" itemId="2"/></ItemSet>
<ItemSet id="2" title="B"><Slot name="Helmet" itemId="3"/><Slot name="Jewel 5" itemId="1"/></ItemSet></Items>
<Config><Input name="mine"/></Config></PathOfBuilding2>"#;

#[test]
fn measure_and_builds() {
    assert_eq!(measure::states("a", ""), vec!["a"]);
    assert_eq!(measure::states("a", "b"), vec!["a", "a,b"]);
    assert_eq!(measure::breakeven(&[0.0, 16.7], &[4.5, 4.5]), "above 27% uptime");
    assert_eq!(measure::breakeven(&[4.5, 4.5], &[0.0, 16.7]), "below 27% uptime");
    assert_eq!(measure::breakeven(&[5.0, 6.0], &[4.0, 6.0]), "always");
    assert_eq!(measure::breakeven(&[4.0, 4.0], &[4.0, 4.0]), "never");
    assert_eq!(measure::breakeven(&[2.0], &[1.0]), "always");
    assert_eq!(measure::breakeven(&[1.0], &[2.0]), "never");
    assert_eq!(measure::average(&[0.0, 10.0], 0.3), 3.0);
    assert_eq!(measure::average(&[4.0], 0.3), 4.0);
    let ch = measure::change(&[vec![110.0, 300.0]], &[vec![100.0, 200.0]]);
    assert!((ch[0] - 30.0).abs() < 1e-9);

    let worn = builds::worn(BUILD_A);
    assert_eq!(worn.get("Helmet").map(String::as_str), Some("New Hat"));
    assert_eq!(worn.get("Jewel 5").map(String::as_str), Some("Old Hat"));

    let dressed = builds::dress(BUILD_A, BUILD_MINE, "A").unwrap();
    let dressed_worn = builds::worn_set(&dressed, "A");
    assert_eq!(dressed_worn.get("Helmet").map(String::as_str), Some("New Hat"));
    assert!(!dressed_worn.contains_key("Belt"));
    assert_eq!(dressed_worn.get("Jewel 5").map(String::as_str), Some("Guide Jewel"));
    assert!(dressed.contains(r#"name="mine""#));
    assert!(builds::dress(BUILD_A, BUILD_MINE, "C").unwrap_err().contains("A, B"));

    let base = Numbers { manaregen: 75.0, manacost: 75.0, physhit: 75.0, chaoshit: 75.0, elementhit: 75.0, ..Default::default() };
    let mut worse_mana = base.clone();
    worse_mana.manacost = 100.0;
    assert!(measure::cautions(&worse_mana, &base).join(" ").contains("mana +0/s -> -25/s"));
    let mut better_mana = base.clone();
    better_mana.manacost = 50.0;
    assert!(measure::cautions(&better_mana, &base).is_empty());
    let mut worse_hit = base.clone();
    worse_hit.physhit = 60.0;
    assert!(measure::cautions(&worse_hit, &base).join(" ").contains("physical hit survived 75 -> 60"));
}

#[test]
fn pob_engine_cache_and_scratch_tidy() {
    let folder = tempfile::tempdir().unwrap();
    let temp_dir = folder.path().join("temp");
    for name in ["old", "full", "new"] {
        fs::create_dir_all(temp_dir.join(format!("{SCRATCH}{name}"))).unwrap();
    }
    fs::write(temp_dir.join(format!("{SCRATCH}full")).join("x"), "").unwrap();
    // tidy with age=0 removes only empty folders; with large age removes nothing
    pob_engine::tidy(&temp_dir, 999999.0);
    assert_eq!(fs::read_dir(&temp_dir).unwrap().count(), 3);
    pob_engine::tidy(&temp_dir, 0.0);
    let mut left: Vec<String> = fs::read_dir(&temp_dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    assert_eq!(left, vec![format!("{SCRATCH}full")]);

    // answer_file hashing changes when input file changes
    let lua_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lua");
    let items_file = folder.path().join("items.txt");
    fs::write(&items_file, "one").unwrap();
    let mut args = BTreeMap::from([("skill".into(), "A".into()), ("items".into(), items_file.to_string_lossy().into_owned())]);
    let f1 = pob_engine::answer_file(&lua_dir, "stats.lua", b"<xml/>", &args, folder.path(), folder.path());
    args.insert("skill".into(), "B".into());
    let f2 = pob_engine::answer_file(&lua_dir, "stats.lua", b"<xml/>", &args, folder.path(), folder.path());
    assert_ne!(f1, f2);
    args.insert("skill".into(), "A".into());
    fs::write(&items_file, "two").unwrap();
    let f3 = pob_engine::answer_file(&lua_dir, "stats.lua", b"<xml/>", &args, folder.path(), folder.path());
    assert_ne!(f1, f3);

    // PURE scripts must not touch IO/network/login
    for script in PURE {
        let code = fs::read_to_string(lua_dir.join(script)).unwrap();
        assert!(!code.contains("io.open") && !code.contains("REAL_REQUIRE") && !code.contains("SaveDB") && !code.contains("Download"), "{script}");
    }
}

#[test]
fn crafting_identify_bench_plans_and_sell_plan() {
    assert_eq!(
        crafting::template("(5-7)% increased Light Radius\x1f+(10-20) to Accuracy Rating"),
        crafting::template("+# to Accuracy Rating, #% increased Light Radius")
    );
    assert_eq!(crafting::middle("Adds (1-10) to (157-197) Lightning Damage"), "Adds 6 to 177 Lightning Damage");

    let affixes = vec![
        ("Prefix".into(), "Phys".into(), 60, "(135-154)% increased Physical Damage".into(), "roll".into()),
        ("Prefix".into(), "Phys".into(), 46, "(110-134)% increased Physical Damage".into(), "roll".into()),
        ("Prefix".into(), "Hybrid".into(), 54, "(45-54)% increased Physical Damage\x1f+(98-123) to Accuracy Rating".into(), "roll".into()),
        ("Prefix".into(), "Accuracy".into(), 48, "+(168-236) to Accuracy Rating".into(), "roll".into()),
        ("Suffix".into(), "Dex".into(), 44, "+(21-24) to Dexterity".into(), "roll".into()),
    ];
    let mut notes = vec![];
    let own = crafting::identify(
        &[("".into(), "140% increased Physical Damage".into()), ("".into(), "+183 to Accuracy Rating".into()), ("fractured".into(), "+22 to Dexterity".into())],
        &affixes,
        3,
        Some(&mut notes),
    );
    assert_eq!(
        own.iter().map(|(a, _, _)| a.as_ref().map(|x| (x.1.as_str(), x.2))).collect::<Vec<_>>(),
        vec![Some(("Phys", 60)), Some(("Accuracy", 48)), Some(("Dex", 44))]
    );
    assert_eq!(own[2].2, "fractured");

    // hybrid sum taken apart
    let own2 = crafting::identify(&[("".into(), "190% increased Physical Damage".into()), ("".into(), "+110 to Accuracy Rating".into())], &affixes, 3, None);
    let mut groups: Vec<&str> = own2.iter().filter_map(|(a, _, _)| a.as_ref().map(|x| x.1.as_str())).collect();
    groups.sort();
    assert_eq!(groups, vec!["Hybrid", "Phys"]);

    // advanced copy one_by_one
    let adv = "Sockets: S\n--------\n{ Implicit Modifier }\n+10% to Fire Resistance\n--------\n{ Fractured Prefix Modifier \"Heavy\" (Tier: 7) \u{2014} Damage, Physical }\n63(50-64)% increased Physical Damage\n{ Prefix Modifier \"Champion's\" (Tier: 1) \u{2014} Damage }\n77(75-79)% increased Physical Damage\n+183(175-200) to Accuracy Rating";
    let plain_lines: Vec<&str> = crafting::one_by_one(adv).lines().skip(2).map(str::to_owned).collect::<Vec<_>>().leak().iter().map(String::as_str).collect();
    assert_eq!(
        plain_lines,
        vec!["+10% to Fire Resistance (implicit)", "--------", "63% increased Physical Damage (fractured)", "77% increased Physical Damage", "+183 to Accuracy Rating"]
    );

    // Bench & Shield & Judge
    let make_mod = |side: &str, group: &str, level: u32, weight: f64, gain: f64, fractured: bool| Mod {
        id: 0,
        side: side.into(),
        group: group.into(),
        level,
        weight,
        lines: vec![group.into()],
        effect: vec![gain, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        fractured,
        made: String::new(),
        tags: vec![],
    };
    let mut pool = vec![
        make_mod("Prefix", "A", 1, 100.0, 0.0, false),
        make_mod("Prefix", "A", 60, 100.0, 0.2, false),
        make_mod("Prefix", "B", 20, 100.0, 0.0, false),
        make_mod("Suffix", "C", 1, 100.0, 0.1, false),
    ];
    for (i, m) in pool.iter_mut().enumerate() {
        m.id = i + 1;
    }
    let mut bench = Bench::new(pool.clone(), 1, 1);
    let mut kept = make_mod("Prefix", "K", 1, 0.0, 0.0, true);
    kept.id = 99;
    assert_eq!(bench.add(&[kept.clone()], 0, None).len(), 2);
    for _ in 0..50 {
        let after = bench.chaos(&[kept.clone(), pool[3].clone()], 0);
        assert!(after.iter().any(|m| m.id == kept.id));
    }
    assert_eq!(bench.chaos(&[kept.clone()], 0), vec![kept.clone()]);
    assert_eq!(crafting::odds(&[(Some(1), vec![]), (Some(3), vec![]), (None, vec![]), (None, vec![])], 3), (0.5, 2.5));
    assert_eq!(crafting::odds(&[(Some(1), vec![]), (Some(3), vec![]), (None, vec![]), (None, vec![])], 2), (0.25, 1.75));

    // Shield resistance cap
    let shield = Shield::new(1, vec![vec![(75.0, 1.0)], vec![(75.0, 1.0)], vec![(45.0, 1.0), (60.0, 1.1), (75.0, 1.2)]]);
    let nums = |light: f64, pool_v: f64| vec![0.0, pool_v, 0.0, 0.0, 0.0, 75.0, 75.0, light, 0.0, 0.0];
    let base_w = shield.without(&nums(45.0, 1.0));
    let capped = Judge::new(nums(75.0, 1.2), base_w.clone(), 1, 0.5, 0.0, Some(shield.clone()));
    let top_w = shield.without(&nums(75.0, 1.2));
    let eff: Vec<f64> = top_w.iter().zip(&base_w).map(|(a, b)| a - b).collect();
    let res_mod = Mod {
        id: 50,
        side: "Suffix".into(),
        group: "L".into(),
        level: 1,
        weight: 1.0,
        lines: vec!["+30% to Lightning Resistance".into()],
        effect: eff,
        fractured: false,
        made: String::new(),
        tags: vec![],
    };
    assert!(capped.score(&capped.total(std::slice::from_ref(&res_mod))).abs() < 1e-9);
    assert!(capped.score(&capped.total(&[res_mod.clone(), res_mod])).abs() < 1e-9);

    // craft_plan gates
    let tries = vec![
        Try { path: vec![(0, -5.0, 1.0), (1, 3.0, 50.0)], won: true, lost: false, mods: vec![] },
        Try { path: vec![(0, -5.0, 1.0), (1, -9.0, 50.0)], won: false, lost: false, mods: vec![] },
    ];
    let tries20: Vec<Try> = (0..10).flat_map(|_| tries.clone()).collect();
    assert_eq!(craft_plan::gates(&tries20, 2, 100.0)[1], 3.0);
    assert!(craft_plan::gates(&tries20, 2, 10.0)[1].is_infinite());

    // craft_plan Steps & search
    let worn = vec![0.0, 0.0, 0.0, 4.0, 0.0, 90.0, 75.0, 60.0, 130.0, 5.0];
    let judge = Judge::new(worn.clone(), worn, 1, 0.5, 0.0, None);
    let prices = HashMap::from([("chaos orb".into(), 1.0), ("exalted orb".into(), 1.0)]);
    let mut tools = Steps::new("Rare", "Bow", 80, vec![kept.clone(), pool[3].clone()], vec![], vec![], vec![], vec![], judge, Bench::new(pool, 1, 1), prices);
    let names: Vec<String> = tools.every(100.0).into_iter().map(|s| s.name).collect();
    assert!(names.contains(&"Chaos Orb".to_owned()));
    assert!(!names.contains(&"Greater Chaos Orb".to_owned()));
    let _ = tools.fracture(&[]);

    // sell_plan Buyers & judge
    let life = Mod {
        id: 1,
        side: "Prefix".into(),
        group: "Life".into(),
        level: 1,
        weight: 0.0,
        lines: vec!["+120 to maximum Life".into()],
        effect: vec![],
        fractured: false,
        made: String::new(),
        tags: vec![],
    };
    let fire = Mod {
        id: 2,
        side: "Suffix".into(),
        group: "Fire".into(),
        level: 1,
        weight: 0.0,
        lines: vec!["+40% to Fire Resistance".into()],
        effect: vec![],
        fractured: false,
        made: String::new(),
        tags: vec![],
    };
    let cold = Mod {
        id: 3,
        side: "Suffix".into(),
        group: "Cold".into(),
        level: 1,
        weight: 50.0,
        lines: vec!["+40% to Cold Resistance".into()],
        effect: vec![],
        fractured: false,
        made: String::new(),
        tags: vec![],
    };
    let junk = Mod {
        id: 4,
        side: "Suffix".into(),
        group: "Junk".into(),
        level: 1,
        weight: 50.0,
        lines: vec!["+5 to Strength".into()],
        effect: vec![],
        fractured: false,
        made: String::new(),
        tags: vec![],
    };
    let combo = Combo { kind: "Belts".into(), name: "c".into(), needs: vec![("+# to maximum Life".into(), 100.0), ("resistance".into(), 70.0)] };
    let mut buyers = Buyers::new(vec![life.clone(), fire.clone()], HashMap::new(), vec![], vec![(combo, 100.0)], 10.0, 0.8);
    assert_eq!(buyers.price(&[life.clone(), fire.clone(), cold.clone()]), 100.0);
    assert_eq!(buyers.price(&[life.clone(), fire.clone(), junk.clone()]), 10.0);
    assert_eq!(buyers.price(&[fire.clone(), junk.clone()]), 0.0);
    let mut sp_bench = Bench::new(vec![cold.clone(), junk.clone()], 3, 1);
    let exalt = Step { name: "Exalted Orb".into(), cost: 1.0, kind: craft_plan::StepKind::Exalt { minimum: 0, only: None } };
    let plan = sell_plan::judge(&[exalt], &mut sp_bench, &mut buyers, &[life, fire], 4000);
    assert!((plan.net - (0.5 * 90.0 * 0.8 - 1.0)).abs() < 3.0 && plan.worse == 0.0);

    // condense craftofexile JSON
    let site = json!({
        "mgroups": {"seq": [{"id_mgroup": "1", "name_mgroup": "Base"}, {"id_mgroup": "9", "name_mgroup": "Essence"}]},
        "modifiers": {"seq": [
            {"id_modifier": "5", "id_mgroup": "1", "affix": "suffix", "name_modifier": "+# to Dexterity"},
            {"id_modifier": "6", "id_mgroup": "9", "affix": "suffix", "name_modifier": "+# to Dexterity"}
        ]},
        "basemods": {"20": ["5", "6"]},
        "tiers": {"5": {"20": [{"ilvl": "44", "weighting": "1000"}]}, "6": {"20": [{"ilvl": "44", "weighting": "1"}]}},
        "bitems": {"seq": [{"name_bitem": "Gemini Bow", "id_base": "20"}]}
    });
    let condensed = crafting::condense(&site);
    assert_eq!(condensed["bases"]["Gemini Bow"], "20");
    assert_eq!(condensed["weights"]["20"]["suffix|# to dexterity|44"], 1000.0);
}

#[test]
fn character_tools_and_trade_helpers() {
    // corruption
    let mut outcomes = HashMap::new();
    outcomes.insert("enchant".into(), vec![("a".into(), vec![6.0], 0.0, 6.0, 0), ("b".into(), vec![0.0], 0.0, 0.0, 0)]);
    outcomes.insert("socket".into(), vec![("rune".into(), vec![2.0], 0.0, 2.0, 0)]);
    outcomes.insert("without".into(), vec![("x".into(), vec![-20.0], 0.0, -20.0, 0), ("y".into(), vec![-10.0], 0.0, -10.0, 0)]);
    assert_eq!(corruption::expected(&outcomes), (0.0, 3.0, 2.0, -30.0));
    let ctext = corruption::report("N", "S", &outcomes, "", "", 0.5);
    assert!(ctext.contains("about -6.2") && ctext.contains("GGG publishes no numbers"));

    // wear::augment & listings::pob_text
    assert_eq!(wear::augment("Greater Adept Rune @ Body Armour 2").unwrap(), "Body Armour\t2\tGreater Adept Rune");
    assert_eq!(wear::augment("X @ Helmet").unwrap(), "Helmet\t1\tX");
    assert_eq!(wear::augment("X @ Weapon 1").unwrap(), "Weapon 1\t1\tX");
    assert_eq!(wear::augment("X @ Weapon 1 2").unwrap(), "Weapon 1\t2\tX");
    let listing = json!({"rarity": "Rare", "name": "N", "typeLine": "Bow", "sockets": [{}, {}], "socketedItems": [{"socket": 1, "typeLine": "Iron Rune"}]});
    assert!(listings::pob_text(&listing, true).contains("Sockets: S S\nRune: None\nRune: Iron Rune"));
    assert!(!listings::pob_text(&listing, false).contains("Rune:"));

    // instills & augments & polish
    let known = HashMap::from([("liquid envy".into(), 2.0), ("diluted liquid ire".into(), 1.0)]);
    assert_eq!(instills::cost(&["Envy".into(), "Envy".into(), "Ire".into()], &known), Some(5.0));
    assert_eq!(instills::cost(&["Envy".into(), "Fear".into()], &known), None);
    assert_eq!(
        polish::forge_costs("<a>Runeforged Adorned Coat</a> Ward: 344 Runeforging: <a>Adorned Coat</a>, <b>Verisium</b> 400 Runeforging: <a>Lost Thing</a>, Verisium 9"),
        HashMap::from([("Runeforged Adorned Coat".into(), 400)])
    );
    let aug_rows = vec![
        augments::Row { socket: 1, name: "Dear".into(), effect: "e".into(), unread: String::new(), dps: vec![0.0], ehp: 0.7, score: 0.7, broken: vec![] },
        augments::Row { socket: 1, name: "Cheap".into(), effect: "e".into(), unread: String::new(), dps: vec![0.0], ehp: 0.2, score: 0.2, broken: vec![] },
    ];
    let pmap = |r: &augments::Row| Some(if r.name == "Dear" { 667.0 } else { 6.0 });
    assert_eq!(augments::best_value(&aug_rows, pmap).unwrap().name, "Cheap");
    assert!(augments::best_value(&aug_rows[..1], pmap).is_none());

    // weak_spots
    let mut lines = vec![
        "value\tLife\t2000",
        "value\tMana\t600",
        "value\tEnergyShield\t0",
        "value\tWard\t160",
        "value\tWardRegenRecovery\t8",
        "value\tTotalEHP\t14000",
        "value\tDryEHP\t11000",
        "value\tManaPerSecondCost\t180",
        "value\tManaRegenRecovery\t60",
        "value\tEvadeChance\t80",
        "value\tLifeRegenRecovery\t100",
        "value\tLifeLeechGainRate\t0",
        "value\tAccuracyHitChance\t100",
        "value\tCritChance\t40",
        "value\tSpiritUnreserved\t0",
        "value\tPhysicalMaximumHitTaken\t3000",
        "value\tFireResist\t65",
        "value\tFireResistMax\t75",
        "value\tFireResistTotal\t75",
        "value\tFireMaximumHitTaken\t9000",
        "value\tColdResist\t75",
        "value\tColdResistMax\t75",
        "value\tColdResistTotal\t120",
        "value\tColdMaximumHitTaken\t9000",
        "value\tLightningResist\t75",
        "value\tLightningResistMax\t75",
        "value\tLightningResistTotal\t75",
        "value\tLightningMaximumHitTaken\t9000",
        "value\tChaosResist\t75",
        "value\tChaosResistMax\t75",
        "value\tChaosResistTotal\t75",
        "value\tChaosMaximumHitTaken\t9000",
        "charm\tMy Charm\tImmune to Freeze",
        "flask\tMana Flask\t0\t500\t15",
        "ward\tBarrier\t150",
        "resist\tLightning\t50\t54\t80",
        "resist\tFire\t50\t54\t5",
        "immune\tPoison",
    ];
    let ws = weak_spots::read(&lines.join("\n"));
    let said: String = weak_spots::dangers(&ws, false).into_iter().map(|(_, w, _)| w).collect::<Vec<_>>().join(" | ");
    assert!(said.contains("Fire resistance 65 of 75: 40% more fire damage"));
    assert!(said.contains("Physical hits are the weak side"));
    assert!(said.contains("No protection from bleeding") && !said.to_lowercase().contains("poison"));
    assert!(said.contains("empty after 5 s") && said.contains("21% of the EHP"));
    assert!(said.contains("Mana Flask takes 75 life") && said.contains("Barrier spends 150 of 160"));
    let waste = weak_spots::wasted(&ws).join(" | ");
    assert!(waste.contains("Lightning penetration 54") && !waste.contains("Fire penetration") && waste.contains("Cold resistance is 45 over"));
    lines.clear();

    // skills
    let sk_text = "skill\t1\t\tShot\t\t3000\t2\t0\t0\t0\t1\t0\t0\t0\t0\tVolley\nskill\t2\t\tArrow\tBeam\t1000\t2\t100\t50\t0\t5\t0\t0\t0\t0\t\nskill\t3\tMirage\tArrow\t\t900\t2\t0\t0\t0\t1\t0\t0\t0\t0\t";
    let sk = skills::read(sk_text);
    let sk_rep = skills::report(&sk, &sk, 300.0, 40.0, "");
    assert!(sk_rep.contains("use Shot: 3.0 times the damage of Arrow"));
    assert!(sk_rep.contains("not all calculated: Volley"));
    assert!(sk_rep.contains("empty after 5 s of use") && sk_rep.contains("Arrow in Mirage | no mana"));

    // changes::read & in_order
    let ch_item = changes::read("item: Rarity: Normal\nRuby Ring\n--------\nItem Level: 80 @ Ring 2", None).unwrap();
    assert_eq!(ch_item.step.1, "Ring 2");
    assert!(!ch_item.step.2.contains('@'));
    assert_eq!(changes::read("supports: Bow Shot = Fork, Volt", None).unwrap().step, ("supports".into(), "Bow Shot".into(), "Fork, Volt".into()));
    assert_eq!(changes::read("skill: Herald of Ice 12", None).unwrap().step, ("skill".into(), "Herald of Ice".into(), "12".into()));
    assert_eq!(changes::read("rune: Iron Rune @ Helmet 2", None).unwrap().step, ("augment".into(), "Helmet".into(), "2 Iron Rune".into()));
    assert_eq!(changes::read("catalyst: Esh's @ Ring 1", None).unwrap().step, ("catalyst".into(), "Ring 1".into(), "Esh's".into()));
    for bad in ["Fork", "buy: Fork", "supports: Bow Shot", "gem level: Bow Shot = high"] {
        assert!(changes::read(bad, None).is_err(), "{bad}");
    }
    let ordered: Vec<String> = changes::in_order(
        ["take: A", "off: B", "refund: C", "rune: Iron Rune @ Belt", "item: Rarity: Normal\nRuby Ring"].into_iter().map(|t| changes::read(t, None).unwrap()).collect(),
    )
    .into_iter()
    .map(|r| r.kind)
    .collect();
    assert_eq!(ordered, vec!["item", "rune", "refund", "take", "off"]);

    // report HTML escaping
    let folder = tempfile::tempdir().unwrap();
    let page_path = folder.path().join("page.html");
    report::listings_page(&page_path, "a <b>", &[("<i>", "1 chaos", &["<u>".into()], "https://x/?\"")]).unwrap();
    let html = fs::read_to_string(&page_path).unwrap();
    assert!(!html.contains("<i>") && !html.contains("<u>") && html.contains("&lt;b&gt;"));

    // finish::pick & nearly
    let r = |score: f64, total: f64, broken: &[&str]| finish::ComparedRow {
        score,
        total,
        broken: broken.iter().map(|s| (*s).to_owned()).collect(),
        ..finish::ComparedRow::default()
    };
    let rows = vec![r(5.0, 50.0, &[]), r(4.0, 60.0, &[]), r(3.0, 70.0, &[]), r(2.0, 80.0, &[]), r(20.0, 900.0, &[]), r(30.0, 2000.0, &[]), r(40.0, 10.0, &["x"])];
    assert_eq!(finish::pick(&rows, 1000.0, 4).iter().map(|x| x.score).collect::<Vec<_>>(), vec![5.0, 4.0, 3.0, 20.0]);
    assert!(finish::pick(&[r(0.4, 5.0, &[])], 1000.0, 4).is_empty());
    assert_eq!(finish::nearly(&rows, 1000.0, 2).iter().map(|x| x.score).collect::<Vec<_>>(), vec![40.0]);
}

/// Path of Building that answers what the scripts of the final form would.
struct FinishEngine {
    asked: Vec<String>,
}

impl exilekit::pob_engine::Runner for FinishEngine {
    fn run(&mut self, script: &str, _: &[u8], args: &std::collections::BTreeMap<String, String>) -> Result<String, String> {
        self.asked.push(script.to_owned());
        let texts = fs::read_to_string(&args["items"]).unwrap();
        match script {
            "finish.lua" => {
                assert!(fs::read_to_string(&args["prices"]).unwrap().contains("greater body rune\t1.0000"));
                let worn = "final\t0\t2.00\t20% quality\tWORN\x1f+1".to_owned();
                let rest = texts.split('\x1e').enumerate().map(|(n, text)| {
                    let price = if text.contains("Cheap") { "5.00\tGreater Body Rune; Greater Body Rune" } else { "0.00\t" };
                    format!("final\t{}\t{price}\tFINAL {}", n + 1, if text.contains("Cheap") { "cheap" } else { "dear" })
                });
                Ok(std::iter::once(worn).chain(rest).collect::<Vec<_>>().join("\n"))
            }
            // dps, ehp: the cheap item wins once both are finished, though the dear one is better as it is sold
            "upgrades.lua" => {
                let line = |n: usize, dps: u32| format!("row\t{n}\tHelmet\t{dps}\t1000\t75\t75\t75");
                let of = |text: &str| {
                    if text.contains("WORN") {
                        110
                    } else if text.contains("cheap") {
                        130
                    } else {
                        121
                    }
                };
                let mut lines = vec!["worn\tHelmet\tOld Hat\tOld".to_owned(), line(0, 100)];
                lines.extend(texts.split('\x1e').enumerate().map(|(n, text)| line(n + 1, of(text))));
                Ok(lines.join("\n"))
            }
            other => panic!("{other}"),
        }
    }
}

#[test]
fn offers_are_compared_in_their_final_form() {
    let home = tempfile::tempdir().unwrap();
    let mut settings = exilekit::config::Settings::of(home.path()).unwrap();
    (settings.skills, settings.ehp_weight) = (vec!["Bow".into()], 0.5);
    let number = |dps: f64| exilekit::measure::Numbers { dps: vec![dps], ehp: 1000.0, fire: 75.0, cold: 75.0, lightning: 75.0, ..Default::default() };
    let slot = || "Helmet".to_owned();
    let results =
        std::collections::HashMap::from([((0, slot()), number(100.0)), ((1, slot()), number(120.0)), ((2, slot()), number(105.0)), ((3, slot()), number(300.0))]);
    let item = |name: &str| json!({"item": {"name": name, "typeLine": "Hood", "rarity": "Rare", "ilvl": 80}});
    let owners = vec![(item("Dear"), 200.0, String::new()), (item("Cheap"), 10.0, String::new()), (item("With runes"), 1.0, "runes".to_owned())];
    assert_eq!(finish::promising(&results, &owners, "Helmet", 10, 0.5), vec![1, 2], "one with other runes is the same item again");
    assert_eq!(finish::promising(&results, &owners, "Helmet", 1, 0.5), vec![1]);

    let known = std::collections::HashMap::from([("greater body rune".to_owned(), 1.0)]);
    let mut engine = FinishEngine { asked: vec![] };
    let (mine, rows) = finish::compare(&mut engine, b"", "Helmet", &results, &owners, &known, 500.0, &Default::default(), &settings).unwrap().unwrap();
    assert_eq!(engine.asked, ["finish.lua", "upgrades.lua"]);
    assert!((mine.score - 10.0).abs() < 1e-9 && mine.text == "WORN\n+1" && mine.done == ["20% quality"]);
    assert_eq!(rows.iter().map(|row| row.entry["item"]["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Cheap", "Dear"]);
    let cheap = &rows[0];
    assert!((cheap.score - (130.0 / 110.0 - 1.0) * 100.0).abs() < 1e-9, "against the finished worn item: {}", cheap.score);
    assert!((cheap.plain - 5.0).abs() < 1e-9 && cheap.total == 15.0 && cheap.done.len() == 2);
}
