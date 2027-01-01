// SPDX-License-Identifier: AGPL-3.0-only
//! Requests to the trade site and poe.ninja: how many may be sent, and what is kept of the answers.
//!
//! The trade site limits requests per IP (shared with your browser), so requests are paced at half of the limits it announces (remembered
//! between runs as rate_state), and after a refusal nothing is sent until the wait it asked for is over. On top of that all kinds of requests
//! together are kept to 15 in 5 minutes: on 2026-12-26 the site refused us nine times for 10 minutes, well inside the limits it announces,
//! seven of them at 24-34 requests of all kinds in 5 minutes and two at 12, soon after an earlier refusal. This is a guess from those times,
//! not a published rule. All 20 refusals up to 2026-12-29 came with 14 or more requests in the last 5 minutes, so the first few of a quiet
//! time, as for one price check, follow each other quickly; only then do they keep their distance.
use super::{Error, Result};
use crate::store::{self, Put};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub use crate::games::current::TRADE;
/// Seconds in which requests of all kinds are counted together.
const WINDOW: f64 = 300.0;
/// Seconds after the end of a refusal in which less is sent.
const CAREFUL_FOR: f64 = 1800.0;
/// A wait that is longer than this is an error at once.
const LONGEST: f64 = 330.0;

/// How the time is known, and how to let some pass.
pub trait Clock: Send + Sync {
    fn now(&self) -> f64;
    fn sleep(&self, seconds: f64);
}

/// The clock of this computer.
pub struct World;

impl Clock for World {
    fn now(&self) -> f64 {
        store::now()
    }

    fn sleep(&self, seconds: f64) {
        std::thread::sleep(Duration::from_secs_f64(seconds.max(0.0)));
    }
}

#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

/// What carries a request. An error is that no answer came; a refusal is an answer.
pub trait Wire: Send + Sync {
    fn send(&self, url: &str, body: Option<&Value>) -> std::result::Result<Reply, String>;
}

/// The network, without any login.
pub struct Web(ureq::Agent);

impl Web {
    pub fn new() -> Self {
        Web(ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(30))).build().into())
    }
}

impl Default for Web {
    fn default() -> Self {
        Web::new()
    }
}

const MOST_BYTES: u64 = 50_000_000;

impl Wire for Web {
    fn send(&self, url: &str, body: Option<&Value>) -> std::result::Result<Reply, String> {
        let headers = [("User-Agent", "exilekit"), ("Accept", "application/json"), ("Content-Type", "application/json")];
        let answer = match body {
            Some(body) => headers.iter().fold(self.0.post(url), |ask, (name, value)| ask.header(*name, *value)).send(body.to_string()),
            None => headers.iter().fold(self.0.get(url), |ask, (name, value)| ask.header(*name, *value)).call(),
        };
        let mut answer = answer.map_err(|error| error.to_string())?;
        let headers = answer.headers().iter().map(|(name, value)| (name.to_string(), String::from_utf8_lossy(value.as_bytes()).into_owned())).collect();
        let body = answer.body_mut().with_config().limit(MOST_BYTES).read_to_vec().map_err(|error| error.to_string())?;
        Ok(Reply { status: answer.status().as_u16(), headers, body })
    }
}

/// How far apart requests are kept, in seconds, and how many go out in 5 minutes.
#[derive(Debug, Clone)]
pub struct Limits {
    /// For searches, also those of the currency exchange.
    pub search: f64,
    pub fetch: f64,
    /// The same while fewer than quick_under requests were sent.
    pub quick_search: f64,
    pub quick_fetch: f64,
    pub quick_under: usize,
    pub total: usize,
    /// In place of total, soon after a refusal.
    pub careful: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { search: 12.0, fetch: 2.5, quick_search: 2.0, quick_fetch: 0.5, quick_under: 8, total: 15, careful: 8 }
    }
}

impl Limits {
    fn gap(&self, policy: &str, quick: bool) -> f64 {
        match policy {
            "search" | "exchange" if quick => self.search.min(self.quick_search),
            "search" | "exchange" => self.search,
            "fetch" if quick => self.fetch.min(self.quick_fetch),
            "fetch" => self.fetch,
            _ => 0.0,
        }
    }
}

/// What all programs know together about the requests, by the kind of request.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// When requests were sent.
    pub history: BTreeMap<String, Vec<f64>>,
    /// (most requests, seconds), as the site announces them.
    pub rules: BTreeMap<String, Vec<(u32, u32)>>,
    /// No trade requests before this time.
    pub blocked: f64,
    /// {seconds: (when it was seen, requests that were not ours)}
    pub others: BTreeMap<String, BTreeMap<String, (f64, f64)>>,
}

pub struct Site {
    /// The folder with the database.
    pub data: PathBuf,
    pub state: State,
    pub limits: Limits,
    /// A time after which no request waits for its turn: who asks wants an answer by then.
    pub until: Option<f64>,
    /// Sends searches and downloads in place of the network, with a login.
    pub login: Option<Arc<dyn Wire>>,
    /// Called with the seconds before a request waits for its turn.
    pub on_wait: Option<Box<dyn Fn(f64) + Send>>,
    /// Set by who wants no more requests: what waits for its turn then ends with Error::Stopped.
    pub stop: Option<Arc<AtomicBool>>,
    /// What to tell when old rates had to be used.
    pub aged: Option<String>,
    pub clock: Arc<dyn Clock>,
    wire: Arc<dyn Wire>,
}

impl Site {
    pub fn new(data: &Path, wire: Arc<dyn Wire>, clock: Arc<dyn Clock>) -> Result<Self> {
        let mut site =
            Site { data: data.into(), state: State::default(), limits: Limits::default(), until: None, login: None, on_wait: None, stop: None, aged: None, clock, wire };
        site.state = site.kept()?;
        Ok(site)
    }

    pub fn stopped(&self) -> bool {
        self.stop.as_ref().is_some_and(|stop| stop.load(Ordering::Acquire))
    }

    /// Waits, but no longer than until somebody wants it to stop.
    pub fn sleep(&self, seconds: f64) {
        if self.stop.is_none() {
            return self.clock.sleep(seconds);
        }
        let end = self.clock.now() + seconds;
        while !self.stopped() {
            let left = end - self.clock.now();
            if left <= 0.0 {
                return;
            }
            self.clock.sleep(left.min(0.5));
        }
    }

    fn file(&self) -> PathBuf {
        self.data.join("rate_state")
    }

    fn kept(&self) -> store::Result<State> {
        Ok(serde_json::from_value(store::load(self.file())?).unwrap_or_default())
    }

    pub fn save(&self) -> store::Result<()> {
        store::save(self.file(), &serde_json::to_value(&self.state).unwrap_or_default())
    }

    /// Takes over what another program sent or was refused since this one started.
    pub fn reload(&mut self) -> store::Result<()> {
        let there = self.kept()?;
        self.state.blocked = self.state.blocked.max(there.blocked);
        for (policy, times) in there.history {
            let own = self.state.history.entry(policy).or_default();
            own.extend(times);
            own.sort_by(f64::total_cmp);
            own.dedup();
        }
        for (policy, windows) in there.others {
            let known = self.state.others.entry(policy).or_default();
            for (window, seen) in windows {
                let own = known.entry(window).or_default();
                if seen > *own {
                    *own = seen;
                }
            }
        }
        for (policy, rules) in there.rules {
            self.state.rules.entry(policy).or_insert(rules);
        }
        Ok(())
    }

    /// Learns the limits and how much of them the browser or other programs on this IP have used.
    pub fn note(&mut self, headers: &[(String, String)], policy: Option<&str>) -> Result<()> {
        // with a login the account has limits of its own next to those of the IP; all of them count
        let kinds = header(headers, "X-Rate-Limit-Rules").filter(|k| !k.is_empty()).unwrap_or("Ip").split(',').map(str::trim);
        let kinds: Vec<(&str, String)> = kinds.filter_map(|k| Some((header(headers, &format!("X-Rate-Limit-{k}"))?, format!("X-Rate-Limit-{k}-State")))).collect();
        let Some(policy) = policy.filter(|_| !kinds.is_empty()) else { return Ok(()) };
        let numbers = |text: &str| text.split(':').map(|n| n.parse::<u32>().ok()).collect::<Option<Vec<_>>>();
        let rules = kinds.iter().flat_map(|(rule, _)| rule.split(',')).filter_map(|rule| Some((*numbers(rule)?.first()?, *numbers(rule)?.get(1)?))).collect();
        self.state.rules.insert(policy.into(), rules);
        let (now, mut active, mut seen) = (self.clock.now(), 0, BTreeMap::<String, (f64, f64)>::new());
        for state in kinds.iter().filter_map(|(_, state)| header(headers, state)).flat_map(|state| state.split(',')) {
            if let Some([hits, window, penalty]) = numbers(state).as_deref() {
                let ours = self.sent_since(policy, now - f64::from(*window));
                let other = seen.entry(window.to_string()).or_insert((now, 0.0));
                other.1 = other.1.max(f64::from(*hits) - ours as f64);
                active = active.max(*penalty);
            }
        }
        self.state.others.entry(policy.into()).or_default().extend(seen);
        if active > 0 {
            return self.block(active.into(), policy);
        }
        store::transaction(self.file(), || {
            self.reload()?;
            self.save()
        })?;
        Ok(())
    }

    fn sent_since(&self, policy: &str, time: f64) -> usize {
        self.state.history.get(policy).map_or(0, |times| times.iter().filter(|&&t| t > time).count())
    }

    /// Nothing is sent for so long, by any program. Always an error.
    pub fn block<T>(&mut self, seconds: f64, policy: &str) -> Result<T> {
        let file = self.file();
        store::transaction(&file, || {
            self.reload()?;
            let now = self.clock.now();
            self.state.blocked = self.state.blocked.max(now + seconds);
            self.save()?;
            let sent = |policy: &String| -> Map<String, Value> {
                [10, 60, 300].map(|window| (window.to_string(), json!(self.sent_since(policy, now - f64::from(window))))).into_iter().collect()
            };
            let ours: Map<String, Value> = self.state.history.keys().map(|policy| (policy.clone(), sent(policy).into())).collect();
            let time = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
            let entry = json!({"time": time, "policy": policy, "wait": seconds, "ours": ours, "others": self.state.others.get(policy)});
            store::put(self.data.join("rate_log"), &[(format!("{now:.6}"), entry)].into_iter().collect(), Put { keep: Some(500), ..Put::default() })
        })?;
        Err(Error::Limited { said: format!("trade site rate limit ({policy}): wait {} min", (seconds / 60.0 + 1.0) as u64), wait: seconds })
    }

    /// policy: the kind of request the site counts it as; None for other sites, which are not paced.
    pub fn get(&mut self, url: &str, body: Option<&Value>, policy: Option<&str>) -> Result<Value> {
        if let Some(policy) = policy {
            self.pace(policy)?;
        }
        let wire = self.login.as_ref().filter(|_| matches!(policy, Some("search" | "fetch"))).unwrap_or(&self.wire).clone();
        let host = url.split('/').nth(2).unwrap_or(url);
        let reply = wire.send(url, body).map_err(|error| Error::Site(format!("cannot reach {host}: {error}")))?;
        let said = |most: usize| String::from_utf8_lossy(&reply.body).chars().take(most).collect::<String>();
        if reply.status == 429 {
            let wait = reply.header("Retry-After").and_then(|wait| wait.parse().ok()).unwrap_or(60.0);
            return self.block(wait, policy.unwrap_or("other"));
        }
        self.note(&reply.headers, policy)?; // refused queries count too
        if reply.status != 200 {
            return Err(Error::Site(format!("HTTP {} from {}: {}", reply.status, url.split('?').next().unwrap_or(url), said(200))));
        }
        serde_json::from_slice(&reply.body).map_err(|_| Error::Site(format!("{host} did not answer with data (maintenance?): {}", said(80))))
    }

    /// Waits until a request of this kind is safe, then books it.
    pub fn pace(&mut self, policy: &str) -> Result<()> {
        loop {
            if self.stopped() {
                return Err(Error::Stopped);
            }
            let file = self.file();
            let wait = store::transaction(&file, || {
                self.reload()?;
                let left = self.state.blocked - self.clock.now();
                if left > 0.0 {
                    return Ok(Err(Error::Limited { said: format!("trade site rate limit still active: wait {} min", (left / 60.0 + 1.0) as u64), wait: left }));
                }
                let wait = self.wait(policy);
                if wait < 0.001 {
                    // two requests in one clock tick would merge into one in reload()
                    let times = self.state.history.entry(policy.into()).or_default();
                    let last = times.last().map_or(0.0, |last| last + 1e-6);
                    times.push(self.clock.now().max(last));
                    self.save()?;
                    return Ok(Ok(None));
                }
                Ok(Ok(Some(wait)))
            })??;
            let Some(wait) = wait else { return Ok(()) };
            if wait > LONGEST {
                return Err(Error::Limited { said: format!("too many trade searches lately; try again in {} min", (wait / 60.0 + 1.0) as u64), wait });
            }
            if self.until.is_some_and(|until| self.clock.now() + wait > until) {
                return Err(Error::Limited { said: format!("the next request to the trade site may be sent in {} s", (wait + 1.0) as u64), wait });
            }
            if let Some(told) = &self.on_wait {
                told(wait);
            }
            self.sleep(wait.min(15.0) + 0.1);
        }
    }

    /// The seconds until a request of this kind is safe.
    pub fn wait(&mut self, policy: &str) -> f64 {
        let now = self.clock.now();
        let times = self.state.history.entry(policy.into()).or_default();
        times.retain(|&t| t > now - 21600.0);
        let times = times.clone();
        let careful = now - self.state.blocked < CAREFUL_FOR;
        let total = if careful { self.limits.careful } else { self.limits.total };
        let mut all: Vec<f64> = self.state.history.values().flatten().copied().filter(|&t| t > now - WINDOW).collect();
        all.sort_by(f64::total_cmp);
        let gap = self.limits.gap(policy, all.len() < self.limits.quick_under && !careful);
        let mut wait = times.last().map_or(0.0, |last| (last + gap - now).max(0.0));
        if all.len() >= total {
            wait = wait.max(all[all.len() - total] + WINDOW - now);
        }
        for &(hits, window) in self.state.rules.get(policy).map_or(&[(3, 10)][..], Vec::as_slice) {
            let (hits, window, key) = (hits as usize, f64::from(window), window.to_string());
            let recent: Vec<f64> = times.iter().copied().filter(|&t| t > now - window).collect();
            let allowed = (hits / 2).max(1);
            if recent.len() >= allowed {
                wait = wait.max(recent[recent.len() - allowed] + window - now);
            }
            let (seen, others) = self.state.others.get(policy).and_then(|o| o.get(&key)).copied().unwrap_or_default();
            if others > 0.0 && seen > now - window && recent.len() as f64 + others >= hits.saturating_sub(2).max(1) as f64 {
                wait = wait.max(seen + window - now); // by then what the others sent has expired
            }
        }
        wait
    }
}
