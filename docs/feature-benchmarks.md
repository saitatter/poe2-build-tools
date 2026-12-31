# Desktop feature benchmarks

Run `cargo run --locked -p exilekit-app --example features` from the workspace root.
The example uses bundled data, a temporary profile and synthetic map inputs. It
does not need the game, network access or a user profile.

## Local comparison

Windows, AMD Ryzen 7 9700X, Rust 1.100.1, workspace dev profile (opt-level 1).
The baseline was the in-progress root workspace before the page extraction and
algorithm changes. Both binaries used the same example and Cargo profile.
The table reports the median of three alternating before/after runs. Each run
warms up once and reports the median time per call over eleven batches.

| Operation | Calls per batch | Before | After | Time saved |
| --- | ---: | ---: | ---: | ---: |
| Parse the bundled Waystone catalog and generate search pieces | 5 | 268.90 us | 107.68 us | 60.0% |
| Filter modifiers for `damage` | 2000 | 3.048 us | 0.689 us | 77.4% |
| Trace Expedition walls on a sparse 1280 by 720 grid | 2 | 66.375 ms | 56.660 ms | 14.6% |

| Run | Catalog before / after (us) | Filter before / after (us) | Trace before / after (ms) |
| --- | ---: | ---: | ---: |
| 1 | 268.90 / 98.12 | 3.048 / 0.631 | 66.947 / 56.660 |
| 2 | 267.80 / 107.68 | 2.844 / 0.872 | 66.375 / 58.566 |
| 3 | 336.32 / 149.72 | 3.172 / 0.689 | 66.307 / 55.215 |

The catalog reuses normalized strings while choosing unique search fragments.
Filtering stores a lowercase copy of each name and line when the page loads.
The filtering measurement excludes that one-time cost. The catalog benchmark
covers `Known::read` only. Tracing skips the neighborhood scan for weak pixels
and avoids one full-size float buffer (3.52 MiB for this grid). Dense maps
may benefit less. These figures do not measure startup, rendering, screenshot
processing, live trade latency or total planning time.

## Correctness and follow-up

The wall test compares candidate masks with the full neighborhood filter.
The Waystone tests compare filter order, modifier identity and roll boundaries.
The remnant worker tests simulate cancellation and rate limiting. The Expedition
undo test moves the detonator after a brush edit and checks both undo steps.

For the next performance pass, measure remnant icon decoding during scrolling
and Stash grid repainting with a populated local tab. Compare identical inputs
before caching images. For further isolation, move shared focus and keyboard
routing behind page-specific handlers and test page changes with an active
field or drag. The current views still use GPUI's AppWindow context.
