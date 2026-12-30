# Changelog

All notable changes to Hyperswitch Reconciliation will be documented here.

- - -

## 2026.12.30.0

### Refactors

- **auth:** Move request authentication into its own crate ([#97](https://github.com/juspay/hyperswitch-reconciliation/pull/97)) ([`271655a`](https://github.com/juspay/hyperswitch-reconciliation/commit/271655a619ea93a6ab537a67eb2ff1906af8fee3))

**Full Changelog:** [`2026.12.29.1...2026.12.30.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.29.1...2026.12.30.0)

- - -

## 2026.12.29.1

### Features

- **processors:** Add single and bulk void operations for linking and flow ([#93](https://github.com/juspay/hyperswitch-reconciliation/pull/93)) ([`bd97fa2`](https://github.com/juspay/hyperswitch-reconciliation/commit/bd97fa2398dc6a03c4dff3d7ff4bfc8ef5d6fb2e))

**Full Changelog:** [`2026.12.29.0...2026.12.29.1`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.29.0...2026.12.29.1)

- - -

## 2026.12.29.0

### Features

- **flow-processor:** Process flows in parallel across profiles ([#94](https://github.com/juspay/hyperswitch-reconciliation/pull/94)) ([`d23c456`](https://github.com/juspay/hyperswitch-reconciliation/commit/d23c4560432492abb4755c19e3fff085eb30f9b8))
- **linking:** Implement lane based parallel processing ([#88](https://github.com/juspay/hyperswitch-reconciliation/pull/88)) ([`a8e49b3`](https://github.com/juspay/hyperswitch-reconciliation/commit/a8e49b300711f9166c2bc071413ce24ba66b8567))

**Full Changelog:** [`2026.12.28.1...2026.12.29.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.28.1...2026.12.29.0)

- - -

## 2026.12.28.1

### Features

- **recon:** Check Redis status in deep health ([#92](https://github.com/juspay/hyperswitch-reconciliation/pull/92)) ([`fb39c27`](https://github.com/juspay/hyperswitch-reconciliation/commit/fb39c27570d7f57f7577de9a5f90f22a5c0a767b))

**Full Changelog:** [`2026.12.28.0...2026.12.28.1`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.28.0...2026.12.28.1)

- - -

## 2026.12.28.0

### Bug Fixes

- **docker:** Use the committed Cargo lockfile ([#91](https://github.com/juspay/hyperswitch-reconciliation/pull/91)) ([`b43900c`](https://github.com/juspay/hyperswitch-reconciliation/commit/b43900c39c5ac275142c5ee7967271b076f1dca6))

### Refactors

- **recon-env:** Simplify the RUN_ENV fallback ([#89](https://github.com/juspay/hyperswitch-reconciliation/pull/89)) ([`4ce6733`](https://github.com/juspay/hyperswitch-reconciliation/commit/4ce6733d1b8fd000d58b2502db1cbf94381c2ae5))

**Full Changelog:** [`2026.12.24.1...2026.12.28.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.24.1...2026.12.28.0)

- - -

## 2026.12.24.1

### Performance

- **db:** Index pending entries in linking processor order ([#87](https://github.com/juspay/hyperswitch-reconciliation/pull/87)) ([`2c5cf20`](https://github.com/juspay/hyperswitch-reconciliation/commit/2c5cf2081ed36d61dfb23c724b696aad236fd03e))

**Full Changelog:** [`2026.12.24.0...2026.12.24.1`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.24.0...2026.12.24.1)

- - -

## 2026.12.24.0

### Features

- **external-services:** Add Redis with pluggable backends ([#66](https://github.com/juspay/hyperswitch-reconciliation/pull/66)) ([`306a44f`](https://github.com/juspay/hyperswitch-reconciliation/commit/306a44f67a7d9dab6e6cea3606f4523c97e76e5a))
- **recon-engine:**
  - Aggregate account balance updates into one ordered flush per transaction ([#84](https://github.com/juspay/hyperswitch-reconciliation/pull/84)) ([`f47e52c`](https://github.com/juspay/hyperswitch-reconciliation/commit/f47e52c4639dcaf7ce862568f6d0147ff2ccca6d))
  - Add lane model for partitioning reconciliation inputs ([#85](https://github.com/juspay/hyperswitch-reconciliation/pull/85)) ([`099c2f8`](https://github.com/juspay/hyperswitch-reconciliation/commit/099c2f84b95ad609e7dc24ba7e756c5cfa13c783))

### Bug Fixes

- **auth:** Enforce account and audit permissions ([#21](https://github.com/juspay/hyperswitch-reconciliation/pull/21)) ([`2558396`](https://github.com/juspay/hyperswitch-reconciliation/commit/2558396155595cc02368517610de17c83f90c853))

### Testing

- **recon-engine:** Add sequential balance characterization baselines ([#83](https://github.com/juspay/hyperswitch-reconciliation/pull/83)) ([`41cb546`](https://github.com/juspay/hyperswitch-reconciliation/commit/41cb54630882c82f391dc5fa35c5c02d98801fac))

### Miscellaneous Tasks

- **reporting:** Remove additional email recipients ([#81](https://github.com/juspay/hyperswitch-reconciliation/pull/81)) ([`dd07e7b`](https://github.com/juspay/hyperswitch-reconciliation/commit/dd07e7b2f604d318465f817e8263fac661a2311f))

**Full Changelog:** [`2026.12.11.0...2026.12.24.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.11.0...2026.12.24.0)

- - -

## 2026.12.11.0

### Features

- **reporting:** Add reporting service binary scaffold ([#57](https://github.com/juspay/hyperswitch-reconciliation/pull/57)) ([`c680d33`](https://github.com/juspay/hyperswitch-reconciliation/commit/c680d337ef140031c2801cd13d406c08bd291cd2))

### Refactors

- **reporting:** Make flow_config anchor to flows report ([#79](https://github.com/juspay/hyperswitch-reconciliation/pull/79)) ([`fba4ba2`](https://github.com/juspay/hyperswitch-reconciliation/commit/fba4ba2981840873ea0f83fba90df7bb6413d7c6))

**Full Changelog:** [`2026.12.10.1...2026.12.11.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.10.1...2026.12.11.0)

- - -

## 2026.12.10.1

### Performance

- **staging-entry:** Index pending staging entries and resolve zizmor findings ([#78](https://github.com/juspay/hyperswitch-reconciliation/pull/78)) ([`2e4493e`](https://github.com/juspay/hyperswitch-reconciliation/commit/2e4493e62ee850660b19ca605c0ac6d5f6e93dec))

**Full Changelog:** [`2026.12.10.0...2026.12.10.1`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.10.0...2026.12.10.1)

- - -

## 2026.12.10.0

### Features

- **flow-processor:** Separate profile processor status from linking ([#76](https://github.com/juspay/hyperswitch-reconciliation/pull/76)) ([`3296ea3`](https://github.com/juspay/hyperswitch-reconciliation/commit/3296ea3970e4ac551b8f50db8c2e3d583bd0c26a))

**Full Changelog:** [`2026.12.09.1...2026.12.10.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.09.1...2026.12.10.0)

- - -

## 2026.12.09.1

### Bug Fixes

- **transaction-flow:** Make entry link flow fields non null ([#75](https://github.com/juspay/hyperswitch-reconciliation/pull/75)) ([`360b4f6`](https://github.com/juspay/hyperswitch-reconciliation/commit/360b4f6418aca22c76353dae3bf9f6b0d463a4eb))

**Full Changelog:** [`2026.12.09.0...2026.12.09.1`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.09.0...2026.12.09.1)

- - -

## 2026.12.09.0

### Features

- **transaction-flow:** Add flow configs and the transaction flow processor ([#67](https://github.com/juspay/hyperswitch-reconciliation/pull/67)) ([`4b0a6a5`](https://github.com/juspay/hyperswitch-reconciliation/commit/4b0a6a5eccd94842af243cc6f49bbbebeed5e0fd))

**Full Changelog:** [`2026.12.08.0...2026.12.09.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.08.0...2026.12.09.0)

- - -

## 2026.12.08.0

### Bug Fixes

- **deps:** Address dependency security advisories ([#72](https://github.com/juspay/hyperswitch-reconciliation/pull/72)) ([`79e49c1`](https://github.com/juspay/hyperswitch-reconciliation/commit/79e49c1b1092eb6fad34b4a86a741711ec8e72dc))

**Full Changelog:** [`2026.12.07.1...2026.12.08.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.07.1...2026.12.08.0)

- - -

## 2026.12.07.1

### Miscellaneous Tasks

- **typos:** Exclude autogenerated changelog from spell check ([#64](https://github.com/juspay/hyperswitch-reconciliation/pull/64)) ([`963ea30`](https://github.com/juspay/hyperswitch-reconciliation/commit/963ea309889589c5c146063f772774a57fb79d99))

**Full Changelog:** [`2026.12.07.0...2026.12.07.1`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.12.07.0...2026.12.07.1)

- - -

## 2026.12.07.0

### Bug Fixes

- **openapi:** Correct path of transformation metadata schema endpoint ([#59](https://github.com/juspay/hyperswitch-reconciliation/pull/59)) ([`1f2de06`](https://github.com/juspay/hyperswitch-reconciliation/commit/1f2de0616c1e75b179e3368f11eba4c3126bb659))
- **workflow:** Resolve zizmor findings ([#61](https://github.com/juspay/hyperswitch-reconciliation/pull/61)) ([`c09b5dd`](https://github.com/juspay/hyperswitch-reconciliation/commit/c09b5dd4d5c622be93ea4ea3f252d4dcc7fb4742))

### Refactors

- **recon-engine:** Restrict staging entry processing to admin authentication ([#62](https://github.com/juspay/hyperswitch-reconciliation/pull/62)) ([`0453ede`](https://github.com/juspay/hyperswitch-reconciliation/commit/0453edef718892463c89da018ad6fa6168ad6a15))
- **staging-entry:** Remove the mirrored detailed status fields ([#60](https://github.com/juspay/hyperswitch-reconciliation/pull/60)) ([`6344ca8`](https://github.com/juspay/hyperswitch-reconciliation/commit/6344ca803b542a67cb71f3a343b8589c5bd702fc))
- **storage-impl:** Split database reads and writes and build the pool in Store ([#29](https://github.com/juspay/hyperswitch-reconciliation/pull/29)) ([`e65e527`](https://github.com/juspay/hyperswitch-reconciliation/commit/e65e527161d2838a5687ab666810692a694e5b3d))

### Miscellaneous Tasks

- **config:** Log the full configuration once at startup ([#55](https://github.com/juspay/hyperswitch-reconciliation/pull/55)) ([`f6456a3`](https://github.com/juspay/hyperswitch-reconciliation/commit/f6456a3042a76028c4dffd53afc86dcd00633b82))

**Full Changelog:** [`2026.11.23.0...2026.12.07.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.23.0...2026.12.07.0)

- - -

## 2026.11.23.0

### Miscellaneous Tasks

- **docker:** Exclude config files from runtime image ([#54](https://github.com/juspay/hyperswitch-reconciliation/pull/54)) ([`bb9cd9b`](https://github.com/juspay/hyperswitch-reconciliation/commit/bb9cd9b6c5227408d0ed3595706b9f59c0c46e5a))

**Full Changelog:** [`2026.11.19.0...2026.11.23.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.19.0...2026.11.23.0)

- - -

## 2026.11.19.0

### Features

- **scheduler:** Add support for `invokr` job scheduler ([#38](https://github.com/juspay/hyperswitch-reconciliation/pull/38)) ([`d4efd19`](https://github.com/juspay/hyperswitch-reconciliation/commit/d4efd191c967d5620976b086c61ceed7b19bfe2a))

### Bug Fixes

- **security:** Harden CI workflows and redact test diagnostics ([#52](https://github.com/juspay/hyperswitch-reconciliation/pull/52)) ([`34bcfb2`](https://github.com/juspay/hyperswitch-reconciliation/commit/34bcfb2cf7edc60af2bab78d5e14da57956f690d))

### Refactors

- **recon-env:** Centralize logging, env, request ID, and config in `recon_env` ([#48](https://github.com/juspay/hyperswitch-reconciliation/pull/48)) ([`4972285`](https://github.com/juspay/hyperswitch-reconciliation/commit/49722856ebcc210d00116e406f3f97837ae4892f))

### Miscellaneous Tasks

- **deps:** Upgrade `invokr_sdk` to v0.6.0 ([#53](https://github.com/juspay/hyperswitch-reconciliation/pull/53)) ([`eb9379b`](https://github.com/juspay/hyperswitch-reconciliation/commit/eb9379bf5cf760fde74dae463ff8c34d63997e22))

**Full Changelog:** [`2026.11.17.1...2026.11.19.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.17.1...2026.11.19.0)

- - -

## 2026.11.17.1

### Features

- **linking:** Add profile-scoped linking processor status endpoint ([#51](https://github.com/juspay/hyperswitch-reconciliation/pull/51)) ([`5fa4bda`](https://github.com/juspay/hyperswitch-reconciliation/commit/5fa4bda315048a435ef14b4d2bab6e48d6ab43ae))

**Full Changelog:** [`2026.11.17.0...2026.11.17.1`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.17.0...2026.11.17.1)

- - -

## 2026.11.17.0

### Features

- **link-config:** Add name and description fields ([#50](https://github.com/juspay/hyperswitch-reconciliation/pull/50)) ([`cec5294`](https://github.com/juspay/hyperswitch-reconciliation/commit/cec52941db3bce21af013e2db379be0fd8e31560))

**Full Changelog:** [`2026.11.16.0...2026.11.17.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.16.0...2026.11.17.0)

- - -

## 2026.11.16.0

### Features

- **reporting:** Add endpoint to generate transaction-flows report ([#26](https://github.com/juspay/hyperswitch-reconciliation/pull/26)) ([`a768921`](https://github.com/juspay/hyperswitch-reconciliation/commit/a768921a97af64ad7d525fa8d3a4f48123fa577f))
- **staging-entry:**
  - Enable archived versions from v2 staging entry list ([#47](https://github.com/juspay/hyperswitch-reconciliation/pull/47)) ([`2894878`](https://github.com/juspay/hyperswitch-reconciliation/commit/28948780919ff0d0eec6f6163fb079306c0bd8b6))
  - Replace coarse statuses with granular ones ([#49](https://github.com/juspay/hyperswitch-reconciliation/pull/49)) ([`419a811`](https://github.com/juspay/hyperswitch-reconciliation/commit/419a8110b631da9121478aa27e627b961ce3ae90))
- **transaction:** Enable archived versions from the v2 transaction list ([#45](https://github.com/juspay/hyperswitch-reconciliation/pull/45)) ([`2b5769a`](https://github.com/juspay/hyperswitch-reconciliation/commit/2b5769ae998c081dc5dd17a4eb8ba0fc01b2740f))

### Bug Fixes

- **errors:** Give every error type its own code block ([#46](https://github.com/juspay/hyperswitch-reconciliation/pull/46)) ([`5317a08`](https://github.com/juspay/hyperswitch-reconciliation/commit/5317a0865ba54a381d19091ce0172d0f2bcbdb51))

**Full Changelog:** [`2026.11.13.1...2026.11.16.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.13.1...2026.11.16.0)

- - -

## 2026.11.13.1

### Bug Fixes

- **auth:** Add recon merchant API key permissions ([#44](https://github.com/juspay/hyperswitch-reconciliation/pull/44)) ([`aac1397`](https://github.com/juspay/hyperswitch-reconciliation/commit/aac13977e959dec5325ebcaa9461cb394918d37e))
- **imports:** Remove redundant self imports ([#43](https://github.com/juspay/hyperswitch-reconciliation/pull/43)) ([`3a9bcf6`](https://github.com/juspay/hyperswitch-reconciliation/commit/3a9bcf6cd399ae0427cc4b9e9c399a211bb527a5))

**Full Changelog:** [`2026.11.13.0...2026.11.13.1`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.13.0...2026.11.13.1)

- - -

## 2026.11.13.0

### Features

- **auth:** Add `merchant_api_key` auth validator ([#37](https://github.com/juspay/hyperswitch-reconciliation/pull/37)) ([`1b9919d`](https://github.com/juspay/hyperswitch-reconciliation/commit/1b9919d0c57028e00f7063767fd3f07011c7c0b1))

**Full Changelog:** [`2026.11.12.0...2026.11.13.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.12.0...2026.11.13.0)

- - -

## 2026.11.12.0

### Features

- **api-key:** Add create, list and update endpoints ([#30](https://github.com/juspay/hyperswitch-reconciliation/pull/30)) ([`dacd217`](https://github.com/juspay/hyperswitch-reconciliation/commit/dacd2174577d91e14c6f0b6bc6fd9a48f1ce4206))

**Full Changelog:** [`2026.11.11.0...2026.11.12.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.11.0...2026.11.12.0)

- - -

## 2026.11.11.0

### Features

- **api-key:** Add key generation, hashing and hash key config ([#24](https://github.com/juspay/hyperswitch-reconciliation/pull/24)) ([`8bc8ac5`](https://github.com/juspay/hyperswitch-reconciliation/commit/8bc8ac5ec4f2d95b8fdd1dae43fe78659023aeaf))

**Full Changelog:** [`2026.11.06.1...2026.11.11.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.06.1...2026.11.11.0)

- - -

## 2026.11.06.1

### Features

- **health:** Add `deep_health` endpoint to check dependencies ([#31](https://github.com/juspay/hyperswitch-reconciliation/pull/31)) ([`196eb93`](https://github.com/juspay/hyperswitch-reconciliation/commit/196eb93101a0d02b4d5f934e26f47d54b3a8c08c))

### Bug Fixes

- **health:** Update health checks for error-stack compatibility ([#40](https://github.com/juspay/hyperswitch-reconciliation/pull/40)) ([`2612746`](https://github.com/juspay/hyperswitch-reconciliation/commit/2612746a4622327613881efafcdfaa10fb1a7851))
- **ingestion:** Remove adyen webhook secrets from response ([#34](https://github.com/juspay/hyperswitch-reconciliation/pull/34)) ([`9b50bd1`](https://github.com/juspay/hyperswitch-reconciliation/commit/9b50bd185a8eddb958e1e4a244f9f967bd687535))

### Miscellaneous Tasks

- **deps:** Bump vulnerable dependencies to their patched versions ([#32](https://github.com/juspay/hyperswitch-reconciliation/pull/32)) ([`4024329`](https://github.com/juspay/hyperswitch-reconciliation/commit/40243296be574ed4f9d6e9cb3fba66fb5a6904d9))

**Full Changelog:** [`2026.11.06.0...2026.11.06.1`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.06.0...2026.11.06.1)

- - -

## 2026.11.06.0

### Bug Fixes

- **linking:** Make entry linking fields non null ([#39](https://github.com/juspay/hyperswitch-reconciliation/pull/39)) ([`330597d`](https://github.com/juspay/hyperswitch-reconciliation/commit/330597d4a1b03ce626ac2d513a9ee7b340658443))

**Full Changelog:** [`2026.11.05.0...2026.11.06.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.05.0...2026.11.06.0)

- - -

## 2026.11.05.0

### Bug Fixes

- **ingestion:** Scope SFTP file access to the configured merchant ([#25](https://github.com/juspay/hyperswitch-reconciliation/pull/25)) ([`969b731`](https://github.com/juspay/hyperswitch-reconciliation/commit/969b73113f781186b2fecbb87f888864d512d168))
- **linking:** Use detailed statuses and defer linking backfill ([#35](https://github.com/juspay/hyperswitch-reconciliation/pull/35)) ([`67ff8dd`](https://github.com/juspay/hyperswitch-reconciliation/commit/67ff8dda5d7a26a61b9570ca4d378248e2a784d3))

**Full Changelog:** [`2026.11.03.0...2026.11.05.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.03.0...2026.11.05.0)

- - -

## 2026.11.03.0

### Miscellaneous Tasks

- **migrations:** Chunk entry linking backfill queries ([#28](https://github.com/juspay/hyperswitch-reconciliation/pull/28)) ([`8b1e59f`](https://github.com/juspay/hyperswitch-reconciliation/commit/8b1e59f38c833c922f4d07c17ca667cd64130f56))

**Full Changelog:** [`2026.11.02.0...2026.11.03.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.11.02.0...2026.11.03.0)

- - -

## 2026.11.02.0

### Features

- **api-key:** Setup `api_key` table and queries ([#15](https://github.com/juspay/hyperswitch-reconciliation/pull/15)) ([`e6a6d8b`](https://github.com/juspay/hyperswitch-reconciliation/commit/e6a6d8b90c7d00c8f9916d15b83eb496e9a6db84))
- **file-storage:** Add support for OCI Object Storage ([#2](https://github.com/juspay/hyperswitch-reconciliation/pull/2)) ([`27b7c9d`](https://github.com/juspay/hyperswitch-reconciliation/commit/27b7c9d8cd231ead9d571d8a4037f12fe57bc7a3))
- **linking:** Implement independent entry linking processor ([#6](https://github.com/juspay/hyperswitch-reconciliation/pull/6)) ([`fe200ce`](https://github.com/juspay/hyperswitch-reconciliation/commit/fe200ce5b40c66d00bb05014ffcdee71ac458c3e))
- **secrets:** Add support for OCI Vault secret management ([#4](https://github.com/juspay/hyperswitch-reconciliation/pull/4)) ([`fb3445a`](https://github.com/juspay/hyperswitch-reconciliation/commit/fb3445a6bdddc4f0363a8c5fbfa1f66971004e7e))

### Bug Fixes

- **auth:** Enforce existing permissions on `profile` and `search_group` APIs ([#20](https://github.com/juspay/hyperswitch-reconciliation/pull/20)) ([`b201985`](https://github.com/juspay/hyperswitch-reconciliation/commit/b2019856f0724341ecbbae6524de8133588735e8))
- **deps:** Update dependencies to reject compromised CAs ([#16](https://github.com/juspay/hyperswitch-reconciliation/pull/16)) ([`5d1dcbf`](https://github.com/juspay/hyperswitch-reconciliation/commit/5d1dcbfc5ba3acfdd64cb4697a08b6d10514675a))

### Refactors

- **recon:** Move database interfaces to `storage_impl` crate ([#17](https://github.com/juspay/hyperswitch-reconciliation/pull/17)) ([`de4aceb`](https://github.com/juspay/hyperswitch-reconciliation/commit/de4aceb7cad2dfdb3e34d97df1c8b763f9586917))

**Full Changelog:** [`2026.10.07.0...2026.11.02.0`](https://github.com/juspay/hyperswitch-reconciliation/compare/2026.10.07.0...2026.11.02.0)

- - -
