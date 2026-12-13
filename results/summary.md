# Benchmark summary

Mean ratios average the per-file ratios for positive `n_max`. Checker failures count rows with nonzero `ne_checker`, nonzero `A_ne` for A, or `valid_checker=false` for shelf. — indicates unavailable data.

| Source | Result | Files | Sum n_max | Sum result | Mean result / n_max | Max ms | Checker failures |
| --- | --- | --- | --- | --- | --- | --- | --- |
| bench_smoke.csv | final_n | 3 | 86 | 70 | 80.53% | 28597 | 0 |
| ab50.csv | A_n | 22 | 476 | 357 | 72.41% | — | 0 |
| ab50.csv | B_n | 22 | 476 | 394 | 82.33% | — | — |
| p1_host.csv | n | 1000 | 22508 | 15051 | 66.57% | 33.9599000000 | 0 |

## Per-file comparison

| File | n_max | Shelf | A | B | bench_smoke (ab) |
| --- | --- | --- | --- | --- | --- |
| set_000000.json | 35 | 25 | 29 | 30 | 29 |
| set_000020.json | 42 | 28 | 33 | 33 | 34 |
| set_000040.json | 9 | 5 | 7 | 7 | 7 |

## Source notes

- Missing D:\01_Workspaces\Hybrid-Periodic-to-Free-Nesting\results\bench_a_s0.csv
- Missing D:\01_Workspaces\Hybrid-Periodic-to-Free-Nesting\results\bench_ab_s0.csv
- Missing D:\01_Workspaces\Hybrid-Periodic-to-Free-Nesting\results\bench_ab_s8.csv
