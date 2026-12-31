// SPDX-License-Identifier: AGPL-3.0-only
//! Which items look valuable, without a search: the price models of StashSage
//! (https://github.com/rheinze08/StashSage, MIT), ported 1:1 from `poe2/items/estimates.py`.
//!
//! Runs the installed `data/stashsage` XGBoost/scikit-learn worker in its isolated Python
//! environment (the exact same models and folder used by the Python version) to order
//! searches in `triage.rs` and mark likely-cheap items while waiting.
use crate::items::Item;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const COMMIT: &str = "d7585b5d1855606868c34b13eceef88e38ffb871";
pub const PER_PRICE: f64 = 20.0;
pub const CHEAP: f64 = 30.0;
pub const CLASSES: [&str; 12] = ["Rings", "Amulets", "Belts", "Quivers", "Jewels", "Body Armours", "Boots", "Gloves", "Helmets", "Shields", "Bucklers", "Foci"];

/// Exact restricted-unpickler worker script matching `poe2/items/estimates_worker.py`.
const WORKER_PY: &str = r#"import json, os, sys, warnings

ALLOWED = {("builtins", "bytearray"), ("numpy", "dtype"), ("numpy", "ndarray"), ("numpy._core.multiarray", "_reconstruct"),
           ("numpy._core.multiarray", "scalar"), ("sklearn.pipeline", "Pipeline"), ("sklearn.preprocessing._data", "StandardScaler"),
           ("xgboost.core", "Booster"), ("xgboost.sklearn", "XGBRegressor")}


def main():
    source, models = sys.argv[1:3]
    os.environ["STASHSAGE_SUPER_MODELS_DIR"] = models
    sys.path.append(source)
    warnings.filterwarnings("ignore")
    texts = json.loads(sys.stdin.buffer.read().decode("utf-8"))
    from poe2trade.utils import ml_super_utils
    from poe2trade.utils.gui_utils import call_super_prepared, prepare_item_features

    def find_class(self, module, name):
        if name == "ClippedRegressor" and module.endswith(".utils.train_utils"):
            return ml_super_utils.ClippedRegressor
        if (module, name) not in ALLOWED:
            raise ValueError("a model file asks for %s.%s" % (module, name))
        return super(ml_super_utils._CompatUnpickler, self).find_class(module, name)

    ml_super_utils._CompatUnpickler.find_class = find_class
    prices = []
    for text in texts:
        try:
            found = call_super_prepared(prepare_item_features(text))
            prices.append(float(found["predictions"]["xgb"]) if found else None)
        except Exception as error:
            print("%s: %s" % (type(error).__name__, error), file=sys.stderr)
            prices.append(None)
    print("RESULT " + json.dumps(prices))


if __name__ == "__main__":
    main()
"#;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadyInfo {
    pub league: String,
    pub commit: String,
    pub release: String,
    pub time: f64,
}

pub fn home_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("stashsage")
}

pub fn python_exe(data_dir: &Path) -> PathBuf {
    let env = home_dir(data_dir).join("env");
    if cfg!(windows) { env.join("Scripts").join("python.exe") } else { env.join("bin").join("python") }
}

/// Returns the installed StashSage model metadata for `league`, or `None` if not installed or mismatched.
pub fn ready(data_dir: &Path, league: &str) -> Option<ReadyInfo> {
    let raw = fs::read_to_string(home_dir(data_dir).join("ready.json")).ok()?;
    let kept: ReadyInfo = serde_json::from_str(&raw).ok()?;
    (kept.league == league && kept.commit == COMMIT).then_some(kept)
}

/// Whether the StashSage ML models apply to this item (matching `poe2/items/estimates.py::fits`).
pub fn fits(item: &Item) -> bool {
    CLASSES.contains(&item.class.as_str()) && matches!(item.rarity.as_str(), "Rare" | "Magic") && !item.unidentified && !item.mods.is_empty()
}

fn ensure_worker(data_dir: &Path) -> Result<PathBuf, String> {
    if let Some(root) = data_dir.parent() {
        let repo_worker = root.join("poe2").join("items").join("estimates_worker.py");
        if repo_worker.is_file() {
            return Ok(repo_worker);
        }
    }
    let dir = home_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("estimates_worker.py");
    fs::write(&path, WORKER_PY).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Ask the installed StashSage XGBoost models for raw estimates of each item text.
pub fn ask(data_dir: &Path, texts: &[String]) -> Result<Vec<Option<f64>>, String> {
    if texts.is_empty() {
        return Ok(vec![]);
    }
    let dir = home_dir(data_dir);
    let py = python_exe(data_dir);
    if !py.is_file() {
        return Err(format!("StashSage Python environment not found at {}", py.display()));
    }
    let worker = ensure_worker(data_dir)?;
    let source = dir.join("source");
    let models = dir.join("models");

    let mut cmd = Command::new(&py);
    cmd.arg("-I")
        .arg(&worker)
        .arg(&source)
        .arg(&models)
        .env("APPDATA", &dir)
        .env("LOCALAPPDATA", &dir)
        .env("USERPROFILE", &dir)
        .env("HOME", &dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let payload = serde_json::to_vec(texts).map_err(|e| e.to_string())?;
        stdin.write_all(&payload).map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let answer_line = stdout.lines().rev().find(|l| l.starts_with("RESULT "));
    if !output.status.success() || answer_line.is_none() {
        let last_err = stderr.trim().lines().last().unwrap_or("no answer");
        return Err(last_err.to_owned());
    }
    let parsed: Vec<Option<f64>> = serde_json::from_str(&answer_line.unwrap()[7..]).map_err(|e| e.to_string())?;
    if parsed.len() != texts.len() {
        return Err(format!("{} answers for {} items", parsed.len(), texts.len()));
    }
    Ok(parsed)
}

/// Returns `({item_index: raw_estimate}, None or error_reason)` for items that `fits()` accepts.
pub fn of(data_dir: &Path, items: &[Item], league: &str) -> (HashMap<usize, f64>, Option<String>) {
    let wanted: Vec<usize> = items.iter().enumerate().filter(|(_, item)| fits(item)).map(|(n, _)| n).collect();
    if wanted.is_empty() || ready(data_dir, league).is_none() {
        return (HashMap::new(), None);
    }
    let texts: Vec<String> = wanted.iter().map(|&n| items[n].text.clone()).collect();
    match ask(data_dir, &texts) {
        Ok(found) => {
            let map = wanted.into_iter().zip(found).filter_map(|(n, p)| p.filter(|&v| v > 0.0).map(|v| (n, v))).collect();
            (map, None)
        }
        Err(err) => (HashMap::new(), Some(format!("the price models did not answer: {err}"))),
    }
}

const RELEASE_URL: &str = "https://api.github.com/repos/rheinze08/StashSage/releases/latest";
const PACKAGES: [&str; 6] = ["numpy==2.2.6", "pandas==2.3.3", "scipy==1.15.3", "scikit-learn==1.6.1", "xgboost==3.0.5", "requests==2.32.5"];

fn http_bytes(url: &str) -> Result<Vec<u8>, String> {
    let agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(90))).build().new_agent();
    let reply = agent.get(url).header("User-Agent", "poe2-price-helper").call().map_err(|e| format!("cannot download {url}: {e}"))?;
    reply.into_body().with_config().limit(256 * 1024 * 1024).read_to_vec().map_err(|e| format!("cannot read {url}: {e}"))
}

fn find_system_python() -> Result<Vec<String>, String> {
    let candidates: &[&[&str]] = if cfg!(windows) {
        &[&["py", "-3.13"], &["py", "-3.12"], &["py", "-3.11"], &["python"]]
    } else {
        &[&["python3.13"], &["python3.12"], &["python3.11"], &["python3"]]
    };
    for &cmd in candidates {
        let mut proc = Command::new(cmd[0]);
        proc.args(&cmd[1..]).args(["-c", "import tkinter, venv"]).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            proc.creation_flags(0x0800_0000);
        }
        if proc.status().is_ok_and(|s| s.success()) {
            return Ok(cmd.iter().map(|s| (*s).to_owned()).collect());
        }
    }
    Err("the price models need Python 3.11-3.13 installed on this computer (for StashSage's XGBoost runtime)".into())
}

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74,
        0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d,
        0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e,
        0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5,
        0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for block in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

fn slug_league(league: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in league.chars() {
        if ch.is_ascii_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else {
            dash = true;
        }
    }
    out
}

/// Pure-Rust installer for StashSage XGBoost price models into `data/stashsage` (no dependency on `poe2/items/estimates.py`).
pub fn install(data_dir: &Path, league: &str) -> Result<String, String> {
    let dir = home_dir(data_dir);
    let source = dir.join("source");
    let models = dir.join("models");
    let env_dir = dir.join("env");
    let ready_path = dir.join("ready.json");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let rel_bytes = http_bytes(RELEASE_URL)?;
    let release: serde_json::Value = serde_json::from_slice(&rel_bytes).map_err(|e| e.to_string())?;
    let tag = release["tag_name"].as_str().unwrap_or("latest").to_owned();
    let prefix = format!("{}__super_models__", slug_league(league));
    let mut files: Vec<(String, String, String)> = vec![];
    for a in release["assets"].as_array().into_iter().flatten() {
        let name = a["name"].as_str().unwrap_or("");
        if let Some(rest) = name.strip_prefix(&prefix)
            && (rest.ends_with("_xgb_model.pkl") || rest.ends_with("_xgb_model.pricing.json") || rest.ends_with("category_segment_stats.json"))
            && let Some(url) = a["browser_download_url"].as_str()
        {
            let digest = a["digest"].as_str().unwrap_or("").trim_start_matches("sha256:").to_owned();
            files.push((rest.to_owned(), url.to_owned(), digest));
        }
    }
    if !files.iter().any(|(n, ..)| n.ends_with(".pkl")) {
        return Err(format!("StashSage has no price models for the league {league} yet"));
    }

    let kept = ready(data_dir, league).is_some();
    let _ = fs::remove_file(&ready_path);

    if !kept {
        let py_cmd = find_system_python()?;
        let zip_url = format!("https://codeload.github.com/rheinze08/StashSage/zip/{COMMIT}");
        let zip_bytes = http_bytes(&zip_url)?;
        let zip_path = dir.join("source.zip");
        let unpack_dir = dir.join("source_unpack");
        let _ = fs::remove_dir_all(&unpack_dir);
        let _ = fs::remove_dir_all(&source);
        fs::write(&zip_path, &zip_bytes).map_err(|e| e.to_string())?;

        let mut ex = Command::new("powershell");
        ex.args(["-NoProfile", "-Command", &format!("Expand-Archive -Force -LiteralPath '{}' -DestinationPath '{}'", zip_path.display(), unpack_dir.display())]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            ex.creation_flags(0x0800_0000);
        }
        let st = ex.status().map_err(|e| format!("cannot extract StashSage source: {e}"))?;
        let _ = fs::remove_file(&zip_path);
        if !st.success() {
            return Err("cannot extract StashSage source archive".into());
        }
        let extracted = unpack_dir.join(format!("StashSage-{COMMIT}")).join("poe2trade");
        if !extracted.is_dir() {
            return Err("StashSage archive missing poe2trade folder".into());
        }
        fs::create_dir_all(&source).map_err(|e| e.to_string())?;
        fs::rename(&extracted, source.join("poe2trade")).map_err(|e| e.to_string())?;
        let _ = fs::remove_dir_all(&unpack_dir);

        let mut mk_venv = Command::new(&py_cmd[0]);
        mk_venv.args(&py_cmd[1..]).args(["-m", "venv", "--clear"]).arg(&env_dir);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            mk_venv.creation_flags(0x0800_0000);
        }
        let out = mk_venv.output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or("venv creation failed").to_owned());
        }
        let mut pip = Command::new(python_exe(data_dir));
        pip.args(["-m", "pip", "install", "-q", "--disable-pip-version-check"]).args(PACKAGES);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            pip.creation_flags(0x0800_0000);
        }
        let out = pip.output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or("pip install failed").to_owned());
        }
    }

    let fresh = dir.join("models.new");
    let _ = fs::remove_dir_all(&fresh);
    fs::create_dir_all(&fresh).map_err(|e| e.to_string())?;
    for (name, url, digest) in &files {
        let base_name = Path::new(name).file_name().and_then(|s| s.to_str()).unwrap_or(name);
        let old_path = models.join(base_name);
        let mut data = fs::read(&old_path).unwrap_or_default();
        if digest.is_empty() || sha256_hex(&data) != *digest {
            data = http_bytes(url)?;
        }
        if !digest.is_empty() && sha256_hex(&data) != *digest {
            return Err(format!("{base_name} arrived damaged"));
        }
        fs::write(fresh.join(base_name), &data).map_err(|e| e.to_string())?;
    }
    let _ = fs::remove_dir_all(&models);
    fs::rename(&fresh, &models).map_err(|e| e.to_string())?;

    let tried = ask(
        data_dir,
        &["Item Class: Rings\nRarity: Rare\nTry Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+100 to maximum Life\n+30% to Cold Resistance".into()],
    )?;
    if tried.first().copied().flatten().is_none() {
        return Err("the models cannot price a plain ring: this version does not fit".into());
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    let info = ReadyInfo { league: league.to_owned(), commit: COMMIT.to_owned(), release: tag.clone(), time: now };
    fs::write(&ready_path, serde_json::to_string(&info).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(format!("Price models of StashSage {tag} for {league} are ready: pricing starts with the items that look valuable."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::parse;

    #[test]
    fn fits_and_ready_check_league_and_commit() {
        let ring = parse("Item Class: Rings\nRarity: Rare\nDire Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+30 to maximum Life");
        let bow = parse("Item Class: Bows\nRarity: Rare\nWind Bow\nLong Bow\n--------\nItem Level: 80\n--------\n+30% increased Physical Damage");
        let unid = parse("Item Class: Rings\nRarity: Rare\nRuby Ring\n--------\nUnidentified");
        assert!(fits(&ring));
        assert!(!fits(&bow));
        assert!(!fits(&unid));

        let tmp = tempfile::tempdir().unwrap();
        assert!(ready(tmp.path(), "Standard").is_none());
        let dir = home_dir(tmp.path());
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("ready.json"),
            serde_json::to_string(&ReadyInfo { league: "Standard".into(), commit: COMMIT.into(), release: "v1.0.7".into(), time: 100.0 }).unwrap(),
        )
        .unwrap();
        assert_eq!(ready(tmp.path(), "Standard").unwrap().release, "v1.0.7");
        assert!(ready(tmp.path(), "Other").is_none());
    }
}
