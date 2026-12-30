//! Where the files of the user are.
use std::{
    env,
    path::{Path, PathBuf},
};

pub const NAME: &str = "PoE2 Tools";
/// Beside the program: keep config.json, data and builds there too.
pub const PORTABLE: &str = "portable.txt";

/// The folder with config.json, data and builds: the one named in POE2_TOOLS_HOME, or as home_of() says.
pub fn home() -> PathBuf {
    let chosen = env::var_os("POE2_TOOLS_HOME").filter(|c| !c.is_empty()).map(PathBuf::from);
    let program = env::current_exe().unwrap_or_default();
    let local = env::var_os("LOCALAPPDATA").or_else(|| env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    home_of(chosen.as_deref(), program.parent().unwrap_or(Path::new("")), &local)
}

/// An installed app must not write beside its program, so its files are in the folder of the user, `local`.
pub fn home_of(chosen: Option<&Path>, program: &Path, local: &Path) -> PathBuf {
    match chosen {
        Some(chosen) => std::path::absolute(chosen).unwrap_or_else(|_| chosen.into()),
        None if program.join(PORTABLE).exists() => program.into(),
        None => local.join(NAME),
    }
}
