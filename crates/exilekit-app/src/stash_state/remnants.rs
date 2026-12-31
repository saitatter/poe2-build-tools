// SPDX-License-Identifier: AGPL-3.0-only
//! Read a remnant once per request and update its prices while the list is visible.
use super::{ChoiceRow, Market, Ordering, Rates, RgbImage, StashEvent, StashState, mpsc, stash_icons};
use exilekit::trade;

impl StashState {
    pub(super) fn cancel_choices(&mut self) {
        self.ocr_seq += 1;
        self.ocr_latest.store(self.ocr_seq, Ordering::Release);
        self.follows_list = false;
        self.choices.hide();
    }

    pub(super) fn warm_ocr(&mut self) {
        if self.ocr_tx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel::<(u64, RgbImage)>();
        let ev_tx = self.ev_tx.clone();
        let settings = self.settings.clone();
        let icons_dir = self.icons_dir.join("remnants");
        let latest = self.ocr_latest.clone();
        let _ = std::thread::Builder::new().name("remnant-ocr".into()).spawn(move || {
            let mut reader = match exilekit::remnants::Reader::start() {
                Ok(r) => r,
                Err(err) => {
                    for (seq, _) in rx {
                        let _ = ev_tx.send(StashEvent::ChoicesRead { seq, rows: vec![], rates: Rates::new(), err: Some(err.clone()) });
                    }
                    return;
                }
            };
            let load_icon = |addr: &str| -> Option<String> {
                let path = stash_icons::item_picture(addr, &icons_dir, &stash_icons::download)?;
                Some(path.to_string_lossy().into_owned())
            };
            while let Ok((seq, shot)) = rx.recv() {
                if latest.load(Ordering::Acquire) != seq {
                    continue;
                }
                let cropped = exilekit::remnants::part_of(&shot);
                let high = f64::from(cropped.height());
                let res = (|| -> Result<(Vec<ChoiceRow>, Rates, Market), String> {
                    let lines = reader.lines(&cropped)?;
                    let mut market = Market::open(&settings).map_err(|e| e.to_string())?;
                    let ninja = market.ninja().map_err(|e| e.to_string())?;
                    let mut rates = Rates::new();
                    if let Ok(Some(d)) = market.divine() {
                        rates.insert("divine".into(), d);
                    }
                    if let Ok(Some(c)) = market.rate("chaos") {
                        rates.insert("chaos".into(), c);
                    }
                    let rows = exilekit::remnants::choices(&lines, &ninja, high)
                        .into_iter()
                        .map(|r| {
                            let is_gem = r.low.is_none() && exilekit::remnants::gem_of(&r.name).is_some();
                            ChoiceRow {
                                name: r.name,
                                count: r.count,
                                low: r.low,
                                high: r.high,
                                top: r.top.round() as i32,
                                edge: r.edge.round() as i32,
                                icon: None,
                                gathering: is_gem,
                            }
                        })
                        .collect();
                    Ok((rows, rates, market))
                })();
                match res {
                    Ok((mut rows, rates, mut market)) => {
                        let _ = ev_tx.send(StashEvent::ChoicesRead { seq, rows: rows.clone(), rates: rates.clone(), err: None });
                        enrich(
                            &mut rows,
                            || latest.load(Ordering::Acquire) == seq,
                            |row| {
                                let addr = if row.gathering {
                                    let (price, addr) = exilekit::remnants::gem_price(&mut market, &row.name)?;
                                    let count = f64::from(row.count.unwrap_or(1).max(1));
                                    row.low = price.map(|p| p * count);
                                    row.high = row.low;
                                    addr
                                } else {
                                    exilekit::remnants::picture_address(&mut market, &row.name)?
                                };
                                if latest.load(Ordering::Acquire) == seq {
                                    row.icon = load_icon(&addr);
                                }
                                Ok(())
                            },
                            |rows| {
                                let _ = ev_tx.send(StashEvent::ChoicesRead { seq, rows: rows.to_vec(), rates: rates.clone(), err: None });
                            },
                        );
                    }
                    Err(err) => {
                        let _ = ev_tx.send(StashEvent::ChoicesRead { seq, rows: vec![], rates: Rates::new(), err: Some(err) });
                    }
                }
            }
        });
        self.ocr_tx = Some(tx);
    }
}

// Publish gem prices immediately. Batch icon-only updates until the next price or the end.
fn enrich(rows: &mut [ChoiceRow], active: impl Fn() -> bool, mut lookup: impl FnMut(&mut ChoiceRow) -> trade::Result<()>, mut publish: impl FnMut(&[ChoiceRow])) {
    let mut dirty = false;
    for i in 0..rows.len() {
        if !active() {
            return;
        }
        let row = &mut rows[i];
        if let Err(trade::Error::Limited { .. }) = lookup(row) {
            for pending in &mut rows[i..] {
                pending.gathering = false;
            }
            dirty = true;
            break;
        }
        if row.gathering {
            row.gathering = false;
            if !active() {
                return;
            }
            publish(rows);
            dirty = false;
        } else {
            dirty |= row.icon.is_some();
        }
    }
    if dirty && active() {
        publish(rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn gem() -> ChoiceRow {
        ChoiceRow { name: "Gem".into(), count: None, low: None, high: None, top: 0, edge: 0, icon: None, gathering: true }
    }

    #[test]
    fn rate_limit_stops_lookups_and_clears_pending_prices() {
        let mut calls = 0;
        let mut updates = 0;
        enrich(
            &mut [gem(), gem(), gem()],
            || true,
            |row| {
                calls += 1;
                if calls == 1 {
                    row.low = Some(5.);
                    Ok(())
                } else {
                    Err(trade::Error::Limited { said: "wait".into(), wait: 60. })
                }
            },
            |rows| {
                updates += 1;
                assert_eq!(rows[0].low, Some(5.));
                assert_eq!(rows.iter().filter(|r| r.gathering).count(), if updates == 1 { 2 } else { 0 });
            },
        );
        assert_eq!((calls, updates), (2, 2));
    }

    #[test]
    fn cancellation_during_lookup_discards_results() {
        let active = Cell::new(true);
        let mut calls = 0;
        enrich(
            &mut [gem(), gem()],
            || active.get(),
            |_| {
                calls += 1;
                active.set(false);
                Ok(())
            },
            |_| panic!("late result"),
        );
        assert_eq!(calls, 1);
    }

    #[test]
    fn late_prices_cannot_reopen_a_closed_list() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = StashState::open(exilekit::config::Settings::of(dir.path()).unwrap());
        let seq = state.ocr_seq;
        state.follows_list = true;
        state.choices.visible = true;
        state.toggle_price_check();
        state.ev_tx.send(StashEvent::ChoicesRead { seq, rows: vec![gem()], rates: Rates::new(), err: None }).unwrap();
        state.tick();
        assert!(!state.choices.visible && !state.follows_list);
        assert_ne!(seq, state.ocr_latest.load(Ordering::Acquire));
    }
}
