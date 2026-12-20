# Recon performance investigation (worst 3 days of a production-like dataset)

Branch cut from `main` at `dd07e7b`. Experiment code: quality is not the goal, identical outcomes
are. Every optimisation is its own commit so it can be read alone.

The dataset is a private merchant dataset and is not part of this repository. Accounts, rules and
flows are named here by their role: `Orders` (the merchant's order system), `Gateway` (payment
gateway), `PSP Settlement`, `PSP Payout`, `Card Export`, `Bank`.

## 1. Setup

### Benchmark

One command reruns the whole thing from an identical backlog and compares the outcome with a
reference run:

```
perf/bench.sh <label> [binary] [reference_db]
```

It copies the template database (`CREATE DATABASE ... TEMPLATE recon_perf_tpl`), starts the backend
on it, drains the recon processor, then the linking processor, then the flow processor (one after
the other, so each phase is timed alone and results are deterministic), and finally diffs an
ID-independent snapshot of the result against the reference run (`perf/compare.sh`).

Scripts in `perf/` (no secrets or data; secrets are read from `config/test.toml`):

| script | purpose |
|---|---|
| `env.sh` | paths, ports, psql helper; everything can be overridden in the environment |
| `dataset.example.sh` | template for `dataset.local.sh` (not committed): which file goes to which ingestion |
| `build_template.sh <db>` | fresh DB, apply a profile's configuration with the configurator, upload the files, wait for staging |
| `run.sh <tpl> <db> [label]` | clone template, drain recon / linking / flows, time each phase, CPU of app and Postgres |
| `snapshot.sh`, `compare.sh` | canonical outcome snapshot and diff between two runs |
| `check_flows.py` | recomputes the flow graph independently and checks the stored flows against it |
| `per_entry.py` | cost model: units, mean/p50/p95 per unit, share, cost per unit over the run |
| `bench.sh` | the one-command benchmark: run + compare + cost model |

### Dataset: worst 3 consecutive days

The three consecutive days of the order system with the most rows in one month of files, plus every
file their transactions need to match: gateway payments, refunds and payouts, the PSP settlement
batches those payments settle in, PSP external settlement, payout reports, card exports and bank
statements. 69 uploads.

Pending staging entries in the template (142,852 total):

| account | transaction | confirmation |
|---|---:|---:|
| PSP Settlement | 51,076 | 51,070 |
| Gateway | 13,459 | 13,587 |
| Orders | 13,127 | - |
| PSP Payout | 149 | 144 |
| Card Export | 96 | 96 |
| Card Export BankTransfer | 10 | 10 |
| PSP Payout BankTransfer | 5 | 5 |
| Bank | - | 18 |

Upload to staging (ingestion + transformation of all 69 files): **45 s**. This is small next to the
processors, so it is not optimised here.

Machine: Apple M1 Pro (8P+2E cores), 16 GB, macOS; Postgres 17.10 (Homebrew, default settings:
shared_buffers 128 MB, fsync and synchronous_commit on); release build
(`CARGO_PROFILE_RELEASE_DEBUG=line-tables-only cargo build --release --bin recon`), log level INFO,
default bb8 pool (10 connections).

## 2. Unmodified main does not finish this benchmark correctly

Run A (`recon-00-baseline`, unmodified `dd07e7b`, release) processed 142,484 of 142,852 entries in
about 2,950 s and then wedged:

- An PSP Payout confirmation matched the `psp_settlement_payout` (many_single,
  `incremental_while_expected`) group for one batch/hour bucket, which had grown to **22,845
  entries**. Matching evolves the transaction, which first archives every entry of the old version.
- `discard_transaction_with_entries_and_expectations` archives them with `try_join_all` on one
  connection, and each `Entry::discard_entry_by_id` opens its own savepoint. The savepoints nest one
  per entry, every subtransaction takes a lock, and at ~22k Postgres fails with **out of shared
  memory** (`max_locks_per_transaction` = 64, the default).
- After the error the connection went back to the pool still inside the outer transaction
  (`idle in transaction` in `pg_stat_activity`). Every later entry processed on that connection was
  written into that transaction and never committed: the processor saw no pending entries, other
  sessions saw 367 still pending, and a restart loses the work.

This is a correctness bug in main for any many_single group larger than a few thousand entries on
default Postgres settings, independent of performance. The benchmark therefore uses **main + one
minimal fix** (commit `a66c1fe`: archive the entries one after another; same statements, same
transaction) as the baseline and as the reference outcome. How to fix it properly in main: never run
`conn.transaction` futures concurrently on one connection (`try_join_all` over savepoint-opening
calls); archive a transaction's entries with one set-based `UPDATE ... WHERE id = ANY(...)` and one
balance adjustment per account (see the iterations below).

Main's own per-entry costs up to the wedge (`per_entry.py db`, gap between consecutive processed
staging versions; it includes everything the processor does per entry):

| group | units | mean ms | p50 | p95 | total s | share |
|---|---:|---:|---:|---:|---:|---:|
| PSP Settlement transaction | 51,076 | 32.98 | 22.64 | 84.47 | 1,684.7 | 57.0% |
| PSP Settlement confirmation | 50,420 | 16.38 | 14.23 | 27.59 | 825.7 | 27.9% |
| Gateway confirmation | 13,114 | 11.09 | 7.67 | 24.63 | 145.4 | 4.9% |
| Orders transaction | 13,122 | 9.68 | 4.41 | 28.98 | 127.0 | 4.3% |
| Gateway transaction | 13,059 | 7.61 | 6.12 | 13.85 | 99.3 | 3.4% |
| PSP Payout confirmation | 79 | 775.56 | 54.85 | 360.03 | 61.3 | 2.1% |
| manual reviews (all accounts) | 1,535 | ~7 | | | 11.2 | 0.4% |

Cost per entry is not constant. Mean ms per entry by tenth of the run:

| tenth | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| PSP Settlement transaction | 15.4 | 15.6 | 31.0 | 36.4 | | | 69.3 | 88.4 | 70.0 |
| PSP Settlement confirmation | 8.9 | 11.6 | | 20.9 | 14.3 | 24.0 | 23.3 | | 31.0 |

So the linear model `time = entries x time per entry` does not hold for PSP Settlement: its
transactions get ~6x slower as the run goes on, and its confirmations ~3x slower. The many_single
groups of `psp_settlement_payout` reach 13.8k-22.8k entries each, and the append path does work
proportional to the group size on every append (it reads the whole transaction row including the
`entry_ids` array, scans every entry of the transaction to find the first pending source, and
rewrites the whole `entry_ids` array).

## 3. The system as a model

### Units of work per processor

| processor | unit | count in this benchmark |
|---|---|---:|
| recon | pending staging entry | 142,852 |
| linking | entry with `linking_status = pending` (every entry ever created, every version) | ~357k at the end of recon in run A |
| flows | entry_link with `flow_status = pending` | (filled in from the reference run) |

### Lanes (parallel-recon, PR #63)

A lane key is (account, role). Every rule joins its source account's Transaction key with its target
account's Confirmation key, and keys sharing a rule are merged transitively. For the benchmark profile:

| lane | keys | pending entries | share |
|---|---|---:|---:|
| L1 | Gateway txn, PSP Settlement conf, PSP Settlement txn, PSP Payout conf, Card Export conf | 115,845 | 81.1% |
| L2 | Orders txn, Gateway conf | 26,714 | 18.7% |
| L3 | PSP Payout txn, PSP Payout BankTransfer conf | 154 | 0.1% |
| L4 | PSP Payout BankTransfer txn, Card Export BankTransfer txn, Bank conf | 33 | 0.0% |
| L5 | Card Export txn, Card Export BankTransfer conf | 106 | 0.1% |

What ties L1 together: `gateway_psp_settlement` (Gateway txn -> PSP conf) and
`gateway_payouts_psp_payout` (Gateway txn -> PSP Payout conf) share the Gateway txn key;
`psp_settlement_payout` (PSP txn -> PSP Payout conf) shares the PSP Payout conf
key; `psp_external_to_card` adds Card Export conf. Without `gateway_payouts_psp_payout` the lane would
split into {Gateway txn, PSP conf} (64.5k) and {PSP txn, PSP Payout conf, Card Export conf} (51.3k).
So with lanes, recon time is bounded below by L1: at most a 1.23x gain on this data with the current
rules, 2.2x if the payout rule's shared target did not join the lanes. Lanes alone cannot reach 20%;
the cost per entry in L1 (PSP Settlement) has to come down.

### Entry-count lever (needs a business decision; not in the main speedup chain)

Every `Settled` row of the PSP settlement files (12,740 rows) carries all three fees (interchange,
markup, scheme), and each fee becomes its own transaction entry and its own confirmation entry, so
one settled payment is 8 staging entries. Of the 142,852 pending entries, 101,920 come from these
rows.

| option | PSP settled-row entries | change in total entries |
|---|---:|---:|
| today: payment + 3 fees, each as txn and conf | 101,920 | - |
| merge the 3 fees into one fee entry at transformation | 50,960 | -50,960 (-36%) |
| fold fees into one net amount per payment | 25,480 | -76,440 (-54%) |

Because PSP Settlement entries are also the most expensive ones (and their cost grows with group
size), merging fees would cut recon time by more than the 36% entry reduction. It changes the output
(fewer entries, fee breakdown lost or moved to metadata), so it is reported separately.

## 4. Baseline B1: main + sequential archive (`a66c1fe`), release, probes off

Reference outcome for every later run: `recon_perf_ref` (its snapshot is kept in
`$WORK/recon_perf_ref.snap`; the database itself was dropped for disk space).

### Recon: 4,217.5 s (70.3 min)

- App CPU 960 s, Postgres CPU 472 s. The other ~2,800 s of wall time are round trips and I/O waits:
  the processor is one sequential loop, so every statement's latency adds up.
- Postgres fetched 854M tuples for 142,852 staging entries, about 6,000 tuples per entry.
- 366 entries stay pending at the end (no counterpart in the slice); they are the same in every run.

| group | units | mean ms | p50 | p95 | total s | share |
|---|---:|---:|---:|---:|---:|---:|
| PSP Settlement transaction | 51,076 | 40.7 | 35.7 | 92.3 | 2,081 | 49.3% |
| PSP Settlement confirmation | 50,420 | 23.5 | 21.0 | 42.2 | 1,184 | 28.1% |
| PSP Payout confirmation | 98 | 4,521 | 71 | 625 | 443 | 10.5% |
| Gateway confirmation | 13,114 | 15.3 | 14.2 | 24.4 | 201 | 4.8% |
| Gateway transaction | 13,059 | 13.1 | 10.4 | 25.1 | 170 | 4.0% |
| Orders transaction | 13,122 | 8.9 | 7.2 | 17.1 | 117 | 2.8% |
| everything else | 2,012 | | | | 21 | 0.5% |

Mean ms per entry by tenth of the run:

| tenth | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| PSP Settlement transaction | | 14.1 | 26.3 | 50.2 | 60.1 | | | 83.7 | 72.1 | |
| PSP Settlement confirmation | | 14.2 | 13.0 | | 17.1 | 22.8 | 33.7 | 42.0 | 26.9 | |
| PSP Payout confirmation | | | | | | | | | 1,133 | 5,619 |

Where it goes:

- **PSP Settlement transactions (49%) get 6x slower during the run.** They append to many_single
  groups of `psp_settlement_payout` that reach 13.8k-22.8k entries. Every append looks up the
  first pending source entry and the expected entry of the group with only a
  `(logical_transaction_id, version)` index, so each lookup reads every entry of the group. EXPLAIN on
  a 17,134-entry group: 5,946 pages, 694 ms for one lookup. Every append also reads the transaction
  row with its whole `entry_ids` array (~400 KB at 22k entries) and writes it back.
- **PSP Payout confirmations (10.5%) are 98 units, one of which takes 271 s.** Matching
  the group evolves the transaction: each of the 22,845 entries is archived with its own savepoint,
  UPDATE and account-balance UPDATE, and updating the same `account` row 22k times in one transaction
  gets slower with every update (each update has to step over all earlier row versions), so the
  cost grows quadratically.
- **PSP Settlement confirmations (28%)** grow 3x as their search tables fill.

### Linking: does not finish

After recon, 395,705 entries have `linking_status = pending` (every entry version ever written). The
linking processor's poll query (pending entries ordered by `created_at, id`) runs a 460 ms
sequential scan and sort each time, because the existing partial index does not cover the ordering.
Measured drain rate: 2.45 entries/s, about 45 hours for the backlog. B1's linking was stopped after a
400 s window. Flows were not reached.

## 5. Baseline B2: same binary with probes on (per-step and per-statement breakdown)

Recon 4,449 s (+5.5% over B1: probe overhead and run-to-run noise together), outcome **identical** to
B1 in every snapshot file. So run-to-run noise plus probes is within ~5%; differences below that are
not findings.

**Recon is bound by the number of SQL round trips, not by computation.** 95% of the per-entry time
(4,101 s of 4,297 s) is spent waiting for SQL statements. The processor issues **7.83M statements for
142,852 entries, 55 per entry**, averaging 0.52 ms each (one entry at a time, so every round trip
adds directly to wall time).

Per step of an entry (sum over all entries):

| step | seconds | share |
|---|---:|---:|
| 8 write (the DB transaction that applies the result) | 2,560 | 60% |
| 7 create context (searches, reads of the group) | 1,229 | 29% |
| 3 find metadata schema / 2 find transformation config | 171 | 4% |
| 6 prep, 5 rule orchestration, 4 duplicate check | 319 | 7% |

Top statements:

| statement | count | seconds | what it is |
|---|---:|---:|---|
| `SELECT entry ...` (several shapes) | 229,723 | 789 | mostly the two many_single append lookups without a fitting index |
| `UPDATE transaction SET entry_ids = ?` | 51,168 | 555 | many_single append rewrites the whole `entry_ids` array (10.9 ms avg) |
| `UPDATE account SET balance += ?` | 752,129 | 515 | one per entry written or archived, 5.3 per staging entry |
| `pool get` + `SELECT 1` | 1,935,578 | 304 | bb8 tests every connection on checkout; 13.5 checkouts per staging entry |
| `UPDATE search_duplicate SET status` | 521,979 | 179 | one per entry written or archived |
| `UPDATE staging_entry` / `INSERT staging_entry` | 142,852 each | 229 | once per entry, necessary |
| `INSERT entry` | 141,252 | 132 | |
| `UPDATE entry SET status = archived` + its savepoints | 254,080 (+508k savepoint statements) | 190 | per-entry archive inside evolve |
| `SELECT metadata_schema` / `transformation_config` | 284,059 each | 171 | config re-read for every entry, twice |
| `SAVEPOINT` / `RELEASE` (all) | 1.1M | 128 | |

Per unit:

- PSP Settlement transaction (append to a many_single group): create context 19.2 ms + write
  19.2 ms. The write is dominated by the `entry_ids` rewrite; the context by the two entry lookups.
- PSP Settlement confirmation (Gateway txn <- PSP conf, single_many): write 17.4 ms. Every
  confirmation evolves the Gateway transaction: archive all its entries one by one (savepoint, UPDATE,
  account UPDATE, search_duplicate UPDATE each), then insert the new version's entries, again with one
  account UPDATE and one search_duplicate UPDATE per entry.
- PSP Payout confirmation: 98 units, 430 s of write, one unit 272 s (22,845-entry evolve).

Linking timeboxed at 300 s (still the seq-scan poll, 3.0 entries/s); flows not reached.

## 6. Iteration 1: two indexes (no code change)

`perf/sql/01_entry_txn_account_status_index.sql` (the many_single append lookups) and
`perf/sql/02_entry_linking_pending_order_index.sql` (the linking poll), on the B1 binary, probes on.
Both are in the migrations of commits `643052e` and `19064b8`.

| phase | B2 (baseline, probes) | i1 | change |
|---|---:|---:|---:|
| recon | 4,449 s | 3,718 s | -16% |
| linking | ~45 h (2.5-3 entries/s, extrapolated) | 3,396 s | finishes |
| flows | not reached | ~6 h (14 entry links/s, extrapolated; stopped after 300 s) | |

Outcome: recon results identical to B1. Linking finished for the first time, so its results
(`08_linking_status`, `09_entry_links`) became the linking reference (`recon_perf_refl.snap`).

What changed in recon:

- `SELECT entry` statements: 789 s -> 95 s; Postgres tuples fetched 844M -> 49M; Postgres CPU 664 s
  -> 91 s. The append lookups are now index range scans.
- PSP Settlement transaction (append): create context 19.2 -> 4.7 ms. Its write is unchanged
  (17.6 ms): the `entry_ids` rewrite (10 ms) is still there.
- Now the biggest group is **PSP Settlement confirmation (41%)**, the single_many evolve of the
  Gateway transaction, 20.7 ms per write, dominated by per-entry statements (account, search_duplicate,
  archive + savepoints).
- App CPU stays at ~1,090 s: about 30% of recon wall time is now CPU in the app, not the database.

Linking (395,713 entries, 8.6 ms average, every entry version ever written, archived ones included):

| step | seconds | per entry |
|---|---:|---:|
| 8 write (entry_link, link key, entry update in one DB transaction) | 1,263 | 4.1 ms |
| 2 find transaction (reads the whole row, `entry_ids` included) | 536 | 1.4 ms |
| pool get + `SELECT 1` (6.3 checkouts per entry) | 524 | 1.3 ms |
| poll for the next pending entry (batch of 1) | 493 | 1.2 ms |
| 4/5/6 transformation config, metadata schema, link configs (same rows every time) | 679 | 1.7 ms |
| 7 create context (search link keys) | 229 | 0.8 ms |

Linking is CPU heavy in the app: 1,288 s of app CPU for 3,396 s.

Flows (314,732 pending entry links): ~40 ms per entry link, almost all of it in
`EntryLink::list_transaction_edges` (29 of 30 samples of `pg_stat_activity`). Every entry link walks
the flow graph upstream to its anchors and back downstream, one edge query per depth, and the query
is built with `into_boxed`, so it is planned again every time (5 ms planning, 12 ms execution on this
data). At this rate flows alone would take ~6 hours.

## 7. Iteration 2: fewer round trips per entry

Changes (one commit each):

| commit | change | targets |
|---|---|---|
| `2825af9` | archive an evolved transaction's entries set-based: one UPDATE per original status, one account UPDATE per account, one search_duplicate UPDATE per status; inserting a version's entries also updates each account once | evolve paths (single_many confirmations, the 22k PSP Payout evolve) |
| `30dc650` | bb8 `test_on_check_out(false)`: no `SELECT 1` on every pool checkout | 1.9M extra round trips in recon, 2.5M in linking |
| `94f7f5c` | many_single append no longer rewrites `entry_ids`; many_single evolve reads the version's entries by `(transaction_id, version)` | PSP Settlement transactions |
| `f9217d8` | 30 s in-process cache of transformation configs, metadata schemas and link configs | the same few rows read for every entry |
| `799c076` | linking reads only `rule_id, profile_id` of the transaction; linking and flows poll 50 at a time (processed one by one, in order) | linking |

| phase | B2 | i1 | i2 |
|---|---:|---:|---:|
| recon | 4,449 s | 3,718 s | **1,787 s** |
| linking | ~45 h | 3,396 s | **793 s** |
| flows | - | ~40 ms/link | ~76 ms/link (stopped after 900 s; see below) |

Outcome: identical to the reference for recon and linking (every snapshot file). `entry_ids` of every
live transaction at the end of the run still lists exactly its version's entries (all groups have
evolved by then); during the run, an Expected many_single transaction's `entry_ids` lists only its
first entries.

Recon, per entry: 4.36M statements (30.5 per entry, was 55), 1,448 s of 1,700 s in SQL.

| group | B2 ms/entry | i2 ms/entry | i2 total |
|---|---:|---:|---:|
| PSP Settlement confirmation (single_many evolve of the Gateway txn) | 25.9 | 18.6 | 936 s (52%) |
| PSP Settlement transaction (many_single append) | 43.5 | 7.4 | 375 s (21%) |
| Gateway confirmation | 15.1 | 15.7 | 206 s (12%) |
| Gateway transaction | 12.1 | 11.6 | 151 s (8%) |
| Orders transaction | 8.6 | 6.1 | 80 s (4%) |
| PSP Payout confirmation | 4,462 (max 275 s) | 236 (max 10 s) | 23 s (1%) |

The PSP Settlement transaction cost is now flat over the run (8.8 ms in the third tenth, 6.9 ms in
the last); in B2 it grew from 21 to 85 ms.

Linking, per entry: 2.0 ms (was 8.6), 7.5 statements. Mostly the write transaction (1.85 ms):
entry_link insert, link key insert and update, entry update, BEGIN/SAVEPOINT/RELEASE/COMMIT.

Flows are now the largest phase by far: 11,705 entry links in 900 s (13/s, 76 ms each; ~6.5 h for
the 315k links). The probe flush on stop gives the breakdown: 96% is
`EntryLink::list_transaction_edges`, 5 calls per link, 14.7 ms each, and it is Postgres CPU (820 s
of Postgres CPU in the 900 s window): each link walks its whole flow graph, and walking through the
22k-entry many_single group reads the entry_links of all its entries every time.

## 8. Iteration 3: flow-graph edges read once per batch

Changes (`85fa685`): the flow processor keeps the flow-graph edges it has read during a batch (now
500 entry links) and reuses them for the rest of the batch; the edge query is unboxed so its prepared
statement is cached; the list-by-ids lookups of transformation configs, metadata schemas, rules and
rule accounts that recon makes per entry are cached like the single lookups.

| phase | B2 | i2 | i3 |
|---|---:|---:|---:|
| recon | 4,449 s | 1,787 s | **1,260 s** |
| linking | ~45 h | 793 s | 1,014 s (noise, see below) |
| flows | ~6 h (i1 rate) | ~6.5 h (13 links/s) | **1,331 s** (237 links/s) |
| total | | | **3,605 s** |

Outcome: recon and linking identical to the reference. Flows finished for the first time: 12,764
`Orders → Bank` transaction flows, all 314,992 entry links processed. There is no baseline flow
result to compare with (main's flows would take ~6 h on this data), so from the next run on
`perf/check_flows.py` recomputes the complete paths of the final flow graph from scratch, in SQL and
Python independent of the processor, and checks that the stored flows are exactly those.

Recon: 3.80M statements (26.6 per entry). The cached config lists removed ~570k statements (-29%).

Linking got 28% slower with the same code (every statement ~25% slower). The machine was not idle:
the developer's editor (rust-analyzer) re-indexes whenever the source changes, at up to 65% of a core.
So differences of this size between runs are noise.

Flows: 4.2 ms per entry link: edge queries 595 s (361k calls, 1.6 ms), the write transaction 395 s
(an UPDATE of the link's flow status, even when nothing changed), finding the confirmation entry
114 s, stored paths 85 s, listing flow configs 84 s.

## 9. Iteration 4: batch work in recon and flows

Changes: recon polls 50 staging entries at a time (processed one after another, in poll order) and
caches the accounts' configuration (`c9d48e2`); flows read a batch's confirmation entries in one
query, mark links whose processing changes no flow processed with one UPDATE at the end of the
batch, and cache flow configs (`88695c0`).

| phase | B2 | i3 | i4 |
|---|---:|---:|---:|
| recon | 4,449 s | 1,260 s | 1,274 s |
| linking | ~45 h | 1,014 s | 1,085 s |
| flows | ~6 h | 1,331 s | **462 s** |
| total | | 3,605 s | **2,821 s** |

Outcome: identical to the reference for recon and linking. Flows: 12,764 stored flows, exactly the
complete paths of the recomputed final graph (`check_flows.py`: missing 0, extra 0), and the same
count and payload size as i3.

Recon removed another 400k statements (3.40M, 23.8 per entry; account SELECT and the per-entry
poll are gone), but its wall time did not move: every statement got slower. During this run the
machine was busy with the developer's browser, editor and window server, and `kernel_task` was at ~90%
(thermal throttling). Statement counts are the robust measure across runs here; wall times carry
roughly ±10-25% of noise from the machine.

Flows: 1.3 ms per link, of which the edge query is still 303 s (360k calls): each link's walk to
its anchors starts from its own confirmation transaction, which no other link has walked yet.

## 10. Iteration 5: no savepoints inside a transaction

Changes: a `conn.transaction` opened inside a transaction no longer opens a savepoint (`55caf29`);
and an experiment that walked the whole flow batch upstream at once before processing it
(`b1871ce`, reverted in `a8c3900`: it walked past the anchors and through the large group for every
batch, so flows got slower, 607 s against 462 s).

| phase | B2 | i4 | i5 |
|---|---:|---:|---:|
| recon | 4,449 s | 1,274 s | **1,147 s** |
| linking | ~45 h | 1,085 s | **824 s** |
| flows | ~6 h | 462 s | 607 s (the reverted experiment) |
| total | | 2,821 s | 2,583 s |

Outcome: identical to the reference for recon and linking; flows match the recomputed graph.

Recon: 2.81M statements, **19.7 per entry** (B2: 55). The 589k SAVEPOINT/RELEASE statements are
gone. The largest single statement is now the account balance UPDATE: 461k, 3.2 per staging entry,
106 s, always on the same 8 account rows.

## 11. Iteration 6 and the final run

Change: account balance deltas are collected for the whole database transaction and written once
per account, in account-id order, just before it commits (`40b728b`). Account UPDATEs went from
461k to 282k; recon statements from 2.81M to 2.63M (18.4 per entry).

Final run (`final`): the i6 binary with probes off. Outcome identical to the reference for recon and
linking; flows match the recomputed graph.

| run | recon | linking | flows | total |
|---|---:|---:|---:|---:|
| i6 (probes on) | 1,147 s | 1,064 s | 569 s | 2,780 s |
| final (probes off) | 1,265 s | 1,234 s | 585 s | 3,089 s |

The final run was slower than i6 although it had no probes: the machine was in use throughout
(browser, window server, editor re-indexing, `kernel_task` throttling). Over the last four runs of
nearly the same code recon took 1,147-1,274 s and linking 824-1,234 s. Treat ±15% between two runs
as noise; statement counts are the stable measure.

## 12. Before and after

| phase | before (main + archive fix) | after | after / before |
|---|---:|---:|---:|
| recon | 4,217 s (B1; 4,449 s with probes) | 1,147-1,265 s | **26-30%** |
| linking | ~161,000 s (45 h: 2.45 entries/s, measured) | 824-1,234 s | **0.5-0.8%** |
| flows | ~23,000 s (6.4 h: 13.5 links/s, measured in i1/i2) | 462-585 s | **2-2.5%** |
| total, recon to flows | ~188,000 s (52 h) | 2,780-3,089 s | **1.5-1.6%** |

Unmodified main does not finish at all on this data (section 2).

### Where the time went, before and after

Recon, per staging entry:

| | B2 (before) | i6 (after) |
|---|---:|---:|
| SQL statements per entry | 55 | 18.4 |
| ms per entry (mean) | 31 | 8.0 |
| share of time in SQL round trips | 95% | 84% |
| PSP Settlement confirmation | 25.9 ms, 1,303 s | 12.1 ms, 612 s (53%) |
| PSP Settlement transaction | 43.5 ms, growing 21 -> 85 ms | 4.8 ms, flat, 244 s (21%) |
| PSP Payout confirmation | 437 s (one unit 275 s) | 26 s (largest unit 11 s) |
| Gateway confirmation / Gateway txn / Orders | 198 / 158 / 113 s | 124 / 75 / 56 s |

Statements that disappeared or shrank in recon (counts for the whole run):

| statement | before | after | how |
|---|---:|---:|---|
| `pool get` + `SELECT 1` | 1,935,578 | 0 | `test_on_check_out(false)` |
| `SAVEPOINT` / `RELEASE` | 1,097,392 | 0 | set-based archive; no savepoint inside a transaction |
| `UPDATE account` (balances) | 752,129 | 282,414 | one per account per archive/insert, then one per account per DB transaction |
| `UPDATE search_duplicate` | 521,979 | 153,733 | one statement per status instead of one per entry |
| `UPDATE entry` (archive) | 254,080 | 127,388 (one per status per evolve) | set-based archive |
| config reads (transformation config, metadata schema, rule, rule account, account) | 1,109,906 | ~1,700 | 30 s in-process cache |
| `SELECT entry` (append lookups) | 229,723 rows of full scans | index range scans | index `01` |
| `UPDATE transaction SET entry_ids` | 51,168, 10.9 ms each | 0 | append no longer rewrites `entry_ids` |
| poll for the next staging entry | 142,853 | 2,859 | batches of 50, processed in order |

Linking, per entry (i1, with the index, -> i6): 8.6 ms -> 2.1-3.1 ms, 17.3 -> 6.3 statements. Before, one entry every 400 ms,
because every poll sorted all pending entries. After, the per-entry write transaction is most of it
(2.4 ms: link key insert, entry_link insert, key update, entry update, commit).

Flows, per entry link: 70-76 ms -> 1.3-1.8 ms. Before, 96% was the flow-graph edge query, 5 calls
per link. After, the edge query is still the largest part (300-400 s): each link's walk to its
anchors starts from its own confirmation transaction.

## 13. Learnings to take to main, by impact

1. **Linking poll needs an index on `(created_at, id) WHERE linking_status = 'pending'`**
   (`19064b8`). Without it linking does not finish (45 h on this data); with it, minutes.
2. **Flows recompute the whole flow graph for every entry link.** Each link walks up to its anchors
   and back down, one boxed (re-planned) edge query per depth level; walking through a large
   many_single group reads all of the group's links every time. Reusing edges within a batch
   (`85fa685`) and marking no-op links in bulk (`88695c0`) took flows from ~6.4 h to ~8-10 min. In
   main, process flows per anchor rather than per link, or keep a per-batch edge cache.
3. **Correctness: `try_join_all` over savepoint-opening calls on one connection** (archiving a large
   group, section 2) exhausts the lock table and leaves the connection idle in transaction, silently
   losing every later entry processed on it. Never run `conn.transaction` futures concurrently on
   one connection.
4. **Recon is bound by round trips (one entry at a time, 55 statements each).** In order of
   statements removed: the pool's checkout test, the config re-reads, savepoints of nested
   transactions, per-entry archive/balance/search_duplicate updates during evolve, per-entry polling.
5. **Many_single appends must be O(1).** Two lookups needed an index on
   `(logical_transaction_id, transaction_version, account_id, status, effective_at, id)` (`643052e`);
   and rewriting the transaction's whole `entry_ids` array on each append made every append
   O(group size) in Postgres (TOAST rewrite and WAL) and in the app. Main should not keep
   `entry_ids` up to date per append; the version's entries are already indexed.
6. **Account balances are a hot row.** Every entry write updated the same 8 account rows 3-5 times.
   Writing each account once per DB transaction removes ~40% of those updates; with parallel lanes
   this row is also where lanes would serialise on locks.

## 14. What is left, and why it is not a direct optimisation

After these changes no single statement or step dominates: recon's largest statement is now
`INSERT entry` (97 s of 1,147 s), and its time is spread over ~18 round trips per entry of
0.3-0.7 ms each. The remaining big levers change the design or the output:

| lever | size on this data | what it needs |
|---|---|---|
| single_many evolves the Gateway transaction on every PSP confirmation (archive all entries, insert all again; 4 confirmations per payment, O(k²)) | PSP Settlement confirmation = 53% of recon | append confirmations in place while the transaction is incomplete, like many_single sources |
| linking and flows process every archived entry version | archived versions are 64% of linking's entries (254,080 of 395,713) and 80% of entry links (251,659 of 314,992) | a decision on whether links of archived versions are needed |
| merge the three PSP fee entries per settled payment | -36% of all staging entries; also fewer and smaller evolves | a business decision on the fee breakdown |
| parallel lanes (PR #63) | lane L1 holds ~962 s of 1,147 s: at most 1.19x; 1.66x if the payout rule did not join Gateway txn and PSP Payout conf into one lane | lane keys finer than (account, role), or splitting that rule |
| one round trip per statement | 2.6M statements in recon | a native async driver with pipelining; `async_bb8_diesel` also hops every statement to a blocking thread |
| Postgres settings | the database is ~5 GB; `shared_buffers` is the 128 MB default | deployment configuration, not code |

So recon reached 26-30% of its baseline. Reaching 20% needs one of the design levers above, for
example in-place appends for single_many confirmations (53% of recon).
