// SPDX-License-Identifier: AGPL-3.0-only
//! Tests MCP initialize/tools/list/tools/call, Engines pool, Calls concurrency & ordering,
//! check_in diff, and exilekit-cli triage without Path of Building.
use exilekit_cli::{
    mcp::{Calls, Engines, handle_request},
    tools::{ToolSpec, check_in_with},
};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};
use tempfile::tempdir;

#[test]
fn engines_pool_caps_spares_and_returns_everything() {
    let made = Arc::new(AtomicUsize::new(0));
    let ended = Arc::new(AtomicUsize::new(0));
    let m_c = made.clone();
    let e_c = ended.clone();
    let pool = Arc::new(Engines::new(
        || Ok("own".to_owned()),
        move || {
            let id = m_c.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(format!("spare-{id}"))
        },
        move |_| {
            e_c.fetch_add(1, Ordering::SeqCst);
        },
    ));
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let got: Arc<Mutex<HashMap<usize, String>>> = Arc::new(Mutex::new(HashMap::new()));
    let mut threads = vec![];
    for n in 0..4 {
        let p = pool.clone();
        let g = gate.clone();
        let gt = got.clone();
        threads.push(thread::spawn(move || {
            let lease = p.take().unwrap();
            gt.lock().unwrap().insert(n, lease.engine.clone().unwrap());
            let (lock, cvar) = &*g;
            let mut open = lock.lock().unwrap();
            while !*open {
                open = cvar.wait(open).unwrap();
            }
            drop(open);
            p.give_back(lease);
        }));
        // The first three get an engine, one after the other; the fourth has to wait.
        let begun = std::time::Instant::now();
        while n < 3 && !got.lock().unwrap().contains_key(&n) {
            assert!(begun.elapsed() < Duration::from_secs(20), "no engine for {n}");
            thread::sleep(Duration::from_millis(2));
        }
    }
    thread::sleep(Duration::from_millis(40));
    {
        let map = got.lock().unwrap();
        assert_eq!(map.get(&0).map(String::as_str), Some("own"));
        assert_eq!(made.load(Ordering::SeqCst), 2);
        assert!(!map.contains_key(&3));
    }
    {
        let (lock, cvar) = &*gate;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }
    for t in threads {
        t.join().unwrap();
    }
    assert!(got.lock().unwrap().contains_key(&3));
    assert_eq!(ended.load(Ordering::SeqCst), made.load(Ordering::SeqCst));
    assert_eq!(pool.counts(), (false, 0));
}

#[test]
fn calls_run_prices_concurrently_and_serialize_build_changes() {
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let order: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let replies: Arc<Mutex<Vec<(usize, String)>>> = Arc::new(Mutex::new(vec![]));
    let mut tools = HashMap::new();
    for name in ["find_upgrades", "prices", "wear_items", "stats"] {
        let g = gate.clone();
        let o = order.clone();
        let nm = name.to_owned();
        tools.insert(
            nm.clone(),
            ToolSpec {
                description: String::new(),
                schema: json!({}),
                run: Arc::new(move |_| {
                    if matches!(nm.as_str(), "find_upgrades" | "wear_items") {
                        let (lock, cvar) = &*g;
                        let mut open = lock.lock().unwrap();
                        while !*open {
                            open = cvar.wait(open).unwrap();
                        }
                    }
                    o.lock().unwrap().push(nm.clone());
                    Ok(nm.clone())
                }),
            },
        );
    }
    let tools = Arc::new(tools);
    let mut calls = Calls::new();
    for (num, name) in ["find_upgrades", "prices", "wear_items", "stats", "prices"].into_iter().enumerate() {
        let t = tools.clone();
        let r = replies.clone();
        let nm = name.to_owned();
        let nm_call = nm.clone();
        calls.start(&nm, &Map::new(), move || {
            let res = handle_request("tools/call", &json!({"name": nm_call, "arguments": {}}), &t).unwrap();
            let text = res["content"][0]["text"].as_str().unwrap().to_owned();
            r.lock().unwrap().push((num, text));
        });
    }
    thread::sleep(Duration::from_millis(200));
    assert_eq!(*order.lock().unwrap(), vec!["prices".to_owned(), "prices".to_owned()]);
    assert!(!calls.idle());
    {
        let (lock, cvar) = &*gate;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }
    calls.finish();
    assert!(calls.idle());
    let ord = order.lock().unwrap();
    let change_pos = ord.iter().position(|s| s == "wear_items").unwrap();
    let stats_pos = ord.iter().position(|s| s == "stats").unwrap();
    assert!(change_pos < stats_pos);
    let mut reps = replies.lock().unwrap().clone();
    reps.sort_by_key(|(id, _)| *id);
    assert_eq!(reps[3], (3, "stats".into()));
}

#[test]
fn check_in_reports_out_of_band_imports() {
    let dir = tempdir().unwrap();
    let build = dir.path().join("Mine.xml");
    fs::write(&build, "one").unwrap();
    let mut says = vec!["two", "two", "four"].into_iter();
    let run_once = |says: &mut std::vec::IntoIter<&str>| {
        let next_content = says.next().unwrap().to_owned();
        check_in_with(
            dir.path(),
            "Mine",
            &build,
            || {
                fs::write(&build, &next_content).unwrap();
                Ok("imported".into())
            },
            |old, new| Ok(format!("from {} to {}", fs::read_to_string(old).unwrap(), fs::read_to_string(new).unwrap())),
            |_, _| String::new(),
            || Ok("ranked".into()),
        )
        .unwrap()
    };
    let t0 = run_once(&mut says);
    let t1 = run_once(&mut says);
    fs::write(&build, "three").unwrap(); // out-of-band import in between
    let t2 = run_once(&mut says);
    assert!(t0.contains("ranked") && t1.contains("ranked") && t2.contains("ranked"));
    assert!(!t0.contains("SINCE") && !t1.contains("SINCE"));
    assert!(t2.contains("from two to four"));
}

#[test]
fn cli_mcp_and_triage_without_pob() {
    let dir = tempdir().unwrap();
    let home = dir.path().join("new user");
    fs::create_dir_all(&home).unwrap();
    let bin = env!("CARGO_BIN_EXE_exilekit-cli");

    let mut child = Command::new(bin)
        .arg("mcp")
        .env("EXILEKIT_HOME", &home)
        .env("POB_DIR", home.join("no pob"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {}})).unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "stats", "arguments": {}}})).unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let answers: Vec<Value> = String::from_utf8_lossy(&output.stdout).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert!(home.join("config.json").is_file());
    assert_eq!(answers.len(), 3);
    assert_eq!(answers[1]["result"]["tools"].as_array().unwrap().len(), 42);
    assert_eq!(answers[2]["result"]["isError"], json!(true));

    let items_file = home.join("items.txt");
    fs::write(&items_file, "Item Class: Rings\nRarity: Normal\nRuby Ring\n--------\nItem Level: 80\n").unwrap();
    let tri =
        Command::new(bin).args(["triage", items_file.to_str().unwrap(), "--no-prices"]).env("EXILEKIT_HOME", &home).env("POB_DIR", home.join("no pob")).output().unwrap();
    let stdout = String::from_utf8_lossy(&tri.stdout);
    assert!(tri.status.success(), "stderr: {}", String::from_utf8_lossy(&tri.stderr));
    assert!(stdout.contains("Path of Building is not installed"));
    assert!(stdout.contains("Ruby Ring"));
}
