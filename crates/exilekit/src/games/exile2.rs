// SPDX-License-Identifier: AGPL-3.0-only
//! Path of Exile 2 installation names and trade routes.
use super::Game;
pub const GAME: Game = Game::Exile2;
pub const POB_INSTALL: &str = "Path of Building Community (PoE2)";
pub const POB_DOCUMENTS: &str = "Path of Building (PoE2)";
pub const TRADE: &str = "https://www.pathofexile.com/api/trade2";
const SEARCH: &str = "https://www.pathofexile.com/trade2/search/poe2";

fn component(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(char::from(b));
        } else {
            write!(out, "%{b:02X}").unwrap();
        }
    }
    out
}

pub fn search_api(league: &str) -> String {
    format!("{TRADE}/search/poe2/{}", component(league))
}

pub fn exchange_api(league: &str) -> String {
    format!("{TRADE}/exchange/poe2/{}", component(league))
}

pub fn history_path(league: &str) -> String {
    format!("/api/trade2/history/poe2/{}", component(league))
}

pub fn query_link(league: &str, query: &str) -> String {
    format!("{SEARCH}/{}?q={}", component(league), component(query))
}

pub fn result_link(league: &str, search: &str) -> String {
    format!("{SEARCH}/{}/{}", component(league), component(search))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trade_routes_encode_each_component_once() {
        let league = "A/B + %";
        assert_eq!(search_api(league), "https://www.pathofexile.com/api/trade2/search/poe2/A%2FB%20%2B%20%25");
        assert_eq!(exchange_api("Test"), "https://www.pathofexile.com/api/trade2/exchange/poe2/Test");
        assert_eq!(history_path(league), "/api/trade2/history/poe2/A%2FB%20%2B%20%25");
        assert_eq!(query_link("Test", "a&b/c"), "https://www.pathofexile.com/trade2/search/poe2/Test?q=a%26b%2Fc");
        assert_eq!(result_link("Hard Core", "abc"), "https://www.pathofexile.com/trade2/search/poe2/Hard%20Core/abc");
    }
}
