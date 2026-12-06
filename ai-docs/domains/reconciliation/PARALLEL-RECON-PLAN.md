# Lane-Based Parallel Reconciliation Plan

## Purpose and Review Contract

Increase reconciliation throughput by processing independent reconciliation lanes concurrently, while preserving existing reconciliation outcomes and transaction atomicity.

This is a staged implementation, not approval to ship all stages at once. **Stop after each stage for user review and obtain explicit approval before starting the next.** Concurrency remains disabled until the final stage.

This document records the agreed scope and direction. Proposed scheduler details remain subject to the later review gates; they are not claims about implemented behavior.

## Current Checkpoint

| Stage | Status |
|---|---|
| 1. Sequential characterization tests | Committed as `e264a40`: `test(recon-engine): Add sequential balance characterization baselines` |
| 2. Aggregated account-balance persistence | Reviewed and committed as `171a808`, using application-ordered additive updates; re-ported onto `main`'s read/write connection split in merge `5f48bdb` (2026-12-06). See the Stage 2 section for the final design. |
| 3. Lane model | Reviewed and committed 2026-12-06 as `feat(recon-engine): Add lane model for partitioning reconciliation inputs`. Lanes are built from `recon_rule_account` only; the strategy cross-check was dropped. |
| 4. Database-backed scheduler, concurrency one | Approved to start 2026-12-06; design under review, no code yet. |
| 5. Concurrency tests and bounded parallel execution | Not started; requires approval after Stage 4. |

The last completed Stage 1 verification ran **93 reconciliation-framework tests, all passing**, plus formatting and whitespace checks. Stage 2 verification results are recorded in the Stage 2 section below.

Before this work, the branch's background processors used a global queue with `BATCH_SIZE = 1`. Older lane-concurrency documents and a prototype in another worktree informed the discussion, but their implementation-status claims do not describe this branch. Do not blindly copy or overwrite that worktree's uncommitted work.

## Operating Assumptions

- Exactly **one reconciliation application process** runs the processors. Distributed ownership, leases, and multi-process worker coordination are out of scope.
- Rule, transformation, and linking configuration stays unchanged while processing runs.
- `recon_rule_account` rows are in sync with each rule's strategy. The lane plan is built from those rows alone. The rule update path does not re-sync them when a strategy's accounts change; fixing that is a separate change.
- Operators do not perform manual reconciliation, direct processing, force processing, void/post, or other manual mutations concurrently with background processing.
- Existing linking timing and arrival-order limitations are accepted for this implementation.
- Linking stays **globally sequential** initially. Parallelizing linking is a separate change.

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

Keeping the linking worker globally sequential avoids introducing parallel linking races. It does **not** promise identical cross-lane arrival order or identical ambiguous linking outcomes compared with the old global reconciliation order. That limitation is accepted scope, not something the lane scheduler solves.

## Stage 1 — Sequential Characterization

Use the existing reconciliation testing framework, not a separate HTTP harness.

Delivered in `e264a40`:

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
- The non-suffixed names (`EntryNew::insert`, `batch_insert_chunked`, `Store::discard_transaction_with_entries_and_expectations`) are thin wrappers: own transaction, deferred call, flush. Manual reconciliation, exception management and void/post flows keep using them unchanged. `Entry::batch_discard_entries_by_transaction_id` had no callers and was removed; the non-deferred `discard_entry_by_id` likewise.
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
- `just test -p recon api::account_balance_test`: **3 passed**. Direct-database tests in `crates/recon/tests/api/account_balance_test.rs` prove the additive flush lands as a net delta on one component only, that a net-zero delta still updates (and therefore still validates) the account row, and that a missing account fails the transaction after the real account's update, which is rolled back.
- `cargo fmt --all`, `cargo clippy --workspace --all-targets`: clean.

Known limitation of the evidence: the HTTP test harness cannot inject a database failure in the middle of an engine commit, so rollback of entries, transaction versions and search artifacts on a mid-commit failure is covered by the unchanged `transaction_async` wrapping of each commit plus the direct flush rollback test, not by an end-to-end fault-injection test.

## Stage 3 — Lane Model

Computes the partitioning only. It does not read staging entries, schedule, or execute anything, and nothing in production calls it yet.

- `crates/recon/src/domain/recon_engine/lanes.rs`: `LaneRole` (`Source` or `Target`, converted from a staging entry's processing mode and from a mapping row's account type), `LaneKey` (account ID plus role), `Lane` (an ID and its set of keys; a lane is defined by its keys alone), `ProfileLanePlan::build` (union-find over keys, each rule joins all of its keys, lanes numbered by smallest key so the plan is deterministic), `lane_for(account_id, role) -> Option<LaneId>`, and `load_profile_lane_plan(store, profile_id)`.
- New read query `ReconRuleAccount::list_by_rule_ids`, exposed as `list_recon_rule_accounts_by_rule_ids`.

Simplifications agreed during review: lanes do not carry rule IDs, no strategy parsing, no validation step or error type, and therefore no sequential fallback for an invalid plan in Stage 4. The only failure when loading a plan is a database error.

### Stage 3 verification (2026-12-06)

- `just test -p recon -p diesel_models --test-threads 2 --no-fail-fast lanes:: api::lane_plan_test api::recon_engine_test:: api::recon_rule_test account_balance`: **165 passed, 0 failed**. Includes 12 lane unit tests (re-run after the `LaneRole` change) (shared source, shared target, transitivity, cross-mode separation, two- and three-rule cycles, one-to-many, lookup, determinism, partition property, empty profile) and 2 database-backed tests (plan from API-created rules with profile isolation, empty profile).
- `cargo fmt --all`, `cargo clippy --workspace --all-targets`, `git diff --check`: clean.

## Stage 4 — Database-Backed Scheduler, Concurrency One

PostgreSQL pending staging entries remain the durable queue; do not load the entire backlog into an in-memory work list.

Proposed scheduling behavior:

- Discover pending routing keys in bounded pages and lazily build complete plans for the profiles encountered.
- Bound ready-lane state, cached profile plans, and in-flight work; do not schedule from an incomplete profile graph.
- Select a lane's oldest pending input using `(created_at, id)` as the stable order.
- Keep one input in flight per lane; track busy lanes explicitly.
- Include orphan/no-rule work, fair rediscovery, and draining when processing is stopped.
- Start with global concurrency **one**, retaining the existing processing core and failure handling.

Discovery/page/cache sizes and the exact fairness policy are reviewable implementation details, not fixed requirements copied from the old prototype.

## Stage 5 — Bounded Parallel Execution

Only after the sequential scheduler is accepted, enable a configurable bounded number of concurrent lanes.

Required evidence includes:

- Independent lanes overlap while each individual lane remains sequential.
- Same-role account overlap is serialized by lane membership.
- Cross-role physical-account overlap preserves all balance components without account-lock-order deadlocks.
- Shared tolerance accounts are safe for balance persistence even though they need not define reconciliation dependencies.
- Failures, orphan inputs, backlog discovery, fairness, stop/drain behavior, and bounded scheduler memory remain correct.
- Linking remains globally sequential; accepted ambiguity/order limitations remain explicit.

Compare parallel results with the sequential characterization at the lane boundary, not with an invented global ordering across independent lanes.

## Verification and Checkpoints

Example targeted command used for Stage 1:

```sh
just test -p recon --test tests api::recon_engine_test:: --test-threads 2 --no-fail-fast
```

Use `just test`, not `cargo test`. The recipe **drops/recreates `recon_test`** and runs migrations before nextest; verify the configured database and do not run competing test invocations against it.

Commit/review checkpoints should keep the test baseline, balance-persistence refactor, lane model, sequential scheduler, and parallel enablement independently reviewable. Never label a stage complete based only on tests run before its latest changes.
