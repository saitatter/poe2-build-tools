# crafting

| Module | MCP tool | What it does |
|---|---|---|
| `crafting.py` | `craft_odds` | reads a Normal, Magic or Rare item, what each modifier is worth, what can roll and the odds with Chaos Orbs |
| `craft_plan.py` | | searches plans that combine orbs (Fracturing too), omens, essences, bones, catalysts and reforging |
| `sell_plan.py` | `sell_plan` | the same steps judged by the market: sell now, or improve first |
| `worn.py` | in `what_next` | what one bone or the Reforging Bench would do to each worn item |
| `corruption.py` | `corrupt_value` | what a Vaal Orb can add or take away |

Spawn weights come from craftofexile.com and are community estimates, so the odds are rough. Resistances count for EHP only up to 75%, however many modifiers give them (`Shield`).
