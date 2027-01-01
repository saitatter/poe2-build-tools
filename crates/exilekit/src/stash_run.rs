// SPDX-License-Identifier: AGPL-3.0-only
//! Prices stash tabs and imports the public ones: for the app, an agent and the command line.
//! What a job does is on the board (stash_jobs::Board), where every program can follow and stop it.
use crate::{
    items::read_items,
    public_tabs,
    stash_jobs::{self, Board, Progress},
    stash_tab::{self, StashItem},
    store,
    trade::{self, Error, Market},
    triage::{self, TriageOptions},
};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};

const BEAT: Duration = Duration::from_secs(1);

/// The items of Tab 1. The other tabs are in the folder beside it.
pub fn open_file(data: &Path) -> PathBuf {
    data.join("stash_open.txt")
}

/// The prices of Tab 1.
pub fn details_file(data: &Path) -> PathBuf {
    data.join("triage_items")
}

pub fn board_file(data: &Path) -> PathBuf {
    data.join("stash_job")
}

pub fn waiting(items: &[StashItem]) -> usize {
    items.iter().filter(|i| !i.state.is_empty() && i.state != "done").count()
}

/// The names of the tabs to price: those given, else every one with something not priced yet.
pub fn to_price(base: &Path, first_details: &Path, names: &[String]) -> Result<Vec<String>, String> {
    let found = stash_jobs::tabs(base);
    let found_map: std::collections::HashMap<_, _> = found.iter().map(|(n, f)| (n.as_str(), f)).collect();
    for name in names {
        if !found_map.contains_key(name.as_str()) {
            let all: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
            return Err(format!("no tab \"{name}\"; there are: {}", all.join(", ")));
        }
    }
    let mut chosen = vec![];
    for (name, (path, prices)) in &found {
        if !names.is_empty() && !names.contains(name) {
            continue;
        }
        let items = stash_tab::load(path, prices.as_deref().unwrap_or(first_details)).map(|r| r.0).unwrap_or_default();
        if !items.is_empty() && (!names.is_empty() || waiting(&items) > 0) {
            chosen.push(name.clone());
        }
    }
    if chosen.is_empty() {
        return Err(if names.is_empty() {
            "nothing to price: every item has been priced; name a tab to price it again".into()
        } else {
            "nothing to price: the tab is empty".into()
        });
    }
    Ok(chosen)
}

/// {tab: how many of its items were never priced}, of the public tabs or of all.
pub fn new_items(base: &Path, first_details: &Path, public_only: bool) -> BTreeMap<String, usize> {
    let mut count = BTreeMap::new();
    for (name, (path, prices)) in stash_jobs::tabs(base) {
        if public_only && !name.starts_with("public ") {
            continue;
        }
        let items = stash_tab::load(&path, prices.as_deref().unwrap_or(first_details)).map(|r| r.0).unwrap_or_default();
        let n = items.iter().filter(|i| matches!(i.state.as_str(), "waiting" | "working")).count();
        if n > 0 {
            count.insert(name, n);
        }
    }
    count
}

#[derive(Debug, Clone, PartialEq)]
pub enum Work {
    /// keep_away: tabs that the user took away are not brought back.
    Import { account: String, keep_away: bool },
    /// Without names: every tab with something that has no price yet. Several are priced together, the most promising items of all first.
    Price { tabs: Vec<String>, only_new: bool },
}

/// One at a time, whichever program started it.
pub struct Job {
    pub kind: &'static str,
    /// The tabs it works on.
    pub steps: Vec<String>,
    /// Set to end it; it then ends within a second or with the answer it waits for.
    pub stop: Arc<AtomicBool>,
    data: PathBuf,
    work: Work,
    board: Board,
}

impl Job {
    /// Puts it on the board. An error when something runs already or there is nothing to do.
    pub fn start(data: &Path, work: Work, by: &str, now: f64) -> Result<Job, String> {
        let (kind, steps) = match &work {
            Work::Import { account, .. } if account.is_empty() => return Err("no account name is set: press Import public tabs or Settings in the app once".into()),
            Work::Import { .. } => ("import", vec!["public tabs".to_owned()]),
            Work::Price { tabs, .. } => ("price", to_price(&open_file(data), &details_file(data), tabs)?),
        };
        let path = board_file(data);
        let board = store::transaction(&path, || {
            Ok(match stash_jobs::running(&path, now) {
                Some(other) => Err(format!("{} already: {}", other["by"].as_str().unwrap_or("something runs"), stash_jobs::board_words(&other))),
                None => Ok(Board::start(&path, by, kind, &steps, None, now)?),
            })
        })
        .map_err(|error| error.to_string())??;
        Ok(Job { kind, steps, stop: Arc::default(), data: data.into(), work, board })
    }

    /// Does the work and says how it ended. open: makes the market. get: downloads a picture. tell: is told (done, total, words) every second.
    pub fn run(
        self,
        open: impl FnOnce() -> trade::Result<Market>,
        get: &dyn Fn(&str) -> Option<Vec<u8>>,
        tell: &(dyn Fn(usize, usize, String) + Sync),
    ) -> Result<String, String> {
        let Job { kind, steps, stop, data, work, mut board } = self;
        let progress = Arc::new(Mutex::new(Progress::new(store::now())));
        let (over, ended) = mpsc::channel::<()>();
        let result = thread::scope(|scope| {
            let (board, progress_now, stop_now) = (&mut board, progress.clone(), stop.clone());
            scope.spawn(move || {
                loop {
                    let now = store::now();
                    let (done, total, words) = {
                        let progress = progress_now.lock().unwrap();
                        (progress.done, progress.total, progress.words(now))
                    };
                    board.post(now, Some(Map::from_iter([("done".into(), json!(done)), ("total".into(), json!(total)), ("words".into(), json!(words))])));
                    if board.asked_to_stop() {
                        stop_now.store(true, Ordering::Release);
                    }
                    tell(done, total, words);
                    if ended.recv_timeout(BEAT) != Err(RecvTimeoutError::Timeout) {
                        break;
                    }
                }
            });
            // whoever follows the board has to learn that it ended, also after a crash
            let result = catch_unwind(AssertUnwindSafe(|| {
                let mut market = open()?;
                market.site.stop = Some(stop.clone());
                let waits = progress.clone();
                market.site.on_wait = Some(Box::new(move |seconds| {
                    if seconds > 3.0 {
                        waits.lock().unwrap().until = store::now() + seconds;
                    }
                }));
                match &work {
                    Work::Import { account, keep_away } => import(&mut market, &data, account, *keep_away, get, &progress),
                    Work::Price { only_new, .. } => price(&mut market, &data, &steps, *only_new, &progress),
                }
            }));
            drop(over);
            result
        });
        let said = match result {
            Ok(Ok(said)) => Ok(said),
            Ok(Err(Error::Stopped)) => Err("stopped; what was done is kept".to_owned()),
            Ok(Err(error)) => Err(format!("{} failed: {error}", if kind == "price" { "pricing" } else { "the import" })),
            Err(_) => Err(format!("{} crashed; what was done is kept", if kind == "price" { "pricing" } else { "the import" })),
        };
        let (Ok(says) | Err(says)) = &said;
        board.end(said.is_err(), says, store::now());
        said
    }
}

fn import(market: &mut Market, data: &Path, account: &str, keep_away: bool, get: &dyn Fn(&str) -> Option<Vec<u8>>, progress: &Mutex<Progress>) -> trade::Result<String> {
    let base = open_file(data);
    let known = public_tabs::bases(&market.pob);
    let seen_file = data.join("listings_seen");
    let mut seen: public_tabs::Seen = serde_json::from_value(store::load(&seen_file)?).unwrap_or_default();
    let before = seen.clone();
    let away = if keep_away { stash_jobs::removed_tabs(&base) } else { Default::default() };
    let wanted = |found: &[Value]| -> Vec<Value> { found.iter().filter(|entry| !away.contains(&public_tabs::tab_name(entry))).cloned().collect() };
    let mut take = |event: Value| progress.lock().unwrap().take(&event, store::now());
    let read = public_tabs::listings(
        market,
        account,
        &mut seen,
        &mut |step| {
            take(match step {
                public_tabs::Step::Limit { wait } => json!({"phase": "limit", "wait": wait}),
                public_tabs::Step::Listing { done, total } => json!({"phase": "listing", "done": done, "total": total}),
                public_tabs::Step::Public { done, total } => json!({"phase": "public", "done": done, "total": total}),
            });
        },
        // what is read is shown at once and kept when the import is stopped; a page that cannot be written now is written at the end
        &mut |market, page| drop(public_tabs::save(market, &base, &wanted(page), &known, get, &mut |_| {}, true)),
    );
    store::save(&seen_file, &json!(seen))?; // also after a stop: the next import reads the rest first
    let (entries, total) = read?;
    let repriced = before.iter().filter(|(id, old)| seen.get(*id).is_some_and(|new| new.1 != old.1)).count();
    // only a complete answer can say what is gone
    let complete = !entries.is_empty() && entries.len() >= total;
    let (left, missing) = if complete { public_tabs::changes(&base, &entries, &known, market.site.clock.now())? } else { (vec![], vec![]) };
    let tabs = public_tabs::save(market, &base, &wanted(&entries), &known, get, &mut take, false)?;
    stash_jobs::imported(&base, market.site.clock.now())?;
    let left: Vec<String> = left.into_iter().map(|entry| entry.title).collect();
    Ok(stash_jobs::imported_words(&json!({"tabs": tabs, "got": entries.len(), "total": total, "left": left, "missing": missing, "repriced": repriced})))
}

fn price(market: &mut Market, data: &Path, steps: &[String], only_new: bool, progress: &Mutex<Progress>) -> trade::Result<String> {
    let have = stash_jobs::tabs_map(&open_file(data));
    let places: Vec<(&String, PathBuf, PathBuf)> =
        steps.iter().filter_map(|name| have.get(name).map(|(path, prices)| (name, path.clone(), prices.clone().unwrap_or_else(|| details_file(data))))).collect();
    let (mut texts, mut files) = (vec![], vec![]);
    for (_, path, prices) in &places {
        let found = read_items(path).map_err(|error| Error::Store(error.to_string()))?;
        files.resize(files.len() + found.len(), prices.clone());
        texts.extend(found);
    }
    let options = stash_jobs::options(data);
    let mut take = |event: Value| progress.lock().unwrap().take(&event, store::now());
    let asked = TriageOptions {
        min_sell: options.min_sell,
        reuse: options.reuse_history,
        details_files: Some(files),
        only_new,
        progress: Some(&mut take),
        ..TriageOptions::default()
    };
    triage::triage(&texts, market, asked)?;
    let mut said = vec![];
    for (name, path, prices) in &places {
        let items = stash_tab::load(path, prices).map(|loaded| loaded.0).unwrap_or_default();
        stash_jobs::snapshot(&data.join("wealth"), name, stash_tab::selling(&items), store::now())?;
        let left = waiting(&items);
        said.push(format!("{name}: {} items priced{}", items.len() - left, if left > 0 { format!(", {left} not") } else { String::new() }));
    }
    Ok(said.join("; "))
}
