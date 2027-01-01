// SPDX-License-Identifier: AGPL-3.0-only
//! Where the files of the user are.
use std::{
    env,
    path::{Path, PathBuf},
};

pub const NAME: &str = "ExileKit";
const LEGACY_NAME: &str = "PoE2 Tools";
/// Beside the program: keep config.json, data and builds there too.
pub const PORTABLE: &str = "portable.txt";

/// The folder with config.json, data and builds: the one named in EXILEKIT_HOME, the source tree
/// when started from a build inside the repo, or as home_of() says.
pub fn home() -> PathBuf {
    crate::games::current::GAME.profile(root())
}

fn root() -> PathBuf {
    let chosen = ["EXILEKIT_HOME", "POE2_TOOLS_HOME"].iter().find_map(|key| env::var_os(key).filter(|c| !c.is_empty())).map(PathBuf::from);
    let program = env::current_exe().unwrap_or_default();
    let program_dir = program.parent().unwrap_or(Path::new(""));
    if chosen.is_none()
        && !program_dir.join(PORTABLE).exists()
        && let Some(root) = source_root(program_dir)
    {
        return root;
    }
    let local = env::var_os("LOCALAPPDATA").or_else(|| env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    home_of(chosen.as_deref(), program_dir, &local)
}

/// Returns the repository root when running an executable built inside the source tree.
pub fn source_root(program_dir: &Path) -> Option<PathBuf> {
    for ancestor in program_dir.ancestors() {
        if ancestor.join("config.example.json").is_file() && ancestor.join("Cargo.toml").is_file() {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

/// An installed app must not write beside its program, so its files are in the folder of the user, `local`.
pub fn home_of(chosen: Option<&Path>, program: &Path, local: &Path) -> PathBuf {
    match chosen {
        Some(chosen) => std::path::absolute(chosen).unwrap_or_else(|_| chosen.into()),
        None if program.join(PORTABLE).exists() => program.into(),
        None => {
            let current = local.join(NAME);
            let legacy = local.join(LEGACY_NAME);
            if !current.exists() && legacy.is_dir() { legacy } else { current }
        }
    }
}
