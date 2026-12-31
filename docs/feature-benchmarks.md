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

## Remnants and Stash

Run `cargo run --locked -p exilekit-app --example repaint`. The comparison
uses the same example on the original code and after caching. Each run
warms up once and takes the median of 11 batches. The figures below are the
medians of three alternating pairs on the same machine and dev profile.

| Render request | Calls per batch | Before | After | Time saved |
| --- | ---: | ---: | ---: | ---: |
| Scroll eight Remnant rows at 2560 by 1440 | 5 | 15.082 ms | 12.300 ms | 18.4% |
| Change the filter on 144 Stash items | 2 | 50.413 ms | 4.264 ms | 91.5% |
| Repeat an identical Stash request | 2 | 50.721 ms | <0.001 ms | Reused frame |

The scroll case uses eight generated 96 by 96 PNG files. It includes the
full overlay paint in memory and excludes OCR, the network and Windows
compositing. The cache holds up to 64 thumbnails and clears when the list
closes. The Stash case alternates between all and no matches. Reloading a
tab invalidates its fitted background. An unchanged request returns before
rasterization, below the precision of the printed timings.

## Desktop process

From PowerShell on Windows, run the following commands.

```powershell
cargo build --locked --bins
./tools/bench_desktop.ps1 -Page stash -Runs 3 -Seconds 10
./tools/bench_desktop.ps1 -Page waystones -Runs 3 -Seconds 1
```

The script uses a new home, temporary directory and instance port per launch.
It measures elapsed time until Windows reports a responsive main window,
then waits three seconds before sampling idle CPU. CPU is process time divided
by elapsed time, expressed as a percentage of one logical core. Working set
is resident memory and private bytes are private committed memory. Both are
sampled at the end of the interval. Use the longer Stash interval for CPU.
These measurements exclude Path of Building, existing profiles and live gameplay.
Window readiness does not guarantee that the first GPUI frame has finished.

The following medians cover three alternating launches per build and page,
using the original build and the renamed ExileKit build. The baseline uses
its original home variable. Both run with empty profiles.

| Metric | Before | After |
| --- | ---: | ---: |
| Stash startup | 242 ms | 239 ms |
| Stash working set | 78.21 MiB | 81.16 MiB |
| Stash private bytes | 89.72 MiB | 88.89 MiB |
| Stash idle CPU, one core | 2.342% | 2.342% |
| Waystones startup | 222 ms | 234 ms |
| Waystones working set | 75.33 MiB | 68.00 MiB |
| Waystones private bytes | 84.69 MiB | 77.37 MiB |

Waystones opens without allocating the Stash grid and used about 7 MiB
less memory in this comparison. Stash resident memory increased by 2.95 MiB.
Startup varied from 226 to 257 ms on Stash and from 220 to 308 ms on
Waystones across both builds. Idle CPU varied from 1.405% to 7.955% of one
core. The samples do not establish a general startup or CPU improvement.
