// SPDX-License-Identifier: AGPL-3.0-only
//! The official trade site and poe.ninja: what may be asked, what things cost, and what is learned from it. Searching never buys or messages anyone.
pub mod best_set;
pub mod check_set;
pub mod combos;
pub mod find_upgrades;
pub mod finish;
pub mod flasks;
pub mod history;
pub mod kinds;
pub mod listings;
mod market;
pub mod price_item;
mod rates;
pub mod report;
pub mod rolls;
pub mod rules;
pub mod sales;
pub mod search_item;
pub mod searches;
mod site;
pub mod trade_login;
pub mod uniques;
pub mod uses;
pub mod worth;

pub use kinds::{KINDS, Kind};
pub use listings::{clean, drawbacks, item_link, link, modifiers, mods, pob_text, quality, query_link, query_link_sorted, summary};
pub use market::{Listed, Market, Offer, Price, asking, base_query, by_text, category, searched, trial_key, unused, uses_left};
pub use rates::Stack;
pub use site::{Clock, Limits, Reply, Site, State, TRADE, Web, Wire, World};

use crate::store;
use std::fmt;

#[derive(Debug, Clone)]
pub enum Error {
    /// The site did not give an answer that can be used.
    Site(String),
    /// Nothing may be sent for so many more seconds.
    Limited {
        said: String,
        wait: f64,
    },
    /// What was asked for cannot be.
    Wrong(String),
    Store(String),
    /// The user does not want the rest any more.
    Stopped,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Error::Site(said) | Error::Limited { said, .. } | Error::Wrong(said) | Error::Store(said) => said,
            Error::Stopped => "stopped",
        })
    }
}

impl std::error::Error for Error {}

impl From<store::Error> for Error {
    fn from(error: store::Error) -> Self {
        Error::Store(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
