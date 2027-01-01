// SPDX-License-Identifier: AGPL-3.0-only
//! The settings, from config.json in the home folder. People edit that file.
use serde_json::{Map, Value};
use std::{
    env, error, fmt, fs, io,
    path::{Path, PathBuf},
    process, thread,
    time::Duration,
};

const EXAMPLE: &str = include_str!("../../../config.example.json");
const HELP: &str = "Correct it, or delete it to start with the usual settings.";

/// config.json cannot be used as it is.
#[derive(Debug)]
pub struct ConfigError(String);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl error::Error for ConfigError {}

#[derive(Debug, Clone)]
pub struct Settings {
    pub home: PathBuf,
    pub league: String,
    pub character: String,
    pub build: String,
    pub planner: String,
    pub guide_build: String,
    /// Damage is averaged over these.
    pub skills: Vec<String>,
    /// Comma separated; Path of Building counts Barrage as if it were always active.
    pub disabled_skills: String,
    /// In exalted.
    pub budgets: Vec<f64>,
    /// Empty: the folder that the installer of Path of Building uses.
    pub pob_dir: String,
    /// Trade searches use the login made in Path of Building.
    pub trade_login: bool,
    /// 0.5: 2% effective hit pool is worth 1% damage.
    pub ehp_weight: f64,
}

/// The account whose public tabs are imported, as Name#1234; empty when none is set.
pub fn account(home: &Path) -> String {
    read(&home.join("config.json")).ok().and_then(|config| config.get("account")?.as_str().map(str::to_owned)).unwrap_or_default()
}

/// The folder of Path of Building: the one in POB_DIR, the chosen one, or where its installer puts it.
pub fn pob_install(chosen: &str) -> PathBuf {
    if let Some(folder) = [env::var("POB_DIR").unwrap_or_default(), chosen.to_owned()].into_iter().find(|folder| !folder.is_empty()) {
        return folder.into();
    }
    let places = [("APPDATA", ""), ("LOCALAPPDATA", "Programs"), ("ProgramFiles", "")];
    let mut found = places.iter().filter_map(|(root, below)| Some(PathBuf::from(env::var_os(root)?).join(below).join(crate::games::current::POB_INSTALL)));
    let usual = found.next().unwrap_or_default();
    if usual.is_dir() { usual } else { found.find(|folder| folder.is_dir()).unwrap_or(usual) }
}

impl Settings {
    /// The first start makes the file. A setting that is missing, as after an update, has its usual value.
    pub fn of(home: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let (home, path) = (home.as_ref(), home.as_ref().join("config.json"));
        let made = fs::create_dir_all(home.join("data")).and_then(|()| if path.exists() { Ok(()) } else { fs::write(&path, EXAMPLE) });
        made.map_err(|error| ConfigError(format!("{} cannot be made: {error}", path.display())))?;
        let mut values: Map<String, Value> = serde_json::from_str(EXAMPLE).expect("config.example.json holds settings");
        values.extend(read(&path)?.into_iter().filter(|(_, value)| !value.is_null()));
        let wrong = |name: &str, kind: &str| ConfigError(format!("{}: \"{name}\" has to be {kind}. {HELP}", path.display()));
        let text = |name: &str| values.get(name).map_or(Some(""), Value::as_str).map(str::to_owned).ok_or_else(|| wrong(name, "text in quotes"));
        let number = |name: &str| values[name].as_f64().ok_or_else(|| wrong(name, "a number"));
        let list = |name: &str, kind: &str| values[name].as_array().ok_or_else(|| wrong(name, kind));
        let (names, numbers) = ("a list of texts", "a list of numbers");
        Ok(Settings {
            league: text("league")?,
            character: text("character")?,
            build: text("build")?,
            planner: text("planner")?,
            guide_build: text("guide_build")?,
            skills: list("skills", names)?.iter().map(|s| s.as_str().map(str::to_owned)).collect::<Option<_>>().ok_or_else(|| wrong("skills", names))?,
            disabled_skills: text("disabled_skills")?,
            budgets: list("budgets", numbers)?.iter().map(Value::as_f64).collect::<Option<_>>().ok_or_else(|| wrong("budgets", numbers))?,
            pob_dir: text("pob_dir")?,
            trade_login: values["trade_login"].as_bool().ok_or_else(|| wrong("trade_login", "true or false"))?,
            ehp_weight: number("ehp_weight")?,
            home: home.into(),
        })
    }
}

pub fn read(path: &Path) -> Result<Map<String, Value>, ConfigError> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string());
    let value = text.and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|e| e.to_string()));
    match value {
        Ok(Value::Object(values)) => Ok(values),
        Ok(_) => Err(ConfigError(format!("{} has to hold settings between {{ and }}. {HELP}", path.display()))),
        Err(error) => Err(ConfigError(format!("{} cannot be read: {error}. {HELP}", path.display()))),
    }
}

/// At once or not at all; Windows refuses for a moment while another program reads the file.
pub fn write(path: &Path, values: &Map<String, Value>) -> io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".{}.tmp", process::id()));
    fs::write(&temp, serde_json::to_string_pretty(values)? + "\n")?;
    for _ in 0..39 {
        match fs::rename(&temp, path) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => thread::sleep(Duration::from_millis(50)),
            done => return done,
        }
    }
    fs::rename(&temp, path).inspect_err(|_| drop(fs::remove_file(&temp)))
}
