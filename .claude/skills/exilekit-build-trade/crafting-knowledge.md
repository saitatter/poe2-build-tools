# Crafting reference (PoE2 1.0 / 1.0.1, gathered 2026-12-27)

Patch changes come from the official notes (read in Chrome 2026-12-27); orb, omen and bone rules mostly from
third-party guides, because the notes list only what changed. Check the in-game item text before spending something expensive, and add the date and source of every correction.

## Where the data lives

| Need | Source |
|---|---|
| Modifiers, tiers, item level, bases that can roll them | PoB `Data/ModItem.lua`, `ModJewel.lua`, `ModFlask.lua`, `ModCharm.lua`, `Bases/` |
| Essence results per slot (82 entries) | PoB `Data/Essence.lua` |
| Desecrated, corrupted, rune modifiers | PoB `Data/ModVeiled.lua`, `ModCorrupted.lua`, `ModRunes.lua` |
| Spawn weights (estimates) | `https://hiddenstat.gg/poe2/modifiers/<slug>` (bows, quivers, rings, amulets, belts, body-armour[/int], helmets, gloves, boots, jewels/<colour>) |
| Spawn weights used by `craft_odds` | `https://www.craftofexile.com/json/poe2/main/poec_data.json` (undocumented file of the site, kept 24 h in `data/`); no official API found. Prefixes of bows match hiddenstat exactly, some suffixes differ (2026-12-27) |
| Prices | `prices` (poe.ninja), trade site |

PoB is at `%APPDATA%\Path of Building Community (PoE2)`. Its `weightVal` is only 0/1 (can or cannot roll), not a
chance. Weights are not in the game files; hiddenstat's are community estimates made on patch 0.4 by recombining
items and can no longer be measured again. Present any odds computed from them as rough.

## Item limits
- Normal 0 modifiers; Magic 1 prefix + 1 suffix; Rare 3 prefixes + 3 suffixes (rare jewels 4 in total).
- Corrupted items cannot be crafted on further. Quality: default maximum 20%, hard cap 50%.

## Orbs
| Orb | Effect | Greater / Perfect: minimum modifier level |
|---|---|---|
| Transmutation | Normal -> Magic, 1 modifier | 44 / 70 |
| Augmentation | adds 1 modifier to Magic | 44 / 70 |
| Regal | Magic -> Rare, adds 1 | 35 / 50 |
| Exalted | adds 1 to Rare | 35 / 50 |
| Chaos | removes 1 random, adds 1 (Rare) | 35 / 50 |
| Alchemy | Rare with 4 modifiers (sources disagree: Normal only, or Normal or Magic) | - |
| Annulment | removes 1 random | - |
| Divine | rerolls values | - |
| Chance | Normal becomes Unique or is destroyed | - |
| Vaal | corrupts: nothing, 1-3 modifiers replaced, an enchantment, or a socket; see below | - |
| Artificer's | adds an augment socket (martial weapon, wand, staff, armour) | - |
| Fracturing | locks 1 random modifier; needs 4+ fracturable ones (desecrated do not count; wording of 1.0.0b, metabot.gg, 2026-12-28) | - |

Fractured modifiers survive Chaos, Annulment, Perfect Essences and Divine. Odds of fracturing the wanted one: 1/4,
1/5, 1/6 with 4, 5, 6 modifiers.

Vaal Orb: about 25% for each of the four outcomes, according to one guide (https://www.switchbladegaming.com/path-of-exile-2/vaal-orb-outcomes/,
dated 2026-08-25 for patch 0.5.4, read 2026-12-27). GGG publishes no odds and nothing newer was found. `corrupt_value` measures the outcomes.

## Essences
- Lesser, normal, Greater: Magic -> Rare with a guaranteed modifier.
- Perfect and Corrupted: on a Rare, remove 1 random modifier and add the guaranteed one.
- Essence of the Breach: +20% maximum quality as a fractured modifier (blocks further fracturing and reforging).
- 1.0.1 added Essence of the Sanguar and Bloodbound Essence (effects not read).

## Omens (activate in the inventory; used up by the next matching action; stack 10)
| Omen | With | Effect |
|---|---|---|
| Sinistral / Dextral Exaltation | Exalted | prefix only / suffix only |
| Greater Exaltation | Exalted | adds 2 modifiers; works together with a side omen |
| Catalysing Exaltation | Exalted | consumes catalyst quality to favour that modifier type |
| Sinistral / Dextral Coronation | Regal | reported as no longer obtainable (one guide still lists them) |
| Sinistral / Dextral Erasure | Chaos | removes only a prefix / suffix |
| Whittling | Chaos | removes the lowest-level modifier |
| Sinistral / Dextral Annulment | Annulment | removes only a prefix / suffix |
| Light | Annulment | removes only the desecrated modifier |
| Sinistral / Dextral Crystallisation | Perfect or Corrupted Essence, Alloys | removes only a prefix / suffix |
| Sinistral / Dextral Necromancy | bone | adds only a prefix / suffix |
| Sovereign / Liege / Blackblooded | bone, weapon or jewellery | guarantees an Ulaman / Amanamu / Kurgal modifier |
| Putrefaction | bone | replaces everything with up to 6 desecrated modifiers and corrupts |
| Abyssal Echoes | Well of Souls | reroll the 3 options once |
| Blessed | Divine | rerolls implicits only |
| Sanctification | Divine | sanctifies a Rare |
| Chance / Ancients | Chance | item survives / becomes a random Unique of its class |

Most come from Ritual; the Abyss ones need area level 65+. Reported as no longer obtainable: Corruption,
Homogenising (Exaltation, Coronation), Greater Annulment, the Alchemy side omens, Recombination.

The planner (`crates/exilekit/src/crafting/plan.rs`) uses every omen above except the Divine and Chance ones and Putrefaction (it replaces the whole item).
Catalysing Exaltation: 20% quality is taken as five times the weight of the favoured modifiers (poe2wiki.net as quoted by a web search,
2026-12-28; the page itself was not read, and the game gives no number). With Greater Exaltation it assumes that the minimum level
of a Greater or Perfect Exalted Orb applies to both modifiers; players discussed it without an official answer
(pathofexile.com/forum/view-thread/3851632, 2025, read 2026-12-27).

## Desecration
- A bone adds one hidden modifier to a Rare with room; at the Well of Souls pick 1 of 3.
- Jawbone: weapon, quiver. Rib: armour. Collarbone: amulet, ring, belt. Preserved Cranium: jewel.
- Gnawed: item level 64 at most. Preserved: no limit. Ancient: modifier level 40+.
- On a full item the bone removes a random modifier (poe2wiki, via search, 2026-12-27); with a Necromancy omen one of that side
  (one player report on Steam, not official).
- The three options hold 1, 2 or 3 desecrated-only modifiers in 80%, 15%, 5% of the cases (used by the emulator of
  craftofexile.com), the others are ordinary ones. An item holds one desecrated modifier and, as `craft_odds` assumes, one essence modifier.
- Bows and spears, suffix attack speed: Ulaman 8-13% (+8-13% with a Companion present), Amanamu 12-18%. Cheap way to it:
  Preserved Jawbone + Omen of the Sovereign or Liege.
- Desecrated modifiers cannot be fractured. Fracture first, desecrate near the end.

## Reforging (Conquerors of Wraeclast; the bench is now called the Forgemaster's Bench)
- A Forgemark material replaces one chosen modifier with a mark; the Reforging Bench turns each mark into a random
  fractured modifier of the same side. One reforge per item, so mark every line first. Not with a fractured item.
- Crimson Iron: weapon, quiver. Scarlet Hide: armour, belt. Vermilion Gold: amulet, ring. Raw Bloodstone: jewel.
  Greater (Sanguine Iron, Incurable Hide, Auric Gold): level 35+. Perfect (Sovereign Iron, Undying Hide, Eternal
  Gold): level 50+. If no tier of a modifier type reaches that level, its highest tier can still roll. Crimson Iron has
  Maximum Item Level 64 (in-game tooltip, 2026-12-27; poe2db does not show it). Expect the same on Scarlet Hide and
  Vermilion Gold; the limits of Greater and Perfect materials are not checked, so read the tooltip first.
- Sanguar Resin / Thread / Oil raise a fractured modifier one tier, on items of item level 35 or lower.
- Bloodvials (Komaki: weapon; Eldra: armour; Rithva: amulet, ring; Sevira: amulet, belt): replace a suffix with a
  Bloodforged modifier (level 65, use an item level 65+ base). Chance of a specific one: bow 1/4, ring 1/5,
  amulet 1/9, belt 1/8, gloves 1/4, boots 1/3, helmet 1/3, body armour 1/5 to 1/7. Which suffix goes is not known: `craft_odds` takes it as random.

## Runeforging (Verisium Anvil; from guides, 2026-12-28: playerecho.com, conquestcapped.com, cfnboost.com)
- Swaps the base for one with Runic Ward and keeps modifiers and sockets. Paid in Verisium; the cost depends on the base only
  (20 for the first bases, 400 at level 73; poe2db.tw/us/Verisium, read by `polish` once a week). Verisium has no price on poe.ninja.
- Runeforged: ordinary items. Runemastered: uniques. Bases above level 55 trade some armour, evasion or energy shield for the Ward.
- `polish` measures it. PoB counts the Ward in EHP; it can lose to passives that build on evasion, so look at `what_next` too.

## Timeless jewels (PoB data 0.28.1)
- Heroic Tragedy: every notable in a Very Large radius becomes one of 37. Undying Hate: one of 30, most of them per Tribute, and small passives give Tribute.
- Which passive a seed gives is not in PoB (its code waits for the data) and not on poe2db. `timeless_value` uses the average of all outcomes.

## Affinities (PoB data 0.28.1)
- "Grants ... Affinity" gives bonus 1, 2, 3... for 1, 2, 3... worn items with a modifier of its tag. The unique jewel Pale Sovereign's Demand has them.

## Catalysts (rings and amulets; refined ones for jewels; replace other quality)
PoB order, name = favoured tag: Flesh = life, Neural = mana, Carapace = defence, Uul-Netol's = physical,
Xoph's = fire, Tul's = cold, Esh's = lightning, Chayula's = chaos, Reaver = attack, Sibilant = caster,
Skittering = speed, Adaptive = attribute, Necrotic = minion.

## Quality currency
Whetstone: martial weapon. Etcher: wand, staff, sceptre. Scrap: armour. Bauble: flask. Vaal Infusers: up to 10%
over the maximum, may corrupt.

## Official 1.0.0 changes that matter for crafting
- Quality hard cap 50% (was 40%). Fracturing Orb needs 4+ fracturable modifiers. Desecrated cannot be fractured.
- Essence of the Breach adds its quality as a fractured modifier. Fluxes now change only one modifier.
- Chaotic Ritual omens removed. Abyss omens scale with quantity but have a lower base chance.
- Weapons: 18 new suffixes; two-hand added physical and elemental damage about 9% lower. Many base attack speeds changed.
- Gloves can roll critical hit chance, no longer critical damage bonus.
- Body armour maximum life tier 1 is 225-250 (was 200-214).
- Quivers: no added fire, cold or lightning damage; projectile speed tier 1 36-40%, bow skill damage tier 1 41-45%.
- Belts: new prefix, flask charges per second (top tier 0.56-0.62); implicit gives 1-2 charm slots. Maximum 6 slots.
- Rings: elemental and chaos damage tier 1 35-40%. Cast speed on jewellery tier 1 21-24%.
- Jewels: smaller value ranges; no critical hit chance, bleed, blind, daze or incision modifiers; no weapon-specific
  critical damage.
- Runes (martial / armour): Body leeches 5-8% / +30-90 life; Mind leeches 5-8% mana. Wand and staff runes buffed.
  Rune of Liberation: +1 charm slot in a weapon.

## Official 1.0.1 changes
- Ring fire, cold, lightning and chaos damage: tiers 12-14, 15-18, 19-23, 24-28%, and about 50% more common.
  Amulet spell damage raised. A Divine Orb applies new values to old items.
- Cast speed on rings and amulets 25% more common; life regeneration on them 20% rarer.
- New bases: Enriched Crimson Amulet, Enriched Bloodstone Amulet. New: Essence of the Sanguar, Bloodbound Essence
  (effects not listed). Bloodvial of Eldra got shield, focus and buckler modifiers.
- Level 54 body armours need about 8% fewer attributes. Armaments of Evil (atlas) can give desecrated modifiers on
  tier 5 Abyssal rares.

## Not known yet
Real spawn weights, Vaal outcome odds, essence recipes at the bench (one source only), effects of the Sanguar
essences, per-class socket limits.

## Sources (read 2026-12-27)
- poe2crafting.com/guides: greater-perfect-orbs, fracturing-orb, reforging-bench-forgemarks, desecration-abyssal-bones,
  1-0-crafting-changes (11-18 Dec 2026)
- metabot.gg/en/path-of-exile-2/guides/crafting-guide (11 Dec 2026)
- pathofexile2guide.com/crafting-guide (14 Dec 2026); pathofexile2wiki.wiki/guide/poe2-crafting (22 Dec 2026)
- cfnboost.com omens guide (24 Dec 2026); mgn.gg/poe2/omens-and-essences-list
- poe2db.tw/us/Vaal_Orb, /us/Quality; hiddenstat.gg/poe2/mod-weights
- Official: pathofexile2.com/community/post/683 (1.0.0), /community/post/24252 (1.0.1)
