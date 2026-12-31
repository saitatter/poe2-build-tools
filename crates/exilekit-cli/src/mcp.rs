// SPDX-License-Identifier: AGPL-3.0-only
//! MCP server (JSON-RPC 2.0 over stdio) with concurrent tool execution and build-change serialization.
use crate::tools::{ToolSpec, changes_build, no_build};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, Write},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

/// A pool of PoB engines: one primary reusable engine plus up to `SPARE` concurrent engines that drop when returned.
pub struct Engines<E> {
    make_own: Box<dyn Fn() -> Result<E, String> + Send + Sync>,
    make_spare: Box<dyn Fn() -> Result<E, String> + Send + Sync>,
    rest_spare: Box<dyn Fn(E) + Send + Sync>,
    state: Mutex<PoolState<E>>,
    turn: Condvar,
    pub spare_limit: usize,
}

struct PoolState<E> {
    kept: Option<E>,
    busy: bool,
    others: usize,
}

pub struct Lease<E> {
    pub engine: Option<E>,
    pub is_main: bool,
}

impl<E> Engines<E> {
    pub fn new(
        make_own: impl Fn() -> Result<E, String> + Send + Sync + 'static,
        make_spare: impl Fn() -> Result<E, String> + Send + Sync + 'static,
        rest_spare: impl Fn(E) + Send + Sync + 'static,
    ) -> Self {
        Engines {
            make_own: Box::new(make_own),
            make_spare: Box::new(make_spare),
            rest_spare: Box::new(rest_spare),
            state: Mutex::new(PoolState { kept: None, busy: false, others: 0 }),
            turn: Condvar::new(),
            spare_limit: 2,
        }
    }

    pub fn take(&self) -> Result<Lease<E>, String> {
        let is_main = {
            let mut st = self.state.lock().unwrap();
            while st.busy && st.others >= self.spare_limit {
                st = self.turn.wait(st).unwrap();
            }
            if !st.busy {
                st.busy = true;
                true
            } else {
                st.others += 1;
                false
            }
        };
        let eng = if is_main {
            let taken = self.state.lock().unwrap().kept.take();
            match taken {
                Some(e) => Ok(e),
                None => (self.make_own)(),
            }
        } else {
            (self.make_spare)()
        };
        match eng {
            Ok(e) => Ok(Lease { engine: Some(e), is_main }),
            Err(err) => {
                self.release_slot(is_main, None);
                Err(err)
            }
        }
    }

    pub fn give_back(&self, mut lease: Lease<E>) {
        let eng = lease.engine.take();
        if lease.is_main {
            self.release_slot(true, eng);
        } else {
            if let Some(e) = eng {
                (self.rest_spare)(e);
            }
            self.release_slot(false, None);
        }
    }

    fn release_slot(&self, is_main: bool, kept: Option<E>) {
        let mut st = self.state.lock().unwrap();
        if is_main {
            if kept.is_some() {
                st.kept = kept;
            }
            st.busy = false;
        } else {
            st.others = st.others.saturating_sub(1);
        }
        self.turn.notify_all();
    }

    pub fn counts(&self) -> (bool, usize) {
        let st = self.state.lock().unwrap();
        (st.busy, st.others)
    }
}

/// Dispatch a single JSON-RPC request against a tool map.
pub fn handle_request(method: &str, params: &Value, tools: &HashMap<String, ToolSpec>) -> Result<Value, (i32, &'static str)> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {"listChanged": true}},
            "serverInfo": {"name": "pob", "version": "1.0.0"},
        })),
        "ping" => Ok(json!({})),
        "tools/list" => {
            let mut list: Vec<Value> = tools.iter().map(|(name, spec)| json!({"name": name, "description": spec.description, "inputSchema": spec.schema})).collect();
            list.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
            Ok(json!({"tools": list}))
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params["arguments"].as_object().cloned().unwrap_or_default();
            let (text, failed) = match tools.get(name) {
                Some(spec) => match (spec.run)(args) {
                    Ok(t) => (t, false),
                    Err(e) => (e, true),
                },
                None => (format!("KeyError: {name}"), true),
            };
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": failed}))
        }
        _ => Err((-32601, "method not found")),
    }
}

struct TaskHandle {
    done: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl TaskHandle {
    fn is_alive(&self) -> bool {
        !self.done.load(Ordering::Acquire)
    }
}

/// Runs each tool call in its own thread; build-reading calls wait for prior build-modifying calls,
/// while `NO_BUILD` calls (prices, stash, etc.) run immediately without waiting.
pub struct Calls {
    running: Vec<TaskHandle>,
    changing: Vec<Arc<(Mutex<bool>, Condvar)>>,
}

impl Calls {
    pub fn new() -> Self {
        Calls { running: vec![], changing: vec![] }
    }

    pub fn idle(&mut self) -> bool {
        self.running.retain(|t| t.is_alive());
        self.running.is_empty()
    }

    pub fn start(&mut self, name: &str, args: &Map<String, Value>, work: impl FnOnce() + Send + 'static) {
        self.running.retain(|t| t.is_alive());
        self.changing.retain(|w| !*w.0.lock().unwrap());
        let before: Vec<Arc<(Mutex<bool>, Condvar)>> = if no_build(name) { vec![] } else { self.changing.clone() };
        let done = Arc::new(AtomicBool::new(false));
        let wait = Arc::new((Mutex::new(false), Condvar::new()));
        let done_c = done.clone();
        let wait_c = wait.clone();
        // Give each worker thread a 16 MB stack for deep PoB LuaJIT calls.
        let join = thread::Builder::new()
            .stack_size(16 << 20)
            .spawn(move || {
                for dep in before {
                    let (lock, cvar) = &*dep;
                    let mut finished = lock.lock().unwrap();
                    while !*finished {
                        finished = cvar.wait(finished).unwrap();
                    }
                }
                work();
                done_c.store(true, Ordering::Release);
                let (lock, cvar) = &*wait_c;
                *lock.lock().unwrap() = true;
                cvar.notify_all();
            })
            .expect("spawn MCP worker thread");
        if changes_build(name, args) {
            self.changing.push(wait);
        }
        self.running.push(TaskHandle { done, join: Some(join) });
    }

    pub fn finish(&mut self) {
        for mut task in self.running.drain(..) {
            if let Some(j) = task.join.take() {
                let _ = j.join();
            }
        }
    }
}

impl Default for Calls {
    fn default() -> Self {
        Self::new()
    }
}

/// Run the stdio JSON-RPC 2.0 MCP server until EOF on `input`.
pub fn serve<R: BufRead, W: Write + Send + 'static>(input: R, output: W, tools: Arc<HashMap<String, ToolSpec>>) -> io::Result<()> {
    let out: Arc<Mutex<W>> = Arc::new(Mutex::new(output));
    let send = |out: &Arc<Mutex<W>>, reply: &Value| {
        let mut w = out.lock().unwrap();
        let _ = writeln!(w, "{reply}");
        let _ = w.flush();
    };
    let mut calls = Calls::new();
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let parsed: Value = match serde_json::from_str::<Value>(&line) {
            Ok(v) if v.is_object() => v,
            _ => {
                send(&out, &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}}));
                continue;
            }
        };
        let Some(id) = parsed.get("id").cloned() else { continue };
        let Some(method) = parsed.get("method").and_then(Value::as_str).map(String::from) else { continue };
        let params = parsed.get("params").cloned().unwrap_or_else(|| json!({}));
        if method == "tools/call" {
            let name = params["name"].as_str().unwrap_or("").to_owned();
            let args = params["arguments"].as_object().cloned().unwrap_or_default();
            let tools_c = tools.clone();
            let out_c = out.clone();
            calls.start(&name, &args, move || {
                let reply = match handle_request("tools/call", &params, &tools_c) {
                    Ok(res) => json!({"jsonrpc": "2.0", "id": id, "result": res}),
                    Err((code, msg)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}}),
                };
                let mut w = out_c.lock().unwrap();
                let _ = writeln!(w, "{reply}");
                let _ = w.flush();
            });
        } else {
            let reply = match handle_request(&method, &params, &tools) {
                Ok(res) => json!({"jsonrpc": "2.0", "id": id, "result": res}),
                Err((code, msg)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}}),
            };
            send(&out, &reply);
        }
    }
    calls.finish();
    Ok(())
}
