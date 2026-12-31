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

/// Install or refresh the StashSage models for the configured league by running `poe2.items.estimates --install`.
pub fn install_via_python(home: &Path) -> Result<String, String> {
    let mut cmd = Command::new("python");
    cmd.args(["-u", "-m", "poe2.items.estimates", "--install"]).current_dir(home).env("POE2_TOOLS_HOME", home);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().map_err(|e| format!("cannot start Python installer: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if output.status.success() {
        Ok(stdout.lines().last().unwrap_or("Price models are ready.").to_owned())
    } else {
        Err(stderr.lines().last().or_else(|| stdout.lines().last()).unwrap_or("failed to install price models").to_owned())
    }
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
