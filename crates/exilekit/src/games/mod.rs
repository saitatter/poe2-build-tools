// SPDX-License-Identifier: AGPL-3.0-only
//! Game integrations are selected at compile time. Only Exile II is supported.
use std::path::PathBuf;

pub mod exile2;
pub use exile2 as current;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Game {
    Exile1,
    Exile2,
}

impl Game {
    /// Keep existing Exile II installations in place, including portable profiles.
    pub fn profile(self, root: PathBuf) -> PathBuf {
        match self {
            Self::Exile1 => root.join("games/exile1"),
            Self::Exile2 => root,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;
    use serde_json::json;

    #[test]
    fn separate_databases_keep_existing_settings() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        let key = root.join("data/options");
        store::save(&key, &json!({"league":"II"})).unwrap();
        assert_eq!(current::GAME.profile(root.clone()), root);
        let other = Game::Exile1.profile(root.clone()).join("data/options");
        assert!(!store::exists(&other).unwrap());
        store::save(&other, &json!({"league":"I"})).unwrap();
        assert_eq!(store::load(other).unwrap()["league"], "I");
        assert_eq!(store::load(key).unwrap()["league"], "II");
    }
}
