// SPDX-License-Identifier: AGPL-3.0-only
//! Trade site requests with the login made in Path of Building, sent by PoB's own code inside the headless engine.
use super::{Reply, Wire};
use crate::{character::pob_sync, pob_engine::Runner};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env, fs,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A `Wire` implementation that executes PoB's `trade.lua` using the login saved in Path of Building's `Settings.xml`.
pub struct Login<R: Runner + Send> {
    engine: Mutex<R>,
    xml: Vec<u8>,
    user_dir: Option<PathBuf>,
    override_args: Option<BTreeMap<String, String>>,
}

impl<R: Runner + Send> Login<R> {
    pub fn new(engine: R, xml: Vec<u8>) -> Self {
        Login { engine: Mutex::new(engine), xml, user_dir: None, override_args: None }
    }

    /// For tests or custom PoB user folders: pass explicit login args (`settings`, `newsettings`, `norefresh`).
    pub fn with_args(engine: R, xml: Vec<u8>, args: BTreeMap<String, String>) -> Self {
        Login { engine: Mutex::new(engine), xml, user_dir: None, override_args: Some(args) }
    }

    pub fn with_user_dir(engine: R, xml: Vec<u8>, user_dir: PathBuf) -> Self {
        Login { engine: Mutex::new(engine), xml, user_dir: Some(user_dir), override_args: None }
    }
}

impl<R: Runner + Send> Wire for Login<R> {
    fn send(&self, url: &str, body: Option<&Value>) -> Result<Reply, String> {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("exilekit_trade_{}_{id}", std::process::id()));
        fs::create_dir_all(&folder).map_err(|e| format!("PoB login: {e}"))?;
        let out_path = folder.join("reply.json");
        let _guard = self.override_args.is_none().then(|| {
            let dir = self.user_dir.clone().unwrap_or_else(pob_sync::user_dir);
            pob_sync::LoginGuard::open(&dir)
        });
        let mut args = match (&self.override_args, &_guard) {
            (Some(a), _) => a.clone(),
            (None, Some(g)) => g.args(),
            _ => BTreeMap::new(),
        };
        args.insert("url".into(), url.into());
        if let Some(b) = body {
            args.insert("body".into(), b.to_string());
        }
        args.insert("out".into(), out_path.to_string_lossy().replace('\\', "/"));
        let res = {
            let mut eng = self.engine.lock().map_err(|_| "PoB login: engine lock poisoned".to_owned())?;
            eng.run("trade.lua", &self.xml, &args)
        };
        let text = match res {
            Ok(t) => t,
            Err(e) => {
                let _ = fs::remove_dir_all(&folder);
                return Err(format!("PoB login: {e}"));
            }
        };
        let mut status = 0u16;
        let mut headers = vec![];
        for line in text.lines() {
            if let Some((kind, rest)) = line.split_once('\t') {
                if kind == "status" {
                    status = rest.trim().parse().unwrap_or(0);
                } else if kind == "header"
                    && let Some((name, val)) = rest.split_once('\t')
                {
                    headers.push((name.to_owned(), val.to_owned()));
                }
            }
        }
        let reply_body = fs::read(&out_path).unwrap_or_default();
        let _ = fs::remove_dir_all(&folder);
        Ok(Reply { status, headers, body: reply_body })
    }
}
