# Transaction Flows - Agent Notes

## Purpose and Model
<!-- AI-UPDATED: 2026-12-07 - Flow configs and the flow processor -->

A transaction flow is a chain of logical transactions joined by entry links, starting at a transaction of the flow config's anchor rule. A `flow_config` names the link configs a flow may cross; the flow processor reads entry links and stores every complete path in `transaction_flow`. Flows read linking's output and never change links, entries, or reconciliation state.

| Concept | Meaning |
|---|---|
| Edge | One `entry_link` row. Its **upstream** transaction owns the confirmation entry; its **downstream** transaction owns the transaction entry |
| `adjacency` | A list of `{rule_id, link_config_ids}` entries: the link configs listed under each rule. A link config sits under its own `confirmation_rule_id` and leads to its `transaction_rule_id` |
| Anchor | A transaction of `anchor_rule_id`; every stored path starts at one |
| Path | Logical transaction IDs from an anchor to a transaction with no further edge in the config |

- A flow relates **logical transactions**, not entries or versions. Walks join `entry ⋈ entry_link ⋈ entry` and read `logical_transaction_id` on both sides, so every link of a listed link config is an edge: final or provisional, from any entry version or status.
- One `transaction_flow` row per complete path. A split stores one row per branch; a split that rejoins stores both routes. Rows of one anchor share their prefix.
- Payload: `{"data_version":"v1","nodes":[{"index":0,"logical_transaction_id":"<anchor>"}, ...]}`; index 0 is the anchor.

## Config API and Validation
<!-- AI-UPDATED: 2026-12-07 - Flow config CRUD -->
- `POST /flow_configs` and `PUT /flow_configs/{flow_config_id}` require `ProfileReconRuleWrite`; `GET /flow_configs` and `GET /flow_configs/{flow_config_id}` require `ProfileReconRuleRead`, the same permissions as link configs. The list is ordered by `(created_at, id)`. Its optional query filters are literal: `is_active`, and `rule_id`, which matches the anchor rule only, not the other rules in the adjacency. Omitting a filter doesn't restrict the list.
- **The graph is fixed at creation.** The update request has only `name`, `description`, and `is_active`. Serde ignores unknown fields, so a PUT carrying `anchor_rule_id` or `adjacency` changes nothing and returns 200. Create a new config instead. The PUT writes details and `is_active` separately, so it is not atomic.
- `FlowConfigValidator::validate_with_db` loads the profile's link configs once. Creation requires:
  - `anchor_rule_id` has an `adjacency` entry, no rule has two entries, and no entry lists zero link configs;
  - each link config is listed once, exists in the profile (else 404 `FC_2302`), and sits under its own `confirmation_rule_id`;
  - rule chains have no loop and are at most `MAX_FLOW_DEPTH` (50) rules long, and the anchor reaches every listed rule.
  Other violations return 400 `FC_2303`.
- Rule IDs are never looked up: every entry's `rule_id` equals a listed link config's confirmation rule, which link-config validation already checked against the profile.
- Not checked, by design: overlap between configs and link-config activity. Several active configs may list the same link config; each refreshes and stores its own rows. Inactive link configs may be listed, and their existing links are still edges.
- **The walks rely on a listed link config's rule IDs never changing.** Validation checks them only when the flow config is created.

## Processing
<!-- AI-UPDATED: 2026-12-07 - Anchor refresh per entry link -->
For one pending entry link L with upstream transaction U:

1. `flow_orchestration` lists the profile's active configs and keeps those whose adjacency lists L's link config under any rule. If none does, L records `no_flow_config_found`.
2. For each config, find the anchors. U is the anchor if L's link config is listed under the anchor rule. Otherwise walk upstream from U through the config's link configs; an edge whose link config is listed under the anchor rule makes its upstream transaction an anchor.
3. Walk downstream from the anchors, list every complete path, and diff the paths against the stored rows for (config, anchor).
4. In one DB transaction, insert new paths, extend stored rows, and mark L `processed`.

- **Every link refreshes its anchors in full** instead of appending its own edge. The result doesn't depend on processing order. Walks read every link, not only processed ones, so a refresh also picks up links that were missed, for example links processed while the config was inactive.
- No anchor found is a success: L's upstream chain is incomplete, and the upstream link refreshes the anchor, L's edge included, when it is processed.
- Anchors come from the adjacency alone; the processor never reads the `transaction` table. This holds only while each listed link config sits under its confirmation rule.
- Diff rules (`flow_paths.rs`): a stored path equal to a new path is kept; a stored path that is a strict prefix of a new path is extended (same row ID, rewritten payload); the remaining new paths are inserted. A stored path that matches nothing is logged at warn level and kept. Rows are never deleted.
- `MAX_FLOW_DEPTH = 50` transactions (`domain/flow_processor.rs`) bounds path listing and both walks. Exceeding it records `max_flow_depth_exceeded` with the `failed_internal_error` status, so a loop in the data fails the link instead of walking forever. The validation's rule-chain limit uses the same constant.
- There is no skip check: a link refreshes its anchors even when an earlier link already joined the same transactions. There is no size cap either; cost estimates assume one link relates to at most 50 flows.

## Processor, Queue, and Retry
<!-- AI-UPDATED: 2026-12-07 - Flow processor endpoints and queue -->
- Every new entry link starts `pending` (`EntryLinkNew::new`), so all links that linking creates queue for flows. The flow processor is a separate background task that starts `Stopped`; starting recon or linking does not start it.
- `GET /business_profiles/{profile_id}/flow_processor/status` uses JWT `ProfileReconTransactionRead`, validates the path profile, and returns `processor_status` plus `pending_entry_links` for that profile. The linking status endpoint counts only entries awaiting linking. Keep the two counts separate in the backend: the frontend sums these work items under **Flows** and shows active only when both processors run; the sum is not a unique transaction count.
- Admin endpoints (`AdminApiAuth`), like linking's: `GET`/`POST /flow_processor/status`, and `POST /flow_processor/{entry_link_id}/process`, which runs one `pending` link inline without a profile check. Any other status returns 400 `FP_2202`; an unknown link returns 404 `FP_2201`. A recorded failure is HTTP 200 with `{"failure":"<reason>"}`; success is `"success"`.
- Admin reads (`AdminApiAuth`), for operators and the integration tests; no user-facing API exposes either. `GET /entry_link/{entry_link_id}` returns the link, including its `flow_status` and `flow_data` (404 `EL_2401` if unknown). `GET /flow_configs/{flow_config_id}/transaction_flows` lists the config's stored paths by `(created_at, id)`, each as `transaction_ids` starting at the anchor, and returns `[]` for an unknown config; no index leads with `flow_config_id`.
- `POST /flow_processor/{entry_link_id}/enqueue` uses JWT `ProfileReconTransactionWrite`. It finds the link within the JWT profile and resets only failed links to `pending`. Enqueue `no_flow_config_found` links after creating or activating a config that lists their link config.
- The shared lane processor starts stopped in `global` mode with `max_active_lanes = 1`. Global mode takes one pending link at a time in ascending `created_at` order and pauses for 5 seconds by default after an empty or failed lookup. A settings change wakes the worker.
- To process up to four profiles concurrently, POST `{"status":"running","processing_mode":"lanes","max_active_lanes":4}` to `/flow_processor/status`. POST accepts partial updates, rejects unknown fields, and returns 400 `FP_2203` for lane limits above 64. GET includes the settings and activity, with active lanes identified by `profile_id`, the waiting count and last discovery time.
- In `lanes` mode, discovery checks each business profile for pending links with `EXISTS`. Each turn processes one link at a time in ascending `created_at` order. In both modes, ties can go in either order because every link refreshes its anchors in full. The default discovery interval and turn budget are 5 seconds each, with a 1 second minimum gap between discoveries.
- **Keep processing serialized within a profile.** Config selection is profile-scoped and stored paths are scoped by config and anchor. Walks and stored rows are read before the write transaction, without claims or locks, and `transaction_flow` has no unique constraint. Two links refreshing the same anchor concurrently can store duplicate paths. Only one worker instance should run. Inline processing bypasses the scheduler, so avoid overlapping it with the worker or another inline call for the same profile.
- Inactive configs are skipped; their rows stay and stop growing. After reactivation, each later link's full refresh catches its anchors up.

## Voiding Processing
<!-- AI-UPDATED: 2026-12-29 - Terminal void and staging-style bulk selection -->
- `PUT /flow_processor/{entry_link_id}/void` accepts `{ "reason": null }` (or a string), uses JWT `ProfileReconTransactionWrite`, and looks up the link within the JWT profile. Only Pending and Failed are voidable; Void cannot be enqueued or processed. Data uses `void_data_version: "v1"` with `reason` and auth-derived `modified_by`, inside the usual `data_version: "v1", status: "void"` payload.
- `POST /flow_processor/bulk_operations` takes `action: {"void":{"reason":null}}` and either `selection: {"selection_type":"ids","ids":["<physical entry-link id>"]}` or `{"selection_type":"filters","filters":{"status":[{"status":"failed","sub_status":"no_flow_config_found"}],"link_config_id":"<link config>"}}`. Failed requires `sub_status`; pass multiple status objects to select multiple failure types. Filters target **flow-processing** status, not final/provisional link status. All reads are profile-scoped.
- As with staging bulk operations, reject more than 500 fetched rows before writes, deduplicate found rows, and return per-item Success/Skipped/Failed results. Missing IDs are Failed; terminal rows are Skipped. The limit is not a cap on submitted missing IDs.
- **Void skips a queue job, not an edge.** Existing links and stored paths remain unchanged; other links' full-anchor refreshes still read void links as graph edges. No SQL enum migration is needed because flow status is VARCHAR.
- **Coordinate with processing and enqueue.** Existing ID-only update queries are retained, so in-flight work can overwrite Void. Stop and drain work before voiding; changing the processor setting alone does not acknowledge a drain.

## Failure Policy
<!-- AI-UPDATED: 2026-12-07 - Flow failure paths -->

Flows follow linking's two failure paths.

| Failure path | Entry link state and queue behavior |
|---|---|
| `process_flow_or_fail!` / `process_flow_error_context` | Logs the error, stores `failed_<reason>` and `flow_data`, returns `Failure(reason)`; the queue moves on |
| Direct `FlowProcessorError` | Stays `pending`. Global mode retries immediately. In lanes mode the turn ends and the profile can return on the next discovery while other profiles continue. |

- Recorded failures cover config selection, the walks, the depth limit, and the commit. Database errors are stored as `internal_error`.
- Failures that propagate directly: the confirmation-entry lookup, and storing the failure itself.
- `flow_data` has the same shape as `linking_data`, with the error types `no_flow_config_found`, `max_flow_depth_exceeded`, and `internal_error` (which carries `message`). `max_flow_depth_exceeded` maps to the `failed_internal_error` status.

## Storage and Migration Gotchas
<!-- AI-UPDATED: 2026-12-09 - Flow tables and required entry-link flow columns -->
- `entry_link.flow_status` and `flow_data` are NOT NULL. Migration `2026-12-03-120200` added them as nullable; migration `2026-12-09-120000` adds the constraint without writing any values, so it fails on a database where either column still holds NULL. New links start `pending` (`EntryLinkNew::new`). `EntryLinkUpdateInternal` keeps Option fields to mean "leave unchanged", not SQL NULL.
- `flow_status` stores `pending`, `processed`, `void`, `failed_internal_error`, or `failed_no_flow_config_found` (`DieselEntryLinkFlowStatus`). `DomainEntryLinkFlowStatus` nests the failure reason, as linking's domain status does.
- The global queue orders by `created_at` using the leading column of the existing `idx_entry_link_flow_pending` index on `entry_link (created_at, id) WHERE flow_status = 'pending'`.
- `idx_entry_link_flow_pending_lane` on `entry_link (profile_id, created_at) WHERE flow_status = 'pending'` supports discovery and per-profile lookups. Apply the concurrent index migration before enabling lanes.
- `transaction_flow (anchor_transaction_id, flow_config_id)` serves the stored-path lookup, and `flow_config (profile_id)` serves config listing. The walks use existing indexes: `entry (logical_transaction_id, transaction_version)` and the `entry_link` per-entry indexes. Besides their primary keys, the flow tables have no unique constraints, and they have no foreign keys.
- ID prefixes are `flow_cfg` and `txn_flow`.

## Source Map

Paths are relative to the repository root.

- `crates/recon/src/domain/flow_processor.rs`: pipeline, `MAX_FLOW_DEPTH`, failure recording, context types, `EntryLinkProcessor` trait.
- `crates/recon/src/domain/flow_processor/flow_orchestration.rs`: active config selection.
- `crates/recon/src/domain/flow_processor/implementations.rs`: anchor search, downstream walk, and the atomic commit. `implementations/flow_paths.rs` lists paths and diffs them against stored rows (unit-tested).
- `crates/recon/src/domain/flow_processor/lanes.rs` and `lane_work.rs` define profile lanes and adapt entry links to the shared processor.
- `crates/recon/src/core/flow_processor.rs` and `crates/recon/src/routes/flow_processor.rs`: admin status and inline processing, JWT enqueue.
- `crates/recon/src/core/flow_config.rs`, `crates/recon/src/routes/flow_config.rs`, and `crates/recon/src/utils/flow_config.rs`: config API, the admin transaction-flow read, validation (unit-tested), and API conversion.
- `crates/recon/src/core/entry_link.rs`, `crates/recon/src/routes/entry_link.rs`, `crates/recon/src/utils/entry_link.rs`, and `crates/recon/src/errors/entry_link.rs`: the admin entry-link read.
- `crates/recon/src/utils/flow_processor.rs`, `crates/recon/src/errors/flow_processor.rs`, and `crates/recon/src/errors/flow_config.rs`: failure macro and API errors.
- `crates/common_enums/src/flow.rs`, `crates/common_types/src/flow.rs`, and `crates/common_types/src/flow/status.rs`: statuses and versioned payloads.
- `crates/diesel_models/src/query/`: `entry_link.rs` has the queue and walk queries; `flow_config.rs` and `transaction_flow.rs` hold config and path persistence. `crates/recon_domain_models/src/entry_link.rs` has `DomainEntryLink`.

Related domains: [linking](../linking/AGENT-NOTES.md), [recon rules](../recon-rules/AGENT-NOTES.md), [transactions](../transactions/AGENT-NOTES.md).
