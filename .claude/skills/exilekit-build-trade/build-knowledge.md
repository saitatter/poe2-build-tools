# Build making notes (read before searching for gear)

Game knowledge ages with patches: check the date and re-read the guide page before relying on it.

## Method
1. Read the guide page, not only the `.build` files: it says WHY a base or stat is wanted.
2. Compare the passive tree with the guide's: passives still to come change what gear is worth.
   PoB only values what is allocated now, so judge each purchase for both today and the planned tree.
3. Order: resistances 75, attributes and spirit, mana sustain, damage, then defences.
4. Check the whole set together after any swap.

## This build: Lightning Arrow Deadeye (Maxroll, Conquerors of Wraeclast, read 2026-12-26)
Source: https://maxroll.gg/poe2/build-guides/lightning-arrow-deadeye and the planner's notes.
- Damage: the bow first; then +levels of projectile gems, flat damage (bow, quiver, jewellery, gloves),
  attack speed, extra arrow, projectile speed, "gain % damage as extra". The current version is non-crit.
- Defence: evasion (with deflection) is the main avoidance; resistances capped.
- Hybrid evasion + energy shield bases are for Ghost Dance: it restores energy shield based on evasion
  when you are hit. Without Ghost Dance and real energy shield on gear, ES does little.
- Subterfuge Mask passive: +1 evasion per 1 item energy shield on the helmet -> helmet with the most ES.
- Beastial Skin passive: 100% more evasion from the body armour -> high-evasion body (e.g. Corsair Coat).
- Attributes: gem requirements, then item bases, then Int (and Dex) for Hand of Wisdom and Action.
- Mana is a known problem: Sapphire jewel with mana on kill, mana per enemy on quiver/bow, leech, flask.
- Socket the bow with a Storm Rune for damage.
- Not covered by the pages read: Chaos Inoculation timing.
- Base requirements (PoB data, 2026-12-26): Treerunner Shoes need 44 Int / 44 Dex; Kamasan Tiara needs 107 Int
  (level 75); Corsair Coat needs 121 Dex (level 80). Check requirements before searching a guide base: the
  search filters by the character's attributes and returns nothing.

## Passives, checked 2026-12-26 on a level 81 character
- So ES helmets pay off once Subterfuge Mask is taken, and hybrid armour once Ghost Dance (30 spirit) runs too.
- Measured with `passive_value`, enemy shocked and chilled. By gain per point: Flow State (2 points, +5.9% DPS), Enhanced
  Reflexes (1, +4.3% EHP), Beastial Skin (3, +12.6% EHP), Inspiring Ally (5, +6% DPS), Subterfuge Mask (4).
  PoB shows zero for pierce, ailment chance and conditional nodes: set conditions before calling a node weak.

## Crafting (read 2026-12-26)
- Emerald jewel: Transmutation -> Augmentation -> Regal -> Exalted, restart on a new base if the first two rolls
  are useless. Max 2 prefixes + 2 suffixes. Source: https://rankedboost.com/path-of-exile-2/crafting/jewel-crafting/
- PoB ModJewel data: "Damage with Bows" (9-12%), "Projectile Damage" (8-12%) are prefixes; Attack Speed (2-4%) and
  Critical Damage Bonus (12-18%) suffixes; "Attack Speed with Bows" has spawn weight 0.
- Measured: a good jewel is +5-7% DPS. A much better bow could be +30% but needs Perfect orbs.

## Trials: ascendancy points 7 and 8 (read 2026-12-26)
- Trial of the Sekhemas: Djinn Barya, level 75+, four floors and the final boss.
- Trial of Chaos: Inscribed Ultimatum with 10 trials, all three fragments (Cowardly, Deadly and Victorious Fate),
  then the pinnacle boss behind the locked doors. One Ultimatum is not enough. Listings carry one of the three fate
  names; that it is the fragment they give is a guess, check the tooltip.
- The sources disagree on the Ultimatum's level: https://maxroll.gg/poe2/getting-started/trials-of-ascendancy says
  75+ in one place and 65+ in another, https://www.minmaxdb.com/poe-2/3rd-4th-ascension/ says 65+.
- Find keys with `search_item` (name "Inscribed Ultimatum" or "Djinn Barya", min_ilvl 75).

## Mirage Deadeye and Electrocuting Arrow (read 2026-12-27)
- Mirage Deadeye is a meta gem: the mirage uses the attack socketed in it, so supports that need a hit do nothing until an attack is in it.
- Guides socket Lightning Arrow (https://maxroll.gg/poe2/build-guides/lightning-arrow-deadeye, an older 0.5 page, and builds on mobalytics.gg);
  Electrocuting Arrow keeps its own slot for bosses. No source says whether the mirage's Electrocuting Arrow places rods.
- Several skills can be socketed, but how the mirage chooses between them was not found: do not promise that it alternates.
- PoB counts Electrocuting Arrow's extra lightning all the time, for every skill, although it needs the rod on the target. Its quality is
  worth about +6% there, with the same limit.
- Lightning Rod's quality (more bursts) counts as nothing in PoB: judge the text.
- Bow Shot (from the bow) and Mirage Deadeye (ascendancy) take no Jeweller's Orb: "Item and Ascendancy Skill socket number only
  increases with item or player level" (game message, 2026-12-27). Use the orb on a skill gem. They can have up to 5 as well (the user in the game, 2026-12-30); the import shows
  only filled ones.
- The Thaumic Draw: with Archmage on, every attack costs mana too (6.3% of the maximum at level 18, before supports), also Bow Shot, and Mana
  Tempest then works on Bow Shot. Archmage reserves 100 Spirit: say which buffs have to go for it.
