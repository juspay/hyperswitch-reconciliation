# Lane-Based Parallel Reconciliation Plan

## Purpose and Review Contract

Increase reconciliation throughput by processing independent reconciliation lanes concurrently, while preserving existing reconciliation outcomes and transaction atomicity.

This is a staged implementation, not approval to ship all stages at once. **Stop after each stage for user review and obtain explicit approval before starting the next.** Concurrency remains disabled until the final stage.

This document records the agreed scope and direction. Proposed scheduler details remain subject to the later review gates; they are not claims about implemented behavior.

## Current Checkpoint

| Stage | Status |
|---|---|
| 1. Sequential characterization tests | Pull request #83. |
| 2. Aggregated account-balance persistence | Pull request #84, stacked on #83. Uses application-ordered additive updates, for strategy commits and manual flows alike. |
| 3. Lane model | Pull request #85, stacked on #84. Lanes are built from `recon_rule_account` only; the strategy cross-check was dropped. |
| 4. Lane scheduler behind a runtime setting | Pull request #63, stacked on #85. Defaults to the old global mode with one active lane. Compared against global mode on real data locally, with identical outcomes. |
| 5. Concurrency evidence | Not started; requires approval after Stage 4. No new mechanism: the Stage 4 scheduler already honours a limit above one. |

The last completed Stage 1 verification ran **93 reconciliation-framework tests, all passing**, plus formatting and whitespace checks. Stage 2 verification results are recorded in the Stage 2 section below.

Before this work, the branch's background processors used a global queue with `BATCH_SIZE = 1`. Older lane-concurrency documents and a prototype in another worktree informed the discussion, but their implementation-status claims do not describe this branch. Do not blindly copy or overwrite that worktree's uncommitted work.

## Operating Assumptions

- Exactly **one reconciliation application process** runs the processors. Distributed ownership, leases, and multi-process worker coordination are out of scope. "One input in flight per lane" is enforced only in that process's memory.
- Transformation and linking configuration stays unchanged while processing runs. Rule changes during lane processing are handled as described under Stage 4, down to one input in flight per affected lane.
- `recon_rule_account` rows are in sync with each rule's strategy. The lane plan is built from those rows alone. The rule update path does not re-sync them when a strategy's accounts change; fixing that is a separate change.
- Operators do not perform manual reconciliation, direct processing, force processing, void/post, or other manual mutations concurrently with background processing.
- Existing linking timing and arrival-order limitations are accepted for this implementation.
- Linking never processes two entries of one account at once. It runs on the same shared lane processor with one lane per account, and defaults to `global` mode; see the [linking notes](../linking/AGENT-NOTES.md).

These are scope restrictions, not guarantees enforced by the current APIs. Relaxing them requires a new safety review.

## Correctness Boundary

Parallel execution must preserve the existing behavior of each ordered reconciliation lane:

- Staging entries are consumed once and reach the expected success or manual-review outcome.
- Transaction versions, entry multiplicities/classifications, search groups, search expectations, and duplicate records remain consistent.
- Entry archival, replacement, balance persistence, and related search artifacts commit or roll back together.
- All ten account balance components preserve the sequential result: debit/credit pairs for Pending, Expected, Matched, Mismatched, and Posted.
- Failure of one input must not corrupt an existing transaction or prevent independent work from progressing.

**This is not a redesign of reconciliation business semantics.** In particular, current SingleSingle underpayment behavior is intentionally characterized rather than corrected here: a 100.00 source followed by a 40.00 confirmation leaves 100.00 pending credits and 40.00 mismatched debits, with no 60.00 residual entry or active search expectation. The difference is stored as mismatch variance, not as an account component. See [the documented limitation](ONE-TO-ONE-STRATEGIES.md#current-underpayment-limitation).

The baseline tests do not endorse that state as a balanced ledger. Fixing residual tracking must be a separate, explicit business-semantics change.

## Reconciliation Lanes

### Routing key

A routing key is:

```text
(profile_id, account_id, processing_mode)
```

Processing mode is role-qualified: Transaction/source and Confirmation/target are distinct keys even for the same physical account.

### Connected components

Within a profile, connect all source and target routing keys participating in each reconciliation rule. A lane is a connected component of this graph.

- Rules sharing an account in the **same role** merge into the same lane.
- Cross-role overlap alone does not merge lanes.
- A rule's source and confirmation paths stay in the same lane, including grouped transaction evolution.
- Only one input may be in flight in a lane at a time.

For example, rules `A → B` and `B → C` can occupy separate lanes: the first uses `B` as Confirmation and the second uses `B` as Transaction. Both still update the same physical account row, which is why lane isolation alone is insufficient for balance persistence.

### Source of the graph

Lanes are built from `recon_rule_account`, not from the strategy JSON. Rule resolution finds the rules an input can reach only through that index (by account and source/target type), for both Transaction and Confirmation inputs, so it is the relation that decides which inputs can touch the same rule's data. The strategy is the definition the index is generated from at rule creation, and the two are assumed to be in sync (see Operating Assumptions). No cross-validation is performed and building a plan cannot fail.

Every rule of the profile is included regardless of `is_active`, because rule resolution does not filter on it. Triggers and priorities are ignored: two rules on the same source account always share a lane.

An input whose account and processing mode no rule covers has no lane. It must still be processed into the existing no-rule/manual-review outcome; how such inputs are scheduled belongs to Stage 4.

## Why Linking Does Not Define Lane Edges

Link configurations do not add reconciliation graph edges. We are deliberately not serializing every pair of reconciliation lanes whose entries might later link.

Unambiguous pairs can link regardless of which side arrives first, but linking is **not generally order-independent**. Accepted limitations include:

- With posted entries `T1`, `T2`, and `C1` sharing a key, `T1 → T2 → C1` can fail with `MultiplePostedLinksFound`, while `T1 → C1 → T2` can link the first pair.
- Whether an entry is observed as Posted or Archived can affect final/provisional linking behavior.
- Historical physical-entry links and keys remain attached to old versions; new versions begin linking Pending.

Keeping linking sequential within each account avoids parallel linking races, since a link config and its keys belong to one account. It does **not** promise identical cross-lane arrival order or identical ambiguous linking outcomes compared with the old global reconciliation order. That limitation is accepted scope, not something the lane scheduler solves.

## Stage 1 — Sequential Characterization

Use the existing reconciliation testing framework, not a separate HTTP harness.

Delivered in pull request #83:

- Optional per-account assertions for all ten balance components, expressed as literal minor-unit totals after each processing step.
- Exact multiset entry assertions so duplicate-looking entries must correspond to distinct rows.
- Expected-failure support with persisted manual-review reason/version assertions and engine failure diagnostics.
- Search-expectation snapshots around rejected steps, proving existing physical rows and their fields remain unchanged.
- Ten new baseline cases covering the five supported strategy shapes, debit/credit direction, versioned/incremental accumulation, grouped evolution, mismatch handling, multi-target progression, and rejected inputs followed by valid matching.

The baseline file is `crates/recon/tests/api/recon_engine_test/balance_baseline.rs`; shared fixtures and assertions remain in the existing runner and `types.rs`.

## Stage 2 — Aggregated Account-Balance Persistence

### Why this comes before parallelism

The previous path updates account rows repeatedly while archiving and inserting individual entries. Besides unnecessary database calls, different transactions can acquire shared account locks in different orders. Role-qualified lane separation does not remove this physical-account contention.

### Intended change

For each automatic reconciliation commit:

1. Accumulate reversals for old entries and effects of new entries by physical account ID.
2. Include incremental Expected-entry changes and any tolerance-account entries in the same accumulation.
3. Persist entry/staging/transaction/search changes inside the existing database transaction.
4. Flush the net deltas with one additive `UPDATE account ... WHERE id = ?` per affected account, issued in ascending account-ID order, before commit.

Do not replace additive updates with application-side read/modify/write of absolute balances; concurrent commits must not lose each other's increments.

**Lock ordering is handled by the application, not by a database lock clause.** Every `UPDATE` takes the row's write lock until commit on any transactional database; the only thing that needs controlling is the order in which a transaction takes those locks. The accumulator is a `BTreeMap` keyed by account ID, so its iteration order is the lock order, and the flush must be the only `account` write in the transaction. No `SELECT ... FOR UPDATE`, `FOR NO KEY UPDATE`, `UPDATE ... FROM` or in-memory lock registry is used: an explicit lock clause was rejected as vendor-specific, and a single multi-row `UPDATE` was rejected because its row lock order is plan-dependent.

With every commit acquiring account locks in the same total order, a wait cycle cannot form, so cyclic rule graphs (`A → B, B → A`, or longer rings such as `A → B, B → C, C → A`) are safe to run as parallel lanes. They do not need to be serialized by the scheduler.

All arithmetic remains in integer minor units. Aggregation and conversion must detect overflow rather than wrap. Missing affected accounts and failed persistence must fail the enclosing transaction, not leave partial balance changes.

### Integration boundary

- `diesel_models::query::account_balance::AccountBalanceAccumulator` collects changes across archival, insertion, incremental Expected updates and tolerance entries; `BalanceDelta` and `calculate_balance_deltas` moved there from the entry query module.
- Deferred helpers (`EntryNew::insert_deferred`, `EntryNew::batch_insert_chunked_deferred`, `Entry::discard_entry_by_id_deferred`, `Entry::update_expected_for_source_append_deferred`, `Store::discard_transaction_with_entries_and_expectations_deferred`) register deltas and never write the account table. They are used only inside the enclosing database transaction, which flushes the accumulator before commit. All thirteen strategy commit blocks across the five strategies use them.
- Every transaction that writes entries uses the deferred helpers with one accumulator and one flush. That includes the manual flows (void, manual post, force reconcile and the two manual reconciliation paths) and direct transaction creation: flushing twice in one transaction, once after archiving and once after inserting, could take an account lock out of order and deadlock with the processor. `EntryNew::insert` is the only remaining wrapper, for inserting a single entry outside a larger transaction. The earlier `batch_insert_chunked`, `Store::discard_transaction_with_entries_and_expectations`, `discard_entry_by_id` and `Entry::batch_discard_entries_by_transaction_id` without the `_deferred` suffix were removed.
- Flush updates every touched account even when its net delta is zero (so `last_modified_at` keeps moving as before) and fails the transaction if an account row is missing.
- Reconciliation outcomes, linking state, duplicate/search-artifact lifecycle, and processor scheduling remain unchanged.
- Manual flows are regression-tested where shared helpers change, but concurrent manual mutations remain excluded by the operating assumptions.

### Acceptance evidence

- Stage 1 sequential results remain unchanged.
- Integer aggregation covers repeated accounts, status/direction changes, cancellation, and overflow.
- Database failures during creation and replacement roll back entries, account changes, transaction versions, and search/duplicate artifacts.
- Targeted and relevant broader tests pass through `just test`; formatting and whitespace checks pass.
- Report the touched paths, test results, and any remaining limitations, then stop for review.

Primary implementation areas: `diesel_models/src/query/account_balance.rs`, entry persistence helpers, `storage_impl/src/transaction.rs`, and the five reconciliation strategy commit paths. No scheduler or lane execution changes belong in this stage.

### Stage 2 verification (2026-11-12)

Run after the final code change, through `just test` (database dropped and recreated each run):

- `just test -p diesel_models -p recon --test-threads 2 --no-fail-fast account_balance api::recon_engine_test:: api::exception_management_test api::manual_reconciliation_v2_test api::transaction_test api::entry_test api::account_test`: **261 passed, 0 failed**, including all 93 reconciliation-framework tests (Stage 1 baselines unchanged) and 21 `diesel_models` unit tests (accumulator: repeated accounts, cancellation, status transition, ordering, overflow on add and on negate).
- The flush has no direct database test: no test checks against a real database that it lands as a net delta on one component only, that a net-zero delta still updates (and therefore still validates) the account row, or that a missing account fails the transaction.
- `cargo fmt --all`, `cargo clippy --workspace --all-targets`: clean.

Known limitation of the evidence: the HTTP test harness cannot inject a database failure in the middle of an engine commit, so rollback of entries, transaction versions and search artifacts on a mid-commit failure is covered only by the unchanged `transaction_async` wrapping of each commit, not by a test.

## Stage 3 — Lane Model

Computes the partitioning only. It does not read staging entries, schedule, or execute anything. The Stage 4 lane work is its only caller.

- `crates/recon/src/domain/recon_engine/lanes.rs`: `LaneRole` (`Source` or `Target`, converted from a staging entry's processing mode and from a mapping row's account type), `ReconLaneKey` (account ID plus role), `ReconLane` (its set of keys, nothing else; it implements the shared `Lane` trait, and two lanes overlap when they share a key), `ProfileLanePlan::build` (each rule's keys are merged with every existing group they share a key with; lanes are ordered by smallest key so the plan is deterministic), `lane_for(&ReconLaneKey) -> Option<&ReconLane>`, and `load_lane_plans(store, profile_ids)`.
- New read query `ReconRuleAccount::list_by_profile_ids` (the mapping rows joined to their rules, for a set of profiles), exposed as `list_recon_rule_accounts_by_profile_ids`. `load_lane_plans` builds the plans of all profiles with pending work from this one query.

Simplifications agreed during review: lanes do not carry rule IDs, no strategy parsing, no validation step or error type, and therefore no sequential fallback for an invalid plan in Stage 4. The only failure when loading a plan is a database error.

### Stage 3 verification

- 12 lane unit tests in `lanes.rs` (a single rule, shared source, shared target, transitivity, cross-mode separation, two- and three-rule cycles, one-to-many, lookup, determinism, partition property, empty profile, role conversion). They run in the Stage 4 verification below.
- No test builds a plan from stored rules: `load_lane_plans` and `ReconRuleAccount::list_by_profile_ids` are exercised only by the running processor.

## Stage 4 — Lane Scheduler Behind a Runtime Switch

The design below replaced the earlier proposal (bounded discovery pages, cached profile plans, a fixed concurrency of one) during review.

### Runtime settings

One in-memory settings value (`lane_processor::processor_settings`), reset to its defaults on restart. Read and changed through the existing `GET`/`POST /recon_engine/processor/status`; the request changes only the fields it carries.

| Setting | Default | Meaning |
|---|---|---|
| `status` | `stopped` | Unchanged from before. |
| `processing_mode` | `global` | `global` is the previous loop, kept as it was. `lanes` runs the lane scheduler. |
| `max_active_lanes` | `1` | How many lanes are worked at once in `lanes` mode. At least one. |
| `idle_poll_interval_ms` | `5000` | `global` mode: pause after finding nothing pending. |
| `discovery_interval_ms` | `5000` | `lanes` mode: newly active lanes are noticed at least this often. |
| `min_discovery_gap_ms` | `1000` | `lanes` mode: shortest pause between discoveries when a slot is free and nothing waits. |
| `lane_turn_budget_ms` | `5000` | `lanes` mode: how long a lane works before giving a waiting lane its slot. |

The same `GET` also returns `activity`: the lanes being worked (each as its account and processing mode pairs), how many lanes are waiting, and when the last discovery ran. It is a snapshot the scheduler publishes after each of its steps, empty in `global` mode, and covers this process only. The application reaches the processor through one `recon_processor` handle on the application state, whose fields are private: it reads and updates the settings, reads the activity, signals rule changes and reports whether the processor task is alive. Setting the status fails when it is not. The request rejects unknown fields, and `max_active_lanes` above 64.

In `global` mode the idle pause ends early when a setting changes, so stopping or switching mode takes effect at once. Switching back to `global`, stopping, or lowering the limit never interrupts an input: turns in progress finish their current input and nothing new is started. Timings are settings, not config, so they can be tuned live, including in the same request that starts the processor.

### Queries and indexes

Both lane queries filter on `status = 'pending'`, so they can be answered from a partial index without reading the table's history.

- **Accounts and processing modes with pending work** (`StagingEntry::list_pending_keys`): one statement. For each processing mode it selects every account that has a pending entry in that mode (an `EXISTS` against `staging_entry`), and joins the two modes with `UNION ALL`. The profile comes from the account row. Discovery therefore sees exactly the pairs that have pending entries, at the cost of one existence check per account and mode.
- **Oldest pending entry of a key** (`StagingEntry::find_oldest_pending_by_account_and_processing_mode`): `status = 'pending' AND account_id = :a AND processing_mode = :m ORDER BY created_at LIMIT 1`. A lane's next input is the earliest of its keys' heads, compared in the application (`Store::find_oldest_pending_staging_entry_among`). The keys are looked up at most five at a time, each on its own pool connection.
- **Entries sharing a timestamp**: both modes order by `created_at` only, and they take such entries in different orders. Global mode reads `idx_staging_entry_pending (created_at, id)`, so it takes them by `id`. A lane takes them in index order within a key, and in key order (account ID, then source before target) across keys.
- `idx_staging_entry_pending_lane` on `staging_entry (account_id, processing_mode, created_at) WHERE status = 'pending'` serves both lane queries. It holds only pending rows, about 60 bytes each.
- `idx_recon_rule_account_rule_id` on `recon_rule_account (rule_id)` serves the Stage 3 plan loader.

Both indexes are built `CONCURRENTLY` in their own non-transactional migrations.

### Scheduler

The lane machinery lives in `crates/recon/src/domain/lane_processor`, generic over the lane type, so that other processors can run on the same algorithm instead of copying it. No abstraction exists only for tests:

- `lane_processor::lane_queue`: `LaneQueue`, a plain struct holding the lanes of the latest discovery (the current lanes), which lanes wait for a turn and which are taking one. It decides which lane starts next within the limit and where a lane goes when its turn ends.
- `lane_processor::lane_work`: the `LaneWork` trait, which is all a processor supplies: the lanes with pending inputs, the oldest pending input of a lane, the oldest pending input overall (for `global` mode), how to process one input, and the input's ID for log lines.
- `lane_processor::lane_scheduler`: the loop. Discover if due, start turns for waiting lanes, wait for a turn to end, a setting to change, or the minimum discovery gap.
- `lane_processor::run_processor`: the processor task. It waits while stopped, takes the oldest pending input in `global` mode and runs the scheduler in `lanes` mode.
- `recon_engine::lane_work`: `StagingEntryLaneWork`, recon's `LaneWork`. It finds lanes with pending entries (the pending account and mode pairs, mapped through each profile's lane plan; a key no rule covers is a lane of its own, so such inputs still reach the no-rule manual-review outcome) and processes an entry through the unchanged `process_staging_entry_core_v2`. A lane's keys are looked up at most five at a time, each on its own pool connection.

A turn is one lane processing its own inputs one after another until nothing is pending or its budget is used up, after which it goes to the back of the queue. A lane therefore never has two inputs in flight. A turn that fails (lookup or processing error, or a panic) ends, and the lane is found again by the next discovery, which spaces out retries. Discovery never pauses lanes that are being worked.

### Rule changes while lanes are running

Rules can be created or updated at any time, which can change the shape of lanes that are waiting or being worked. A lane is identified by its keys alone, so a lane is unaffected exactly when the next discovery returns a lane with the same keys. No rule or profile ID is stored on a lane.

- **The waiting list follows the latest discovery.** Waiting lanes that are still current keep their place, the others are removed, and newly discovered lanes join at the back. A discovered lane sharing a key with a turn in progress is left out until that turn has ended.
- **A turn in progress is never redefined or interrupted mid-input.** Between inputs it checks whether its lane is still current and ends if not. Such a lane is dropped instead of requeued, and the next discovery brings its new shape.
- **Rule create and update signal the scheduler.** They call `note_lane_shape_change` on the processor handle, which wakes the scheduler and makes discovery due (subject to the minimum discovery gap), so the change is not noticed only at the next interval. The signal is kept apart from the admin settings and does not wake a stopped processor. It only reaches a processor in the same process; without it a change is still noticed at the next discovery interval. A change that touches no known lane costs one extra discovery and disturbs nothing.

What remains: lanes that are being worked keep their shape until the next discovery. After a rule change that discovery runs at once if the previous one was at least the minimum discovery gap ago, and otherwise up to one gap later. Until then, with more than one active lane, two lanes that a new rule has just joined can both keep processing inputs at the same time. Each input is still processed under the rules it reads when it starts, as in global mode. Closing it would require rule writes to wait for the processor.

The lane code needs no change when the rule update path is fixed to re-sync `recon_rule_account`: it reads those rows fresh at every discovery. That fix must write the strategy and the rows in one database transaction.

### Behaviour differences in `lanes` mode

- Inputs are ordered within a lane, and lanes take turns. Global creation order across lanes is not preserved; this is the accepted linking limitation described above.
- An input that fails before reaching manual review stays pending in both modes. In `global` mode it blocks the queue and is retried immediately; in `lanes` mode it blocks only its lane and is retried after the next discovery.

### Stage 4 verification (2026-12-22)

- `CONFIG_FILE=config/test.toml cargo nextest run --release --no-fail-fast`, against the existing `recon_test` database: **1326 passed, 0 failed**.
  - 12 `lane_queue` tests as plain function calls: turn order, the limit, lowering the limit, requeue at the back, forgetting an empty lane, a failed turn returning only with the next discovery, no double queueing, waiting lanes keeping their place, a waiting lane that is no longer discovered, a waiting lane replaced by its new shape, a lane dropped after a rule change during its turn, the free-slot condition.
  - 12 `lanes` and 2 `lane_work` unit tests.
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `git diff --check`: clean.

Not covered: no test runs the background processor in either mode, and none calls the status endpoint or the two lane queries. The reconciliation baselines run through the direct processing endpoint, which calls the same `process_staging_entry_core_v2`, so per-input outcomes are covered by those baselines. The scheduler loop, discovery, the per-key lookup, the status endpoint and the retry-after-failure path are covered only by reading.

## Stage 5 — Concurrency Evidence

No new mechanism. With `max_active_lanes` above one, show against a real database:

- Independent lanes overlap while each lane stays sequential.
- Cross-role physical-account overlap, including cyclic rule graphs, preserves all balance components with no deadlock and no input sent to manual review with an internal error.
- Shared tolerance accounts are safe for balance persistence.
- A slow lane does not delay others; stop and mode switches drain cleanly under load.
- Linking remains sequential within each account; accepted ambiguity/order limitations remain explicit.

Compare parallel results with the sequential characterization at the lane boundary, not with an invented global ordering across independent lanes. These tests run the background processor, so they belong in `api::background_processor_test`: `.config/nextest.toml` gives that module every test slot, and each test must first run the processor in `global` mode until nothing is pending.

## Verification and Checkpoints

Example targeted command used for Stage 1:

```sh
just test -p recon --test tests api::recon_engine_test:: --test-threads 2 --no-fail-fast
```

Use `just test`, not `cargo test`. The recipe **drops/recreates `recon_test`** and runs migrations before nextest; verify the configured database and do not run competing test invocations against it.

Commit/review checkpoints should keep the test baseline, balance-persistence refactor, lane model, sequential scheduler, and parallel enablement independently reviewable. Never label a stage complete based only on tests run before its latest changes.
