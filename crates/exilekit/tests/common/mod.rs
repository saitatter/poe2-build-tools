// SPDX-License-Identifier: AGPL-3.0-only
//! A trade site and a clock for tests: nothing is sent, and waiting takes no time.
#![allow(dead_code)]
use exilekit::trade::{Clock, Market, Reply, Wire};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

pub struct Hands(Mutex<f64>);

impl Hands {
    /// The hands start at the real time, by which the store dates what it keeps.
    pub fn new() -> Arc<Self> {
        Arc::new(Hands(Mutex::new(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64())))
    }

    pub fn turn(&self, seconds: f64) {
        *self.0.lock().unwrap() += seconds;
    }
}

impl Clock for Hands {
    fn now(&self) -> f64 {
        *self.0.lock().unwrap()
    }

    fn sleep(&self, seconds: f64) {
        self.turn(seconds);
    }
}

type Answer = dyn Fn(&str, Option<&Value>) -> Result<Reply, String> + Send + Sync;

pub struct Fake {
    pub sent: Mutex<Vec<(String, Option<Value>)>>,
    answer: Box<Answer>,
}

impl Fake {
    pub fn new(answer: impl Fn(&str, Option<&Value>) -> Result<Reply, String> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Fake { sent: Mutex::default(), answer: Box::new(answer) })
    }

    pub fn count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }

    /// The query of the last search.
    pub fn query(&self) -> Value {
        self.sent.lock().unwrap().iter().rev().find_map(|(_, body)| body.clone()).unwrap()["query"].clone()
    }
}

impl Wire for Fake {
    fn send(&self, url: &str, body: Option<&Value>) -> Result<Reply, String> {
        self.sent.lock().unwrap().push((url.into(), body.cloned()));
        (self.answer)(url, body)
    }
}

pub fn reply(status: u16, body: &[u8]) -> Reply {
    Reply { status, headers: vec![], body: body.into() }
}

pub fn good(body: Value) -> Result<Reply, String> {
    Ok(reply(200, body.to_string().as_bytes()))
}

pub fn refusing() -> Arc<Fake> {
    Fake::new(|_, _| Ok(reply(400, b"no")))
}

/// A site on which every search has so many matches and the listings ask these prices in exalted.
pub fn selling(total: u64, asks: &'static [f64]) -> Arc<Fake> {
    Fake::new(move |url, _| {
        if url.contains("/search/") {
            return good(json!({"id": "q", "total": total, "result": (0..asks.len()).map(|n| n.to_string()).collect::<Vec<_>>()}));
        }
        assert!(url.contains("/fetch/"), "{url}");
        let entry = |(n, ask): (usize, &f64)| json!({"id": n.to_string(), "item": {"ilvl": 80, "rarity": "Rare", "explicitMods": ["+30 to maximum Life"]}, "listing": {"price": {"amount": ask, "currency": "exalted"}}});
        good(json!({"result": asks.iter().enumerate().map(entry).collect::<Vec<_>>()}))
    })
}

pub fn market(folder: &Path, wire: Arc<Fake>, clock: Arc<Hands>) -> Market {
    Market::new(folder, "Test", Path::new("no pob"), wire, clock).unwrap()
}

/// Something the site was asked before.
pub fn know(market: &Market, key: &str, value: Value, hours_ago: f64) {
    let time = market.site.clock.now() - hours_ago * 3600.0;
    exilekit::store::put(market.site.data.join("site_cache"), json!({key: {"time": time, "value": value}}).as_object().unwrap(), Default::default()).unwrap();
}
