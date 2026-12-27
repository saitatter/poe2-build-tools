// Paste/run in a logged-in https://www.pathofexile.com/trade2 tab. Read-only: searches and lists, never buys.
const LEAGUE = 'Conquerors%20of%20Wraeclast';
const ID = {
  life: 'explicit.stat_3299347043', spirit: 'explicit.stat_3981240776',
  projLevels: 'explicit.stat_1202301673', moveSpeed: 'explicit.stat_2250533757',
  physAttacks: 'explicit.stat_3032590688', fireAttacks: 'explicit.stat_1573130764',
  manaOnKill: 'explicit.stat_1368271171', dex: 'explicit.stat_3261801346',
  extraArrow: 'explicit.stat_2463230181',
  res: 'pseudo.pseudo_total_elemental_resistance', fire: 'pseudo.pseudo_total_fire_resistance',
  cold: 'pseudo.pseudo_total_cold_resistance', light: 'pseudo.pseudo_total_lightning_resistance',
};

// search('armour.boots', [[ID.life, 100], [ID.light, 30]], {reqs: {lvl: {max: 65}, dex: {max: 140}}})
// Leave str/dex/int limits out for rings, amulets, belts and quivers (they return nothing otherwise).
async function search(category, stats, { reqs = {}, equip, term, show = 4 } = {}) {
  const query = {
    status: { option: 'securable' }, ...(term ? { term } : {}),
    stats: [{ type: 'and', filters: stats.map(([id, min]) => ({ id, value: { min } })) }],
    filters: {
      ...(category ? { type_filters: { filters: { category: { option: category }, rarity: { option: 'nonunique' } } } } : {}),
      req_filters: { filters: reqs },
      ...(equip ? { equipment_filters: { filters: equip } } : {}),
    },
  };
  const res = await fetch(`/api/trade2/search/poe2/${LEAGUE}`, {
    method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ query, sort: { price: 'asc' } }),
  });
  const json = await res.json();
  if (!json.result) return [`ERR ${res.status} ${JSON.stringify(json).slice(0, 200)}`];
  const out = [`total ${json.total}`, `https://www.pathofexile.com/trade2/search/poe2/${LEAGUE}/${json.id}`];
  if (!json.result.length) return out;
  const found = await fetch(`/api/trade2/fetch/${json.result.slice(0, show).join(',')}?query=${json.id}&realm=poe2`).then(r => r.json());
  const text = m => (typeof m === 'string' ? m : m.description || '').replace(/\[([^\]|]*\|)?([^\]]*)\]/g, '$2');
  for (const { item: i, listing } of found.result) {
    const mods = [...(i.runeMods || []), ...(i.implicitMods || []), ...(i.fracturedMods || []), ...(i.explicitMods || []), ...(i.desecratedMods || [])];
    out.push(`${listing.price?.amount} ${listing.price?.currency} | ${i.name} ${i.typeLine} | ${mods.map(text).join('; ')} | dps ${i.extended?.dps || ''} ev ${i.extended?.ev || ''}`);
  }
  return out;
}
