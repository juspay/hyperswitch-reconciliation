# Pattern: Add Authentication

<!-- AI-UPDATED: 2026-12-22 - Auth (type-state: a permission is mandatory for Dashboard and impossible for ApiKey) replaces JwtAuth/JwtOrApiKey; AuthContext carries a Principal -->

## Credentials
One credential per request, in the `Authorization` header:

- `Authorization: Bearer <jwt>` — Hyperswitch dashboard user
- `Authorization: api-key=<key>` plus a mandatory `x-profile-id` — merchant API key
- `Authorization: admin-api-key=<secret>` — admin key

Only exception: `x-internal-api-key` for service-to-service calls.

## Validators
Merchant-scoped routes use one validator, `Auth`. It always returns
`AuthContext { merchant_id, profile_id, principal }`: what the credential proved, not what the
route needs. Don't add per-route context types or a second validator; a merchant-level route
ignores `profile_id`.

`Auth` is a type-state builder. Each auth type is a marker type (`Dashboard`, `ApiKey`) and
decides what the builder allows next:

| After | You can call | Usable in `server_wrap` |
|---|---|---|
| `Auth::new(Dashboard)` / `.add_auth(Dashboard)` | `.check(Permission)` only | no |
| `.check(Permission)` | `.add_auth(..)`, `.check(ResourceId)` | yes |
| `Auth::new(ApiKey)` / `.add_auth(ApiKey)` | `.add_auth(..)`, `.check(ResourceId)` | yes |

- **A route needs at least one auth type**: `Auth::new` takes it.
- **A permission belongs to `Dashboard` and is mandatory for it.** It is written directly after
  `Dashboard`; it cannot be omitted and cannot be given to an API key. There is deliberately no
  permission-less form: add one to the `NeedsPermission` state only when a route really needs it.
- `.check(ResourceId)` comes last and applies to every auth type the route accepts.

```rust
Auth::new(Dashboard).check(Permission::ProfileReconTransactionRead)

// path id must match the credential
Auth::new(Dashboard)
    .check(Permission::ProfileAccountRead)
    .check(ResourceId::Profile(path_profile_id))

// dashboard JWT or merchant API key
Auth::new(Dashboard)
    .check(Permission::ProfileReconTransactionRead)
    .add_auth(ApiKey)

// No context
AdminApiAuth        // admin key
InternalApiKeyAuth  // x-internal-api-key
NoAuth
```

Route usage:
```rust
api::server_wrap(
    Auth::new(Dashboard).check(Permission::ProfileReconTransactionRead),
    &http_req,
    state,
    |state, auth| async move { core::transaction::list_transactions(&state, auth, query).await },
)
.await
```

- The scheme in the header picks the auth type; there is no fallback. A type the route doesn't
  name → 401. Keep them in step with the route's OpenAPI `security(...)`.
- `.check(Permission)`: the JWT's user must hold it, checked via Hyperswitch
  `authorize_user_token`. **Not applied to API keys** — a key is not checked against any permission. API keys are enabled today on `POST /transactions/v2/list` and
  `POST /staging_entries/v2`.
- `.check(ResourceId::Profile(id) | ResourceId::Merchant(id))`: the path id must equal
  the authenticated one, else 401. Applies to both credentials.

## Adding an auth type
Only for credentials that prove a merchant and profile (anything else is its own validator, like
`AdminApiAuth`). Add a marker type with an `AuthType` impl, an `Accepted` variant, a `Credential`
variant with its header scheme, and a `Principal` variant. `AuthType::State` says what the route
must supply next: `Ready` if nothing, or a new state with its own `.check(..)` if the type needs
something (as `Dashboard` needs a permission, and as `ApiKey` will when keys get scopes).
`Auth::validate` matches on `Credential` without `_`, so the compiler stops there until the new
type's authentication is written. No route accepts the new type until it names it.

## How a JWT is authenticated
Recon decodes the JWT with the shared `auth.jwt_secret` and reads `user_id`, `merchant_id` and
`profile_id` from its claims (`user_id` must be non-empty). In order: path ids are
compared, the merchant and profile are looked up locally and must belong together, then the
route's permission is sent to Hyperswitch (`POST /user/internal/authorize`). Every JWT request
makes that one call.

Tests mint their own JWTs with the test `jwt_secret` (`tests/common.rs`); `mock_user_client`
grants every permission.

## Principal
`auth.principal` is `Principal::User { user_id }` for a JWT and `Principal::ApiKey` for a key.
For `modified_by` / `created_by` use `auth.user_id()` (`Option<String>`, `None` for a key) and pass
it as-is; core never branches on how the request authenticated. Those columns are resolved back to
Hyperswitch users, so never write a non-user id there.

`auth.user_id()` borrows `auth`. Call it before moving `auth.merchant_id` / `auth.profile_id` out
or before an `async move` closure.

## Adding a Permission

Permissions are declared once in `crates/common_types/src/permissions.rs` via `generate_permissions!`:

```rust
Account: { scopes: [Read, Write], entities: [Profile, Merchant] },
```

- The macro generates `Permission::{Entity}{Resource}{Scope}` variants, e.g. `ProfileAccountRead` and `MerchantAccountRead`. `entities` is `Profile` or `Merchant` (`crates/recon_derive/src/macros/generate_permissions.rs`).
- **The entity decides who can hold the permission.** Recon has no roles; it asks Hyperswitch `/authorize`, which only lets a role whose entity level is at least the permission's entity hold it. `Merchant` excludes profile-level roles. Copying `entities: [Profile]` by mistake silently lets profile-level users in.
- The resource must also exist in Hyperswitch (`Resource`, permission groups and role grants), and that build must be deployed. Otherwise the authorize call rejects the string. The mock user client in tests allows everything, so tests can't prove this part.
- Use it with `Auth::new(Dashboard).check(Permission::MerchantAccountWrite)`.

## Admin API key
- `Authorization: admin-api-key=<secret>`, compared with `auth.admin_api_key`; `AdminApiAuth` returns `()`.
- System-wide, not merchant-scoped: merchant creation, bootstrap, system operations.
- See `domains/api-keys/AGENT-NOTES.md` for merchant API keys.

## Internal API key
- `x-internal-api-key`, compared with `auth.internal_api_key`; `InternalApiKeyAuth` returns `()`.
- Only for service-to-service calls (e.g. ingestion → transformation loopback).
- Outside `server_wrap` there is no shared helper; compare inline with `get_header_value_by_key`
  (see `authenticate_sftp_internal`) and reject an empty configured key.

## OpenAPI
`Bearer` = dashboard JWT, `ApiKey` = merchant or admin key in `Authorization`,
`InternalApiKey` = internal key. A route accepting several lists each:
`security(("Bearer" = []), ("ApiKey" = []))`.

## Common mistakes
- Using `AdminApiAuth` for user-scoped operations (use `Auth`).
- Reusing the admin key for service-to-service calls; a leaked admin key could then create merchants.
- Leaving a system-triggered route on `NoAuth` when the caller can send the internal key.
- Taking a path `profile_id` / `merchant_id` without a `.check(ResourceId::..)` for it.
- Writing a non-user id into `modified_by`.
- Forgetting the OpenAPI `security(...)` entry.

## Related Patterns
- [ADD-ENDPOINT](ADD-ENDPOINT.md)
- [ERROR-HANDLING](ERROR-HANDLING.md)
