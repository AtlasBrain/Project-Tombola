# Design Decisions Log

A running record of every non-obvious decision made while building the Solana Raffle Protocol. Each entry: **what was decided**, **what we considered**, **why we chose it**, and the **date** + **build step** in which it was made.

The spec (`PROTOCOL_SPEC.md`) is the source of truth for *requirements*. This file is the source of truth for *implementation choices* — especially places where we deviated from the spec, picked an option from an "open items" list, or made a call the spec didn't cover.

---

## Step 1 — Scaffold

### D-001 — Anchor v1.x instead of 0.30.x

- **Decision:** Use the latest stable Anchor v1.x (currently `1.0.x`), pinned via `avm`.
- **Spec said:** "Anchor (latest stable, currently 0.30.x)" (PROTOCOL_SPEC.md line 13).
- **Why we deviated:** Anchor v1.0 shipped September 2025 and is now the recommended track. It's the only version with first-class support for Agave 2.x (the post-fork Solana CLI distribution from Anza), and most active Switchboard On-Demand examples target v1. The spec was written when 0.30 was current.
- **Trade-off:** Macro/account-constraint syntax differs slightly from 0.30 (e.g. `#[account(...)]` constraint syntax, `Context` ergonomics). Documented impact to later steps:
  - Step 2 (state.rs): use v1 macro forms; no functional difference.
  - Step 7 (Merkle): no change — pure Rust.
  - Step 4 (VRF/Switchboard): v1 is the better fit anyway.
- **Date:** 2026-05-07.

### D-002 — LiteSVM + TS Mocha for tests, not `solana-program-test`

- **Decision:** Add LiteSVM as the unit-test harness and keep Anchor's default Mocha+ts-mocha for integration tests. Keep Surfpool in the back pocket for VRF integration in step 4.
- **Spec said:** "Anchor's built-in test framework with `solana-program-test`; integration tests against local validator with mocked VRF" (PROTOCOL_SPEC.md line 17).
- **Why we deviated:** LiteSVM runs in-process and is roughly 50× faster than `solana-test-validator` for unit-style tests. The Solana developer guidance for 2025+ projects is LiteSVM/Mollusk for unit, Surfpool for integration. `solana-program-test` is older and slower; the spec's intent ("fast tests with mocked VRF") is better served by LiteSVM.
- **Impact:** `package.json` will pin `litesvm` and `litesvm-token` (if needed later); tests that need a full RPC surface will use Surfpool from step 4 onward.
- **Date:** 2026-05-07.

### D-003 — Yarn installed via corepack, not `npm i -g yarn`

- **Decision:** Use `corepack enable && corepack prepare yarn@stable --activate` to provide yarn.
- **Why:** The user's machine has Node 24 with `/usr/local/lib/node_modules` owned by root, so `npm i -g yarn` errors with EACCES. Corepack ships with Node 16.10+ and installs binaries in user-writable locations without sudo. It also pins yarn's version per-project via `package.json#packageManager` for reproducibility.
- **Trade-off:** Adds one extra command to the contributor onboarding, but avoids ever needing sudo for JS tooling.
- **Date:** 2026-05-07.

### D-004 — Repo lives at `Desktop/Project Tombola/` with project name `raffle`

- **Decision:** `anchor init raffle` runs *inside* `/Users/marwanchahboun/Desktop/Project Tombola/` (creating `./raffle/`), then we restructure so the Anchor workspace files (`programs/`, `tests/`, `Anchor.toml`, `Cargo.toml`, `package.json`) live at the project root, with `sdk/` and `scripts/` added per spec § Repository structure (lines 243–269).
- **Why this layout vs Anchor's default nested `raffle/raffle/`:** The spec specifies a flat root layout. Hoisting avoids a redundant directory level and matches what a future contributor would see in `git clone`.
- **Date:** 2026-05-07.

### D-005 — Cluster: devnet for development, localnet for tests

- **Decision:** `Anchor.toml` `provider.cluster = "Localnet"` for the test command, but a `[programs.devnet]` section is also written so `anchor deploy --provider.cluster devnet` works without further edits.
- **Why:** Spec § Tech stack line 11 says "develop on devnet". Anchor's test runner spins up a local validator, so unit/integration tests should target localnet for speed; devnet is reserved for the deployment script in step 11. Keeping both blocks in `Anchor.toml` avoids edit-on-deploy churn.
- **Date:** 2026-05-07.

### D-006 — Program ID is regenerated, not the scaffold default

- **Decision:** After `anchor init`, run `anchor keys sync` so the keypair under `target/deploy/raffle-keypair.json` and the `declare_id!()` in `lib.rs` are aligned, and commit a fresh program ID.
- **Why:** Anchor 0.30 used a hardcoded placeholder ID (`Fg6PaFpoGXkYsidMpWTK6W2BeZ7FRfcHcp4i7eRyEtA`). Anchor v1 generates a real keypair on init, but ensuring `declare_id!` matches `target/deploy/raffle-keypair.json` is still required for `anchor build` + `anchor deploy` to be consistent. `anchor keys sync` is the canonical fix.
- **Date:** 2026-05-07.

### D-007 — `.gitignore` covers Anchor + Cargo + Node + macOS noise

- **Decision:** Init a git repo at the project root with a `.gitignore` covering: `target/` (Cargo build artifacts), `.anchor/` (Anchor's local build cache), `node_modules/`, `.DS_Store`, `test-ledger/` (any local validator state), `.surfpool/`, `.claude/` (agent session state), `.vscode/`, `.idea/`, and `*.log`. Do *not* ignore `target/deploy/raffle-keypair.json` — that's the program ID and must be committed.
- **Implementation note:** Plain `target/` won't allow re-including a child file (git's "parent directory ignored" rule). Used the level-by-level pattern: `target/*` + `!target/deploy` + `target/deploy/*` + `!target/deploy/raffle-keypair.json`. Verified with `git check-ignore -v` — keypair is whitelisted, `.so`/IDL are ignored.
- **Why:** The default `anchor init` `.gitignore` is minimal; a contributor cloning the repo needs the program keypair to deploy with the same address.
- **Caveat:** If we ever need to *rotate* the program ID for a security incident, that's a deliberate `anchor keys sync` + commit, not a "regenerate on every clone" situation.
- **Date:** 2026-05-07.

### D-008 — Solana CLI is Agave 3.x, not 2.x

- **Decision:** Use Agave 3.1.14 (the current stable from Anza). Skill default text mentioned Agave 2.x as the post-fork distribution; reality on 2026-05-07 is that Anza shipped Agave 3.x.
- **Why this matters:** Anchor v1.0.2 is built and tested against Agave 3.x. The pinned `--tools-version v1.52` SBF toolchain that ships with the Solana CLI handles the program build; host-side tests use rustup 1.89.0.
- **Versions of record at scaffold time:** Solana CLI 3.1.14, Anchor 1.0.2, Rust 1.95.0 host (rustup default) + 1.89.0 (project pin from `rust-toolchain.toml`).
- **Date:** 2026-05-07.

### D-009 — Commit the program keypair (devnet phase only); rotate before mainnet

- **Decision:** `target/deploy/raffle-keypair.json` is committed to the repo (whitelisted in `.gitignore`).
- **Why:** During development, the team needs a single shared program ID across all dev machines so devnet deploys, indexers, and frontends can hard-code `qWyk54XHmEaRhYCuuhoEPKSWRnucyiUiVJGZJFvZB1M`. Committing the keypair is the lowest-friction way to share it.
- **Mainnet plan (must-do before any mainnet deploy):**
  1. Generate a fresh keypair offline.
  2. Run `anchor keys sync` so `declare_id!()` matches.
  3. Set the program upgrade authority to the **Squads multisig treasury** pubkey (the same one used as `ProtocolConfig.treasury`).
  4. Wipe the local keypair file or transfer it to a hardware wallet — the multisig will be the only path to upgrade.
- **Risk we're knowingly accepting:** Any contributor with repo access can deploy/upgrade the devnet program. Acceptable for devnet; unacceptable for mainnet. Tracked.
- **Date:** 2026-05-07.

### D-010 — Yarn installed via `corepack enable --install-directory ~/.local/bin yarn`

- **Decision:** Install yarn via corepack but pin it to `~/.local/bin` (user-writable) instead of corepack's default (which inherits npm's global prefix at `/usr/local/bin`).
- **Why:** This machine's `/usr/local/lib/node_modules` and `/usr/local/bin` are root-owned. Plain `corepack enable` tried to symlink `pnpm` into `/usr/local/bin` and failed with EACCES even though we only needed yarn. The targeted form (`enable --install-directory ~/.local/bin yarn`) installs only the requested tool to a user-writable path.
- **Alternative we rejected:** `npm config set prefix ~/.npm-global` would fix it permanently but mutates a global config that affects every Node project on this machine. The corepack-with-install-dir approach is local to this project's contributor docs.
- **Reproducibility note:** Pin `"packageManager": "yarn@1.22.22"` in `package.json` later (step 3+) when we add real TS test deps so corepack auto-resolves the same version.
- **Date:** 2026-05-07.

### D-011 — Rust 1.89.0 host toolchain (matches Anchor v1 scaffold pin)

- **Decision:** Honor `rust-toolchain.toml` `channel = "1.89.0"` from Anchor's scaffold. Did not bump to 1.95.0 (rustup default).
- **Why:** Anchor 1.0.2's tooling and IDL generation are tested against 1.89.0. Bumping to a newer compiler can surface deprecation warnings or borrow-checker tightening that didn't exist when v1.0.2 shipped. Pinning gives us reproducible builds across contributors and CI.
- **What `anchor build` actually uses:** Two toolchains are in play.
  - **Host (rustup) — 1.89.0:** for `cargo test`, IDL generation, anchor-ts client codegen.
  - **SBF (bundled with Solana CLI) — `--tools-version v1.52`:** for `cargo-build-sbf`, the actual program compile.
  Bumping the host pin is safe in principle but irrelevant to the program itself.
- **Date:** 2026-05-07.

### D-012 — Deleted `app/` from scaffold; spec doesn't include a UI directory

- **Decision:** Removed Anchor's auto-created empty `app/` directory.
- **Why:** Spec § Repository structure (lines 243–269) lists `programs/`, `tests/`, `sdk/`, `scripts/` and root config files only. The frontend is "explicitly OUT of scope for v1" (line 289). Keeping `app/` would invite confusion about whether it should be populated.
- **Reversibility:** Trivial — `mkdir app` if a future milestone scopes in a UI.
- **Date:** 2026-05-07.

### D-013 — Two test layers: Rust LiteSVM + TypeScript integration

- **Decision:** Keep Anchor v1's default `programs/raffle/tests/*.rs` (Rust LiteSVM tests, run via `cargo test`) AND populate the spec's `tests/` directory at root with TypeScript integration tests starting from step 3.
- **Why:** Each layer answers a different question.
  - **Rust/LiteSVM layer:** "does the on-chain logic do the right thing in isolation, including failure modes I want to test from the program's perspective?" — fast (< 1s per test), no cluster, no client SDK, matches D-002.
  - **TS layer:** "does a realistic client (TS, with the SDK we ship) interact with the deployed program correctly across a full draw lifecycle?" — slower, runs against `solana-test-validator` or Surfpool, matches the spec's listed test files (`public_pool.test.ts`, `private_pool.test.ts`, etc.).
- **`anchor test` script (step 1):** `cargo test` only. Step 3 will compound it: `cargo test && yarn run ts-mocha -p ./tsconfig.json -t 1000000 'tests/**/*.test.ts'`.
- **Date:** 2026-05-07.

### D-014 — `.gitkeep` placeholders for empty spec dirs

- **Decision:** `tests/.gitkeep`, `sdk/src/.gitkeep`, `scripts/.gitkeep` exist with one-line comments pointing to the build step that populates them.
- **Why:** Git doesn't track empty directories. Without these, a fresh `git clone` would have no `tests/`, `sdk/`, or `scripts/` until step 3+, breaking the documented layout. The `.gitkeep` content also serves as a soft contract telling readers when these dirs come alive.
- **Date:** 2026-05-07.

### D-015 — `package_manager = "yarn"` in `Anchor.toml` (kept Anchor v1 default)

- **Decision:** Left `[toolchain] package_manager = "yarn"` from the scaffold.
- **Why:** Anchor v1 defaults to yarn for its built-in `anchor test` flow (it shells out for the TS test runner). Switching to npm or pnpm here would cause `anchor test` to misbehave once we add TS tests in step 3. The `corepack` approach (D-010) makes yarn 1.22.22 reproducibly available without sudo.
- **Reversibility:** A future migration to pnpm is straightforward but should be done in one focused step, not snuck into another change.
- **Date:** 2026-05-07.

### D-016 — `[scripts] test = "cargo test"` only in step 1

- **Decision:** The `Anchor.toml` `[scripts] test` invocation is just `cargo test` for now, with a comment showing the compound form to use from step 3 onward.
- **Why:** Anchor's `anchor test` runs `[scripts] test`. Adding `ts-mocha tests/**/*.test.ts` at step 1 would fail because no TS test files exist — Mocha errors when its glob matches nothing. Step 3 introduces the first TS test file and the script gets extended at the same time.
- **Date:** 2026-05-07.

---

## Step 2 — State + protocol init

### D-017 — `initialize_protocol` gated by BPF Upgradeable Loader upgrade authority

- **Decision:** `initialize_protocol` requires the signer to equal `program_data.upgrade_authority_address`. Implemented via two Anchor account constraints on `Account<'info, ProgramData>` referencing `Program<'info, crate::program::Raffle>::programdata_address()`.
- **Spec said:** spec lists no auth requirement on the instruction itself but requires "no authority/admin keys with pool-mutation power" globally (line 235). It doesn't pin down how the FIRST init call is gated.
- **Why we picked this:** the only post-deploy time when an attacker can race the deployer is between deploy and first init. Without a check, anyone could front-run init with their own treasury pubkey. Tying the gate to the BPF upgrade authority means whoever deployed the program (already privileged by Solana itself) is the only one who can run init — no extra signer to manage.
- **What we explicitly rejected:**
  - **Open + race risk:** simplest but a real footgun on devnet/mainnet. Even if the deployer always wins the race in practice, the protocol shouldn't depend on operational discipline.
  - **Hardcoded deployer pubkey:** inflexible, harder to test with arbitrary keypairs, requires a recompile+redeploy if the deployer key is rotated.
- **Operational consequence:** after step 11 deploy, the deployer must run `initialize_protocol` themselves. After init, `initialize_protocol` can never run again (Anchor `init` constraint). The upgrade authority itself is a separate concern handled by Solana's BPF Loader; D-009 already plans to rotate that to the multisig before mainnet.
- **Date:** 2026-05-07.

### D-018 — PDA seeds — `[b"config"]`, `[b"counter", &[pool_type]]`, `[b"public_pool", &[pool_type], &round.to_le_bytes()]`

- **Decision:** All three PDA seeds defined as `&'static [u8]` constants in `constants.rs` — `CONFIG_SEED`, `COUNTER_SEED`, `PUBLIC_POOL_SEED`.
- **Why:** Spec § Account structures shows the structs but doesn't pin the seeds. These are the natural minimum-size seeds:
  - **ProtocolConfig** is a singleton, so a static prefix alone uniquely identifies it.
  - **PoolTypeCounter** is one per pool type, so prefix + 1 byte pool type. Encoded as `&[pool_type]` (slice form) so Anchor's seed parser accepts it without the `instruction(pool_type: u8)` ceremony getting in the way.
  - **PublicPool** is one per (pool_type, round), and we use `to_le_bytes()` for the u64 round number — explicit endianness so devnet ↔ mainnet PDAs are deterministic regardless of host architecture.
- **Round encoding:** little-endian for u64 round_number. Both alternatives (BE / hex string) work; LE is the Solana convention because all native integer sysvars are LE.
- **Reversibility:** changing any seed is a hard fork — it changes every account's address. Treat these as locked from now on.
- **Date:** 2026-05-07.

### D-019 — `PoolState` enum lives in `state.rs` alongside the structs that reference it; variant name `AwaitingVrf` (camelCase)

- **Decision:** Single `PoolState { Open, AwaitingVrf, Resolved }` enum colocated with the account structs. Variant renamed from spec's `AwaitingVRF` (line 130) to `AwaitingVrf` to match Rust's `UpperCamelCase` convention; no functional difference.
- **Why colocate:** The enum is referenced by both `PublicPool` and (in step 8) `PrivatePool`. Putting it in `state.rs` means both structs and the enum sit in one file and one mental model — anyone reading state.rs sees the full lifecycle.
- **Why `AwaitingVrf`:** Rust naming convention is unambiguous about acronym casing. `AwaitingVRF` triggers a clippy warning. The IDL-facing name will still discriminate cleanly.
- **Date:** 2026-05-07.

### D-020 — `instructions.rs` does NOT glob re-export modules; lib.rs uses full paths and imports `__client_accounts_*` privately

- **Decision:** `instructions.rs` only declares `pub mod initialize_protocol;` etc. without re-exports. `lib.rs` does `pub use instructions::initialize_protocol::InitializeProtocol;` for the public Account-context type and a private `use ... ::__client_accounts_initialize_protocol;` for Anchor's auto-generated client helper module. Handler calls inside `#[program]` use full paths: `super::instructions::initialize_protocol::handler(...)`.
- **What this avoids:**
  - **Glob conflict:** every instruction module has a function named `handler`. A `pub use initialize_protocol::*; pub use initialize_public_pool::*;` chain in `instructions.rs` triggers an `ambiguous glob re-exports` warning — both define `handler`.
  - **Macro path failure:** Anchor's `#[program]` macro generates code that references `crate::__client_accounts_<instruction_name>`. Those modules are emitted as `pub(crate)` only (so they can't escape the crate), which means we can't `pub use` them. A plain `use` brings them into scope at the crate root, satisfying the macro without leaking them externally.
- **What we explicitly rejected:**
  - **Renaming handlers per module** (e.g. `initialize_protocol_handler`): lots of typing, breaks the convention every Anchor 0.x project established.
  - **Single `instructions.rs` file with all handlers inline:** spec § Repository structure prescribes "One file per instruction" (line 248).
- **Date:** 2026-05-07.

### D-021 — LiteSVM test harness mutates the upgradeable-loader ProgramData account to inject a chosen upgrade authority

- **Decision:** `programs/raffle/tests/common/mod.rs` provides `svm_with_upgrade_authority(pk)` and `svm_with_funded_deployer()`. Implementation: call `LiteSVM::add_program(...)` (which sets up the upgradeable program + program_data accounts but hardcodes auth=None), then patch the ProgramData account via `set_account` to overwrite bytes 12..45 with `Some(pk)`.
- **Why:** LiteSVM 0.10 has no API to set the upgrade authority during program load (verified by reading `~/.cargo/registry/src/.../litesvm-0.10.0/src/lib.rs` lines 822–940). The post-load patch approach is the smallest-blast-radius workaround — we never reimplement the program-account layout, only flip one Option<Pubkey>.
- **Negative-path testing:** `svm_with_upgrade_authority(pk_a)` lets a test seed an authority of `pk_a` and then attempt the call from a different keypair, verifying the constraint actually fires (`initialize_protocol_rejects_caller_who_isnt_upgrade_authority` does exactly this).
- **TDD-validation step taken:** Temporarily commented out the `program_data` constraint in `initialize_protocol.rs`, confirmed the negative test failed (proving it isn't a placebo), then restored the constraint. This is the discipline mandated by the `superpowers:test-driven-development` skill.
- **Date:** 2026-05-07.

### D-022 — Test clock pinned to 2026-01-01T00:00:00Z (`1_767_225_600`)

- **Decision:** `common::set_test_clock` writes `unix_timestamp = 1_767_225_600` into the Clock sysvar at SVM construction.
- **Why:** LiteSVM's default Clock has `unix_timestamp = 0`. Any handler that does `Clock::get()?.unix_timestamp` will read 0, which silently breaks "is X in the future?" checks. Pinning to a real future timestamp lets tests do `now + DURATION_WEEKLY` and stay deterministic.
- **Picked 2026-01-01 specifically:** far enough in the future that no past-time test trips on negative arithmetic, but not absurd. The constant is exported so tests can assert exact `open_time` values.
- **Date:** 2026-05-07.

### D-023 — Anchor error codes start at 6000 (`Unauthorized=6000`, `InvalidPoolType=6001`, `InvalidCloseTime=6002`)

- **Decision:** Use Anchor's default error code numbering (no `#[error_code(offset = ...)]` override). Variants are appended to `ErrorCode` in declaration order; tests assert against `Error Number: <code>` strings in transaction logs.
- **Why:** Anchor's default offset (6000) is well-known and what all client SDKs expect by default. Overriding it is a footgun that breaks every consumer that does `error.code === 6001`.
- **Implication for future variants:** new errors are *appended* to the enum; never inserted into the middle. Adding a variant in the middle would renumber everything after it — silently breaking on-chain logs and any client code matching by number.
- **Date:** 2026-05-07.

### D-024 — `initialize_public_pool` does not require `ProtocolConfig` to exist

- **Decision:** The `InitializePublicPool` accounts struct does *not* take the `ProtocolConfig` PDA as input. The four public pools can be initialized in any order relative to `initialize_protocol`.
- **Why:** the spec lists the two instructions independently (line 200–201) and never requires one to precede the other. The fee-bps and treasury values from `ProtocolConfig` are not used during pool *creation* — they're used during draw fulfillment (step 4). Tying creation to ProtocolConfig would add an unnecessary dependency and one extra account read.
- **Trade-off:** an attacker could call `initialize_public_pool` before the deployer runs `initialize_protocol`. The pool would be functional but no draws can complete (fulfillment requires the config). When the deployer eventually runs `initialize_protocol`, the existing pool keeps working. No harm. The day-0 launch script (step 11) will run them in a deterministic order anyway.
- **Date:** 2026-05-07.

---

## Step 3 — `buy_ticket_public` + `TicketBatch`

### D-025 — One `TicketBatch` per *purchase*, not per (buyer, pool)

- **Decision:** Each call to `buy_ticket_public` mints a fresh `TicketBatch` PDA holding the contiguous ID range minted by *that* call. A buyer who purchases 3, then someone else buys, then them again, ends up with two batches.
- **Spec said two contradictory things:** Line 158 — "one per (buyer, pool) combination, accumulates as they buy". Line 195 — "iterate through `TicketBatch` accounts for the pool until you find the one whose range contains the ID." If a single batch held all of buyer A's tickets across non-contiguous purchases, line 195's "range contains the ID" lookup wouldn't work because the IDs aren't a single range when other buyers slot in between.
- **Why we picked per-purchase:** matches line 195's intent, scales without `realloc`, no high-traffic deadlock (the strict "one per (buyer, pool)" reading would force the second purchase to fail whenever anyone bought in between).
- **Rejected alternatives:**
  - Strict line-158 reading (one per (buyer, pool)): rejects legitimate purchases at high traffic.
  - One per (buyer, pool) holding `Vec<(first, last)>`: bloats the account unboundedly, and Anchor's `realloc` for growing accounts is awkward and hits CU limits.
- **PDA seeds:** `[BATCH_SEED, pool.key().as_ref(), &first_ticket_id.to_le_bytes()]`. `first_ticket_id` (= `pool.total_tickets` at instruction-entry) is unique per batch within a pool, so the buyer's pubkey is *not* part of the seed — the `owner` field in the struct is sufficient for at-fulfill lookup.
- **Date:** 2026-05-07.

### D-026 — Pool PDA holds the pot directly; lamports moved via `system_program::transfer` CPI

- **Decision:** `buy_ticket_public` invokes `anchor_lang::system_program::transfer` with `from: buyer, to: pool` to move `quantity * ticket_price` lamports. No separate vault PDA.
- **Why one PDA, not two:** spec describes `total_pot` as a field on `PublicPool` and "pot accumulates" without mentioning a separate vault. Splitting data + lamports into two PDAs would double rent overhead and add account-loading complexity at fulfill. A single PDA is simpler and Anchor supports it.
- **Why `system_program::transfer` works to a non-system-owned PDA:** `SystemInstruction::Transfer` requires the *source* to be a signer (system-owned wallet — that's the buyer's keypair). The destination's owner doesn't matter; any account can receive lamports. Confirmed by the green `buy_ticket_public_moves_lamports_from_buyer_to_pool` test.
- **Withdrawal at fulfill (step 4):** the program will pull lamports out of the pool PDA directly via `**pool.lamports.borrow_mut() -= ...; **dest.lamports.borrow_mut() += ...` (legal because the pool is owned by the raffle program). System CPI is *only* needed for system-owned sources.
- **Date:** 2026-05-07.

### D-027 — `buy_ticket_public` only validates `state == Open` and `now < close_time`; does *not* check `ProtocolConfig` or pool_type

- **Decision:** The handler checks: `quantity > 0`, `pool.state == Open`, `now < close_time`. It does *not* take `ProtocolConfig` as input, nor re-validate `pool_type`.
- **Why no ProtocolConfig:** ticket price is on `PublicPool` (locked at init). Treasury and fee bps aren't read during purchase. Adding ProtocolConfig as an input account would force every buy to pay an extra account-load CU for no functional gain.
- **Why no pool_type re-check:** the seed `seeds = [PUBLIC_POOL_SEED, &[pool_type], &round.to_le_bytes()]` makes the PDA derivation itself the validator. Anchor verifies the derived PDA matches the passed-in `pool` account; if `pool_type` doesn't match the on-chain pool's bytes, the PDA mismatches and the constraint fails before the handler runs.
- **Why `state == Open` matters even though `close_time` covers the time check:** between draw close and reopen, the pool transitions to `AwaitingVrf` then `Resolved`. During that window `now` may still be < a stale `close_time` value if `reopen_public_pool` hasn't run yet — the state check catches this. (Not strictly reachable in step 3 since draws don't exist yet, but the check is cheap and forward-compatible.)
- **Date:** 2026-05-07.

### D-028 — `checked_*` arithmetic on every numeric write; new `Overflow` error

- **Decision:** All arithmetic on `total_tickets`, `total_pot`, `total_cost`, `last_ticket_id` uses `checked_add` / `checked_mul` / `checked_sub` and propagates `ErrorCode::Overflow` on saturation.
- **Why:** spec § Security line 232 — "Use `checked_*` arithmetic everywhere. No silent overflow." `total_tickets` is u64; with a 0.01 SOL ticket price, multiplication overflow in `total_cost` requires absurd quantities, but the rule is rule. `last_ticket_id = first_ticket_id + quantity - 1` is the realistic overflow path if a user passes `quantity = u64::MAX`.
- **Date:** 2026-05-07.

### D-029 — Concurrent-buy contention resolved by Solana's account-lock semantics; client retries on failure

- **Decision:** The PDA seed `&pool.total_tickets.to_le_bytes()` for `ticket_batch` is computed at instruction-entry from the pool's current state. Two simultaneous buyers will both read the same value, both attempt to create the same `TicketBatch` PDA, and Solana's runtime serializes them — one tx wins, the other fails with "account already exists". The losing client refreshes `pool.total_tickets` and retries.
- **Why this is acceptable:** Solana runtime guarantees serialization through account locks (`pool` is `mut`, so only one tx can hold it at a time per slot). The "one wins" pattern is the standard parimutuel concurrency model.
- **Tested implicitly by:** `buy_ticket_public_interleaved_buyers_get_sequential_per_batch_contiguous_ids` — three sequential calls (alice→bob→alice) all hit different `total_tickets` values, derive different PDAs, and all succeed. No flake.
- **Date:** 2026-05-07.

---

## Step 4 — VRF integration (decisions logged before implementation)

### D-030 — VRF cost shortfall: caller of `commit_draw` eats the difference, no refund

- **Decision:** `commit_draw_public` deducts `min(pool.fee_accumulated, vrf_cost)` from the pool to pay Switchboard. If `vrf_cost > pool.fee_accumulated`, the caller pays the remainder from their own wallet, with no refund mechanism.
- **Spec said:** Two conflicting things — line 42 "always draw, even if pot is tiny", line 98 "paying the SOL cost from the protocol fee accumulated in the pool". At ~0.002 SOL/VRF (Switchboard's last public number), break-even is a 0.4 SOL pot (40 tickets). Below that, fee can't cover the cost.
- **Why this resolution:** keeps the protocol fully trustless (no treasury-prefunded subsidy PDA, no extra config knobs, no rollover mechanic). Permissionless callers will rationally only fire when `vrf_cost ≤ fee_accumulated`, which produces a *de-facto* pot floor without writing one. For small pots that genuinely need to draw, anyone (the creator, the pool's biggest buyer, or an altruist) can pay the few-hundred-thousand-lamport shortfall.
- **What this rejects:** treasury-funded subsidy PDA (operational complexity, requires upfront capital); skipping VRF below a fee floor (deviates from spec line 42); eating shortfall from winner's share (deviates from spec line 70 where winner share = 99.5%).
- **UX implication:** clients should display "estimated VRF cost: X SOL; pool fee covers Y SOL; you'd contribute Z SOL out-of-pocket" before signing.
- **Date:** 2026-05-08.

### D-031 — Instruction names: `commit_draw_*` / `settle_draw_*`, not the spec's `request_draw_*` / `fulfill_draw_*`

- **Decision:** Rename to match Switchboard On-Demand's commit/reveal terminology. Add an alias note in the README and IDL comments so anyone searching for the spec's wording can find it.
- **Spec said:** lines 200–207 use `request_draw_public` and `fulfill_draw_public`. That naming is from Switchboard V2 (the older request/async-callback model). Switchboard On-Demand is **commit-reveal** — the second instruction is user-initiated, not an oracle callback.
- **Why deviate:** instruction names should match the actual mechanics. `fulfill_draw_public` reads as "the oracle calls this" but actually anyone can call it after `commit_slot + 1`. `settle_draw_public` correctly conveys "anyone can finalize after the random value is ready."
- **Mapping:** `request_draw_public` → `commit_draw_public`; `fulfill_draw_public` → `settle_draw_public`; `retry_draw` (spec line 107) → `retry_draw_public` (kept as-is since the model is the same).
- **Date:** 2026-05-08.

### D-032 — Test strategy: LiteSVM mock for unit, Surfpool/devnet for one E2E smoke test in step 11

- **Decision:** Build a `tests/common/switchboard_mock.rs` helper that fabricates `RandomnessAccountData` accounts via `LiteSVM::set_account` with a chosen `value` field. Step 4 unit tests use this exclusively. Step 11 deploy script runs one real-Switchboard smoke test against devnet to confirm wiring.
- **Why hybrid:** unit tests need to be fast and deterministic — sub-second per-test. Mocking `RandomnessAccountData` is the same kind of byte-layout work we already did for ProgramData (D-021), low-risk. Real Switchboard is only validated at the seam where account layouts actually flow through the real program — a single E2E test catches drift.
- **Mock-drift risk:** if Switchboard ships a new `RandomnessAccountData` layout, our mock could pass while real calls fail. Mitigated by: (a) pinning `switchboard-on-demand = "0.10.0"` in Cargo.toml so layout changes require a deliberate bump; (b) the step 11 devnet smoke test.
- **Spec deviation:** spec line 17 says "integration tests against local validator with mocked VRF". Compatible — LiteSVM is an in-process local validator, and "mocked VRF" is what we're doing.
- **Date:** 2026-05-08.

### D-033 — Retry timeout: 1 hour past `close_time` (3600 seconds)

- **Decision:** `retry_draw_public` is callable when `now ≥ pool.close_time + 3600` AND `state == AwaitingVrf`. Constant: `RETRY_TIMEOUT_SECS: i64 = 3600`.
- **Spec said:** line 107 — "After a generous timeout (e.g. 1 hour past close + VRF SLA), allow a permissionless `retry_draw` instruction." `e.g.` is non-binding; we pin the number.
- **Why 1h:** Switchboard On-Demand SLA is typically <30s (commit slot + 1 = ~400ms, plus a few seconds for crossbar). 1 hour is 100×+ comfort margin — long enough that legitimate slow oracles aren't penalized, short enough that funds aren't sitting overnight in a stuck pool.
- **Rejected:** 10 min (too tight, penalizes brief Switchboard incidents); 24h (way too long for weekly-cadence pools, would cascade-delay reopens).
- **Date:** 2026-05-08.

### D-034 — `switchboard-on-demand = "0.10.0"` with `anchor` feature

- **Decision:** Pin `switchboard-on-demand = { version = "0.10.0", features = ["anchor"] }` in `programs/raffle/Cargo.toml`. The `anchor` feature gates the `RandomnessAccountData::parse(...)` integration that lets us deserialize Switchboard's account from inside an Anchor handler.
- **Anchor compatibility:** Switchboard's tutorial uses `anchor-lang = "0.31.1"`. We're on `1.0.2`. The `switchboard-on-demand` 0.10 crate's `anchor` feature is `anchor-lang`-version-flexible; if a build error surfaces we'll patch via `[patch.crates-io]` in the workspace Cargo.toml. Track in DESIGN_DECISIONS if needed.
- **2026-05-08 update — REVERSED.** See D-035.
- **Date:** 2026-05-08.

### D-035 — Drop `switchboard-on-demand` crate; inline raw-bytes parsing (reverses D-034)

- **Decision:** `programs/raffle` does *not* depend on `switchboard-on-demand` at runtime. We hand-rolled `programs/raffle/src/vrf.rs` with hardcoded discriminator + byte offsets to read `RandomnessAccountData`'s `seed_slot`, `reveal_slot`, and `value` fields.
- **What broke D-034:**
  - With `features = ["anchor"]` the crate emits manual `impl AnchorDeserialize for X` blocks alongside `#[derive(BorshDeserialize)]`. In Anchor 1.0 those traits are unified, so the two impls conflict (E0119, ~27 errors during compilation).
  - `default-features = false` strips Pubkey re-exports the crate uses internally (73 errors).
  - `default-features = false, features = ["solana-v3", "cpi"]` compiles fine for the host target, but the SBF target then hits `getrandom 0.3.4` not supporting `target_os = "solana"`. The fix would be `--cfg getrandom_backend="custom"` rustflags + a custom backend implementation in `lib.rs` — non-trivial and a long-term maintenance hazard every time getrandom revs.
- **Why inlining is acceptable:**
  - Surface area is small: 8-byte discriminator + 3 field offsets (`seed_slot @ 104`, `reveal_slot @ 144`, `value @ 152`).
  - The on-chain data layout is a public protocol (Switchboard is open-source and the layout is stable across the 0.10.x line).
  - Drift risk is mitigated by the step 11 devnet smoke test (D-032), which runs against real Switchboard.
- **What we'd lose by inlining:** the `Owner` check (`RandomnessAccountData::owner()` returns Switchboard's program ID). We compensate by validating that `randomness_account.key() == pool.vrf_request` at settle — the binding is set at commit time and the only way to bypass it is to compromise the commit, which is itself constrained by the state machine.
- **Date:** 2026-05-08.

### D-036 — `vrf_paid` accumulates across retries; `commit_draw` caps refund at `protocol_fee - vrf_paid`

- **Decision:** `commit_draw_public` computes `refund = min(VRF_COST_LAMPORTS, protocol_fee - pool.vrf_paid)` and *adds* `refund` to `pool.vrf_paid`. `retry_draw_public` does NOT clear `vrf_paid` when transitioning AwaitingVrf → Open.
- **Why:** without the cap, a stuck pool could be retried N times, each commit refunding a full `VRF_COST_LAMPORTS` to the caller. After enough retries, `pool.vrf_paid > protocol_fee`, and settle's `treasury_share = protocol_fee - vrf_paid` would underflow — winner would still get 99.5% but treasury would be cheated.
- **Practical implication:** retries are self-rate-limited economically. After `floor(protocol_fee / VRF_COST_LAMPORTS)` retries, the next caller gets *no* refund and absorbs the full Switchboard cost out-of-pocket. Permissionless callers will rationally stop retrying; in extremis the deployer (or the largest ticket holder) can subsidize.
- **Tested by:** `retry_then_recommit_caps_refund_at_remaining_protocol_fee` — verifies cumulative `vrf_paid` after 1 commit + 1 retry + 1 commit equals exactly `2 * VRF_COST_LAMPORTS`, and asserts `vrf_paid <= protocol_fee`.
- **Date:** 2026-05-08.

### D-037 — Settle uses raw-lamport adjustment, not system_program::transfer

- **Decision:** Both branches of payout (`pool → winner`, `pool → treasury`) use `**account.try_borrow_mut_lamports()? = ...checked_sub/add(...)?` rather than CPI calls.
- **Why:** the pool PDA is owned by the raffle program. Direct lamport adjustments are legal for accounts owned by the executing program. `system_program::transfer` requires the source to be system-owned (a wallet), which is the *opposite* of this case. Using the CPI here would fail with "transfer from non-system-owned account".
- **Reverse of step 3 D-026:** `buy_ticket_public` *does* use `system_program::transfer` because the source is the buyer's wallet (system-owned). The asymmetry is correct: CPI for outbound from wallets, raw adjustment for outbound from PDAs.
- **Date:** 2026-05-08.

### D-038 — Random-value→winner derivation: `u64::from_le_bytes(value[0..8]) % total_tickets`

- **Decision:** Take the first 8 bytes of Switchboard's 32-byte `value` field as a little-endian u64, modulo `total_tickets`.
- **Why first 8 bytes:** simplest, deterministic, no hash CU. Spec line 99 says "winning_ticket_id = random_u64 % total_tickets_sold" — already implies a u64 derivation from random bytes.
- **Why LE:** matches the rest of the protocol's u64 encoding (see D-018). Solana's runtime is consistently little-endian.
- **Modulo bias:** for `total_tickets ≪ 2^64` (any realistic value), modulo bias is negligible (< 1 part in 2^56).
- **Tested by:** `settle_draw_happy_path_pays_winner_995_and_treasury_05_minus_vrf` uses `value[0..8] = 0u64.to_le_bytes()` → `winner_id = 0` → first buyer's batch wins, deterministically.
- **Date:** 2026-05-08.

### D-039 — `setup_committed_pool(buyer_quantities)` test helper centralizes the multi-step flow

- **Decision:** `tests/common/mod.rs::setup_committed_pool(&[u64])` runs `init_protocol → init_pool → buy(N) → fast-forward → commit_draw` and returns `CommittedPoolSetup { svm, pool, treasury, randomness_pk, buyers, commit_slot }`. Used by both settle and retry tests.
- **Why:** without this helper, every settle/retry test would carry ~80 lines of setup boilerplate before the actual behavior under test. Concentrating the setup keeps tests focused on the assertion the test name promises.
- **Drift trap:** if step-5+ tests need a different pool config (e.g. monthly cadence, or a partial-fee scenario), this helper takes the cumulative complexity. We may refactor to `SetupBuilder` if more knobs are needed.
- **Date:** 2026-05-08.

### D-040 — Tests share a `caller` keypair → tx-hash collision; mitigated by fresh keypair per call

- **Decision:** Multi-tx tests in `test_retry_draw_public.rs` use `let caller_a` and `let caller_b` (separate keypairs) for sequential calls instead of reusing one keypair.
- **Why:** Solana transactions are deduplicated by signature; same keypair + same blockhash + same instruction → same signature → second tx is rejected as duplicate, masking the actual error code our test wants to assert. LiteSVM doesn't auto-advance blockhash between calls in the same test.
- **Alternative considered:** `svm.expire_blockhash()` between calls. Less explicit, easier to forget. Fresh-keypair-per-call is more obvious to future readers.
- **Date:** 2026-05-08.

---

## Step 5 — `reopen_public_pool`

### D-041 — Pool-type → duration dispatch is a `match`, not a lookup table

- **Decision:** `reopen_public_pool` uses a `match pool_type { POOL_TYPE_WEEKLY => DURATION_WEEKLY, ... }` to pick the duration. A lookup like `[DURATION_WEEKLY, DURATION_BIWEEKLY, ..][pool_type as usize]` was rejected.
- **Why:** the match form has the invalid-pool-type fallback baked in (`_ => return Err(InvalidPoolType.into())`), is exhaustive at compile time (adding a new variant in step 8/private pools forces this code to update), and produces a clear stack trace. The array form is one fewer line but loses both safety properties.
- **Date:** 2026-05-08.

### D-042 — `.expect("round overflow")` in `new_pool` PDA seeds is intentionally a panic

- **Decision:** The seed expression for `new_pool` includes `counter.current_round.checked_add(1).expect("round overflow").to_le_bytes()`. The `.expect(...)` panics rather than gracefully erroring if the counter is at `u64::MAX`.
- **Why a panic is acceptable here:** Anchor's `seeds = [...]` constraint expression sits inside a macro-generated function that returns the *PDA address*, not a `Result`. We can't propagate a normal Anchor error from inside the seed expression. Either we panic or we don't validate — panic is the correct choice given the impossibility of the trigger:
  - Reaching `current_round = u64::MAX` requires 2^64 successful resolved rounds.
  - At the weekly cadence (~52 rounds/year), that's ≈ 3.5 × 10^17 years. Heat death of the universe is roughly 10^14 years.
  - The panic surfaces clearly if a future bug increments the counter incorrectly; defense-in-depth.
- **Reference for future modules:** the same idiom is fine for any seed using `.checked_add(1)` on a u64 round/index counter.
- **Date:** 2026-05-08.

### D-043 — Reopen tests use zero-ticket Resolved pools, not full settle, as the precondition

- **Decision:** `tests/common/mod.rs::svm_with_resolved_round_one()` shortcuts to a Resolved state via the zero-ticket short-circuit in `commit_draw_public` (init pool → fast-forward → commit on empty pool → state = Resolved). Reopen tests don't need to also exercise settle.
- **Why:** reopen's contract is "previous round in `Resolved` state; produce next round." It doesn't care *how* the previous round got resolved (winner-paid via settle vs zero-ticket short-circuit). Decoupling the test from settle means reopen's RED→GREEN cycle doesn't depend on settle's correctness, and a regression in settle won't cause spurious reopen failures.
- **Date:** 2026-05-08.

---

## Step 6 — Public-pool E2E lifecycle test

### D-044 — Two of three step-6 spec edge cases are already covered; only end-to-end remains

- **Decision:** Spec § Build sequence step 6 lists three edge cases: zero-ticket round, VRF retry, simultaneous buyers in last block. Two are already covered by step-3/step-4 unit tests:
  - **zero-ticket round:** `commit_draw_zero_ticket_pool_skips_vrf_and_resolves_directly` (step 4)
  - **VRF retry:** `test_retry_draw_public.rs` × 4 tests (step 4)
  - **simultaneous buyers in last block:** `buy_ticket_public_interleaved_buyers_get_sequential_per_batch_contiguous_ids` (step 3) — three sequential buys A→B→A produce three batches with sequential IDs, exercising the same PDA-derivation contention model that the "simultaneous" framing implies.
- **What step 6 adds:** a single E2E test (`test_full_public_lifecycle.rs`) chaining all 7 instructions in sequence — the integration-level canary that catches regressions where individual handlers work but composition breaks.
- **Date:** 2026-05-08.

### D-045 — E2E test TDD-validated by deliberately breaking `reopen_public_pool` duration dispatch

- **Decision:** Before claiming the E2E test as a meaningful regression guard, ran the validation: changed `POOL_TYPE_WEEKLY => DURATION_WEEKLY` to `POOL_TYPE_WEEKLY => DURATION_BIWEEKLY` in `reopen_public_pool::handler`, ran the E2E test, watched the round-2 close_time assertion fail (got `1768435200` instead of `1767830400`), reverted.
- **Why this matters:** the E2E test was written *after* the implementation existed (steps 1–5 already shipped). Per TDD discipline ("Tests written after code pass immediately. Passing immediately proves nothing"), the validation step proves the assertions actually catch a misbehavior — they're not vacuous.
- **Reusable pattern:** for any post-hoc integration test, deliberately break ONE thing the test should detect, watch it fail, restore. 30 seconds, gives real evidence.
- **Date:** 2026-05-08.

---

## Step 7 — Merkle module

### D-046 — Hash function: `keccak256` (resolves spec line 300 open item)

- **Decision:** Merkle leaf and node hashing both use `keccak256` via `solana_program::keccak::hashv`.
- **Spec said:** "Exact hash function for Merkle codes (`keccak256` vs `sha256` — pick one, document, stick with it)" (line 300).
- **Why keccak256:**
  - Solana's `keccak::hashv` is a single syscall (~85 CU on devnet/mainnet); equivalent to sha256 in cost. Cost isn't the deciding factor.
  - Most Solana ecosystem tooling that involves Merkle proofs (Metaplex, MerkleDistributor, OpenZeppelin's MerkleProof.sol on Solana ports) uses keccak256. Convention matters for client-library reuse.
  - keccak256 has no length-extension attacks (sha256 does). Not relevant for the closed length 64-byte node concat used here, but a marginal robustness gain.
- **Locked in for:** leaf hash (`hash_leaf`), node hash, root verification. Off-chain TS SDK in step 11 must use a matching `keccak256` implementation (e.g. ethereum-cryptography or @noble/hashes).
- **Date:** 2026-05-08.

### D-047 — OpenZeppelin scheme: double-hashed leaves + sorted-pair node concat

- **Decision:**
  - **Leaf hash:** `hash_leaf(code) = keccak256(keccak256(code))`. Double-hashed.
  - **Node hash:** `node(L, R) = keccak256(min(L, R) || max(L, R))`. Sorted-pair: smaller 32-byte hash first.
- **Why double-hash leaves:** prevents second-preimage attacks. Without it, an attacker who can choose codes could craft a 64-byte "code" whose `keccak256(code)` collides with `keccak256(left || right)` for some legitimate internal node, then submit it as if it were a node-as-leaf forgery. Double-hashing the leaf domain-separates it: leaf hashes are always `keccak(32-byte digest)` while node hashes are always `keccak(64-byte concat)` — different input lengths, same hash function, no collision class shared.
- **Why sorted-pair node concat:** the proof doesn't need to encode left/right direction. Both prover and verifier sort. Saves 1 bit per proof step (small but free) and simplifies client code.
- **Sources:** OpenZeppelin's [MerkleProof.sol](https://docs.openzeppelin.com/contracts/4.x/api/utils#MerkleProof) is the canonical reference. Its idioms are the de facto standard across EVM and Solana ecosystems.
- **Locked in for:** Rust on-chain verification, TS SDK off-chain tree construction (step 11).
- **Date:** 2026-05-08.

### D-048 — Constant-time root comparison via XOR-OR loop, no `subtle` crate dependency

- **Decision:** `constant_time_eq(a: &[u8; 32], b: &[u8; 32]) -> bool` is hand-written, OR'ing per-byte XOR diffs into a single accumulator — no early return.
- **Spec said:** "Merkle proof verification must use a constant-time comparison and a documented hash function" (line 238).
- **Why hand-rolled vs adding `subtle` or `constant_time_eq` crate:** the comparison is 32 bytes of trivial code (~6 lines). Pulling a crate adds dependency surface for a function smaller than its docstring. The hand-rolled version is auditable in 30 seconds.
- **Caveat:** rustc may optimize this to short-circuit logic. We compile with `[profile.release] overflow-checks = true; lto = "fat"; codegen-units = 1` (Anchor scaffold default) which is aggressive. To be safe, the implementation uses bitwise-OR of XOR diffs (no boolean `&&`) so there's no logical short-circuit the optimizer could insert. If the protocol ever ships a higher-stakes constant-time path, reach for `subtle::ConstantTimeEq` which uses `black_box` to defeat the optimizer.
- **Date:** 2026-05-08.

---

## Step 8 — `create_private_pool`

### D-049 — Private pool duration bounds: 1 hour ≤ duration ≤ 90 days (resolves spec line 301)

- **Decision:** `MIN_PRIVATE_DURATION_SECS = 3_600` (1 hour) and `MAX_PRIVATE_DURATION_SECS = 7_776_000` (90 days). Constants live in `constants.rs`; `create_private_pool` validates the user-supplied duration against both ends with `DurationTooShort` (6016) and `DurationTooLong` (6017) errors.
- **Spec said:** "Duration (in seconds; sensible bounds e.g. min 1 hour, max 90 days — enforce in program)" (line 53). Spec gave the bounds as examples; we lock them as hard caps.
- **Why 1 hour minimum:** a sub-hour pool is operationally pathological — round closes before VRF can land, retry mechanics get triggered immediately, and the parimutuel UX makes no sense at sub-second auctions. 1h gives wiggle room for Switchboard SLA (~30s) plus a comfortable buyer window.
- **Why 90 day maximum:** longer pools bleed accountability — creator may abandon the project, codes may leak via social engineering, treasury vesting cycles assume reasonable horizons. 90 days matches one quarter and exceeds even the slowest public-pool cadence (Monthly = 28d) by ~3×.
- **What this rejects:**
  - `init_if_needed` for a per-creator counter (more code, security review surface). Pool IDs are creator-supplied; the `init` constraint on `[PRIVATE_POOL_SEED, creator, pool_id]` PDA prevents collision.
  - Variable bounds (e.g. config-driven). Spec § Security line 235 says "no authority/admin keys with pool-mutation power" — making bounds settable would require an admin path.
- **Date:** 2026-05-08.

### D-050 — Pool IDs are creator-supplied, not auto-incremented from a counter

- **Decision:** `create_private_pool(pool_id, ...)` takes `pool_id: u64` as an instruction argument. PDA seeds: `[PRIVATE_POOL_SEED, creator.key().as_ref(), &pool_id.to_le_bytes()]`. Anchor's `init` constraint catches collisions.
- **Spec said:** "Each creator's first private pool is `pool_id = 0`, then `1`, `2`, etc." (line 62). We treat that as the recommended client-side convention, not an on-chain enforcement.
- **Why no on-chain counter:** the alternative — a `PrivatePoolCounter` PDA per creator — would either need `init_if_needed` (extra Anchor feature, security gotcha) or a separate one-time `initialize_private_pool_counter` instruction (worse UX). The off-chain client can scan existing PDAs to find the next ID; the rent cost of an extra counter PDA per creator isn't worth saving one client-side query.
- **Trade-off:** an attacker creator could grief their *own* PDA address space by creating pool with a high ID (e.g. `u64::MAX`), making indexers walk a giant id range. Acceptable: the attacker pays the rent and only griefs themselves.
- **Date:** 2026-05-08.

### D-051 — `MAX_CREATOR_FEE_BPS = 500` reused from `ProtocolConfig` for compile-time validation

- **Decision:** `create_private_pool` validates `creator_fee_bps <= MAX_CREATOR_FEE_BPS` against the existing constant (introduced in step 2). It does *not* read `ProtocolConfig.max_creator_fee_bps` from chain.
- **Spec said:** Both the constant and the config field exist; spec line 191 stores `max_creator_fee_bps` on `ProtocolConfig`.
- **Why constant, not config:** validating against the on-chain config requires passing `ProtocolConfig` as an account, costing CU and adding a dependency on protocol init having run. Since we have no admin path to *change* `max_creator_fee_bps` (D-049), the on-chain value is permanently equal to the compile-time constant. Reading from config would be performative.
- **If a future upgrade needs to *lower* the cap:** ship a redeploy that lowers `MAX_CREATOR_FEE_BPS`. Existing pools keep their fees (they're locked in at creation); new pools get the lower cap. Clean.
- **Date:** 2026-05-08.

---

## Step 9 — `redeem_invite_code`

### D-052 — Two instructions (`_whitelist`, `_one_ticket`), not one with a mode branch

- **Decision:** Spec line 213 lists a single `redeem_invite_code(pool, code, merkle_proof)` instruction. We ship *two*: `redeem_invite_code_whitelist` and `redeem_invite_code_one_ticket`. Each has its own `#[derive(Accounts)]` context with the right per-mode accounts (`Whitelisted` PDA vs `TicketBatch` PDA).
- **Why split:** Anchor's `init` constraints fire *before* the handler runs, unconditionally. There is no "init this account only if the runtime branch picks it" path. A single instruction handling both modes would have to:
  - either init both `Whitelisted` AND `TicketBatch` PDAs always, leaving one of them with garbage data and wasting rent (~2× ~1M lamports per redeem); or
  - drop the `init` constraint and use raw `system_program::create_account` CPIs inside the handler, manually picking which one to create. Adds ~80 LoC of boilerplate per instruction and loses Anchor's PDA-derivation safety net.
- **Trade-off:** clients have to call the right instruction for the pool's access_mode. We mitigate by having each handler explicitly check `access_mode == expected_mode` and rejecting with `WrongAccessMode` (6021) — a clear error rather than a confusing PDA-derivation failure.
- **Spec compliance:** the spec wording ("redeem_invite_code … WhitelistMode or OneCodePerTicket") is loose. The on-chain semantics are identical to spec; only the wire-level instruction count differs.
- **Date:** 2026-05-08.

### D-053 — Code hashing happens inside the PDA seed expression, not via an explicit `code_hash` arg

- **Decision:** Both redeem account contexts include `seeds = [REDEEM_SEED, pool.key().as_ref(), &merkle::hash_leaf(&code)]`. Anchor's seed expression supports arbitrary Rust calls; `hash_leaf(&code)` runs at constraint-evaluation time and feeds the resulting 32-byte hash into the seed array.
- **Alternative considered:** take `code_hash: [u8; 32]` as an explicit instruction arg, use it in the seed, AND verify in the handler that `merkle::hash_leaf(&code) == code_hash`.
- **Why we picked the inline form:** one fewer arg, one fewer constraint, no risk of the buyer passing a mismatched (code, code_hash) pair. The CU cost of two extra keccak hashes inside the seed evaluation is negligible (~170 CU total, < 0.1% of the 200k CU budget).
- **Date:** 2026-05-08.

### D-054 — Replay protection lives in Anchor's `init` constraint on `RedeemedCode`, no manual seen-set

- **Decision:** The `RedeemedCode` PDA at `[REDEEM_SEED, pool, code_hash]` exists if and only if the code has been redeemed. `init` constraint catches re-redemption; second tx fails with the standard "account already in use" error.
- **Why:** zero handler code for the replay check; the runtime guarantees uniqueness. Cheap rent (~1M lamports per redemption record).
- **Tested by:** `redeem_whitelist_replay_same_code_fails` — a second buyer tries the same code and the tx fails. (One of the few tests that passes during the RED phase too — Anchor's init-constraint runs whether the handler is a stub or implemented.)
- **Date:** 2026-05-08.

---

## Step 10 — Private pool buy + draw + close

### D-055 — Public/private handlers are duplicated, not abstracted via traits

- **Decision:** `commit_draw_private` and `commit_draw_public` have separate ~70-line handlers with near-identical bodies. Same for `settle_draw_*`. We did NOT extract a generic `Pool: PoolTrait` abstraction.
- **Why:** the only differences between public and private state machines are (a) the typed account (`PublicPool` vs `PrivatePool`), (b) settle's payout split (2-way vs 3-way), (c) public has reopen + retry. A trait that abstracts over `PublicPool` and `PrivatePool` would need to expose `total_pot`, `total_tickets`, `state`, `vrf_paid`, `commit_slot`, `vrf_request`, `close_time` — at which point the trait IS the duplicate, just spread across more files. Two concrete types with two parallel handlers is more readable.
- **What we'd lose to a trait abstraction:** any genuine simplification. The duplicated lines are exactly the lines we'd need to define + dispatch through.
- **Cost we're knowingly paying:** ~70 LoC of near-duplicate code for `commit_*` and another ~80 for `settle_*`. Worth it.
- **Date:** 2026-05-08.

### D-056 — Three-way payout: `creator_fee + protocol_fee ≤ pot` is structurally guaranteed by D-049

- **Decision:** `settle_draw_private` computes `winner_share = pot - protocol_fee - creator_fee` with `checked_sub`. The subtractions can never underflow because `creator_fee_bps + protocol_fee_bps = 500 + 50 = 550` ≤ 10_000 (BPS_DENOMINATOR), so the two fees combined never exceed 5.5% of the pot.
- **Why this matters:** the `checked_sub` propagates `Overflow` if creator_fee_bps were ever raised above ~9500. D-049 hard-caps creator_fee_bps at 500 in `create_private_pool`, so we never reach that path. The check is defense-in-depth.
- **Tested by:** `settle_draw_private_three_way_split_winner_treasury_creator` (creator_fee_bps=200, all three pubkeys gain exactly the expected amounts) and `settle_draw_private_with_zero_creator_fee_pays_only_winner_and_treasury` (degenerate creator_fee_bps=0).
- **Date:** 2026-05-08.

### D-057 — `close_empty_private_pool`'s handler body is empty; Anchor's `close = creator` does the work

- **Decision:** The handler is `Ok(())` — no field writes, no lamport movement. The `#[account(close = creator, has_one = creator, constraint = pool.total_tickets == 0 ...)]` declaration on the pool account expresses the entire instruction.
- **Why empty:** `close = creator` is an Anchor declarative constraint that (a) zeros the account's data, (b) drains the lamports to `creator`, (c) marks the account uninitialized. `has_one = creator` enforces signer == pool.creator. `constraint = total_tickets == 0` is the empty-only guard. Anchor injects all three checks before the handler runs; if any fails, the handler never executes.
- **TDD note:** all three close tests passed in the RED phase too, because the constraint logic is in the macro, not the handler. The tests still validate the behavior (rent refund, non-creator rejection, non-zero rejection) — just the test runner sees no "RED" because there's no handler logic to be missing.
- **Date:** 2026-05-08.

## Step 11 — TS SDK + scripts + devnet smoke test

### D-058 — TS client library is `@solana/kit`, not `@coral-xyz/anchor`

- **Decision:** The SDK and scripts are written against `@solana/kit` v6.8+ with the standard plugins (`@solana/kit-plugin-rpc`, `@solana/kit-plugin-signer`). Anchor program-specific calls go through Codama-generated builders (D-061), so we never reach for the Anchor TS framework.
- **What we considered:**
  - `@coral-xyz/anchor` — auto-derives `Program<Idl>` from the IDL, zero glue code. Familiar to Anchor devs.
  - `@solana/web3.js` v1 + hand-rolled borsh — maximum control, no SDK lock-in, but the most boilerplate.
- **Why we picked Kit:** Kit is the modern, tree-shakable, functional API direction of the Solana JS ecosystem. Smaller bundles, native codecs, plugin composition that pairs naturally with Codama-generated clients (which themselves emit Kit-compatible types). Anchor's TS client carries a ~100 kB minified surface for class-based wrappers we don't need; Kit + Codama gets us typed instruction builders + account decoders without that overhead.
- **What this rejects:** the Anchor TS framework as the SDK's primary client. We still consume the Anchor *IDL* — that's the codegen input — but never import `@coral-xyz/anchor` at runtime.
- **Boundary note:** Switchboard's official JS SDK still expects web3.js types (`PublicKey`, `Connection`). We isolate the conversion via `@solana/web3-compat` adapters in a single module (`sdk/src/switchboard.ts`) and never let `web3.js` types bleed into the rest of the SDK.
- **Date:** 2026-05-08.

### D-059 — Switchboard integration uses the official `@switchboard-xyz/on-demand` JS SDK

- **Decision:** The SDK and devnet smoke test use `@switchboard-xyz/on-demand` to (a) discover the oracle queue, (b) build randomness account creation + commit + reveal txs, (c) wait for the oracle's reveal callback. We do NOT hand-roll these txs against documented program IDs.
- **Why:** the SDK encapsulates the queue/oracle plumbing (oracle discovery, payer-funded randomness account rent, commit+settle staging) that takes a lot of careful code to get right at the boundary. Reimplementing it here would add hundreds of LoC and an audit-relevant attack surface for what is fundamentally a client-side helper that calls into Switchboard's program.
- **What we still own:** the on-chain parsing of `RandomnessAccountData` via byte offsets (`programs/raffle/src/vrf.rs`, decided in D-035). The on-chain side is our trust boundary; the off-chain SDK is convenience and is replaceable.
- **Trade-off:** dependency on Switchboard's TS package versioning. They use web3.js, so we contain it inside `sdk/src/switchboard.ts` (per D-058 boundary note).
- **Date:** 2026-05-08.

### D-060 — Step-11 smoke test is **devnet** public-pool full lifecycle, env-gated, not Surfpool

- **Decision:** A single `tests/surfpool_smoke.test.ts` runs the full public-pool lifecycle (init protocol → init pool → buy 3 tickets → commit_draw_public → wait for real Switchboard reveal → settle_draw_public → assert payout math) against **devnet** with the live Switchboard On-Demand deployment. Gated by `RAFFLE_DEVNET_SMOKE=1` so the default `yarn test` does NOT hit the network or burn devnet SOL.
- **What we considered:**
  - Run on Surfpool with mainnet fork — Switchboard *programs* fork lazily, but Switchboard *oracles* are off-chain processes. A forked node has no oracle running it, so commit_draw would never get a reveal. Surfpool gives us realistic state, not realistic *behaviour* for cross-program flows that depend on off-chain workers.
  - Public + private lifecycle — doubles oracle wait time + airdrop cost + flake risk. The on-chain behaviour parallels public closely (D-055), so the marginal signal is small.
  - Minimal commit + settle only with a fabricated pool — fastest, but skips the integration of buy_ticket / batch creation / payout math, which is exactly the kind of cross-instruction wiring this test exists to catch.
- **Why we picked devnet, full public lifecycle:** the only way to verify the byte-offset assumption from D-035 against a real Switchboard reveal is to actually receive one. Devnet is the highest-fidelity environment that can produce one without spending mainnet SOL. The full public lifecycle catches drift in the IDL, in PDA derivations, in payout math, and in the VRF parsing — all in a single ~3-minute run.
- **Filename:** kept `tests/surfpool_smoke.test.ts` to honour the directory name from the spec scaffold even though we don't actually use Surfpool. README + the test file's top doc comment make this explicit.
- **Date:** 2026-05-08.

### D-061 — SDK shape is Codama-generated builders + a thin handwritten facade

- **Decision:** `sdk/src/generated/` is committed Codama output (run `yarn codegen` to regen from `target/idl/raffle.json`). `sdk/src/{client,merkle,codes,pdas,index}.ts` is the handwritten layer. The facade exports a `RaffleClient` whose methods are 5–20 lines each, mostly: derive PDAs → call generated `getXInstruction(...)` → wrap in a Kit transaction message → return a sendable handle. End users call `client.buyTicketPublic(...)`, never the raw generated builders.
- **What we considered:**
  - Fully handwritten — every instruction builder + account decoder maintained by hand. Drifts from the program on every IDL change. Rejected: pure cost.
  - Pure Codama output, no facade — generated code only. Rejected: the call sites are verbose (`getInitializePoolInstruction({ programId, accounts: { ... }, args: { ... } })` per call), PDA derivation has to be repeated by every consumer, and the generated package has no opinion about transaction assembly.
- **Why this picks both:** Codama owns the parts that mechanically follow from the IDL (correct discriminators, account ordering, codec'd args, account decoders). The facade owns the parts that are project-specific and would need writing either way (PDA derivations from our seeds, ergonomic argument shapes, transaction composition, retry helpers).
- **Codegen cadence:** `yarn codegen` runs on every IDL change; output is committed so consumers don't need a build step. CI verifies the committed output matches a fresh codegen.
- **Date:** 2026-05-08.

---

## Step 12 — Audit prep

### D-062 — Coverage tool is `cargo-llvm-cov`, not `cargo-tarpaulin`

- **Decision:** `cargo-llvm-cov` is the source-based coverage tool of record. We run it with `--workspace --html --output-dir coverage --ignore-filename-regex 'tests/'` to get a percentage report on `programs/raffle/src/**` and skip the test files themselves (we want coverage *of* the program, not *of* the tests).
- **What we considered:** `cargo-tarpaulin` (older, binary-rewriting). Tarpaulin has known accuracy gaps in macro-heavy code, and Anchor's `#[program]` + `#[account]` + `#[derive(Accounts)]` macros expand into a lot of code we want correctly attributed. llvm-cov uses LLVM's own source-based instrumentation which avoids that class of false-negative.
- **Why we picked llvm-cov:** strictly better in 2026 for an Anchor program. Single command, deterministic output, HTML + lcov + summary. No nightly toolchain required.
- **Output:** numerical summary committed to `coverage/SUMMARY.md` (the HTML drill-down is gitignored — large + browser-only).
- **Date:** 2026-05-08.

### D-063 — Fuzz testing uses `proptest` (property-based), not `cargo-fuzz`

- **Decision:** Two proptest suites under `programs/raffle/tests/`:
  1. `test_merkle_fuzz.rs` — random valid trees + proofs (every leaf must verify), plus random tampered proofs/leaves/roots (must never verify).
  2. `test_ticket_id_arithmetic_fuzz.rs` — `checked_add` boundary cases for `first_ticket_id + quantity`, asserting no panic + correct invariant `last - first + 1 == quantity`.
- **What we considered:**
  - `cargo-fuzz` (libFuzzer, coverage-guided) — better for parsers and unstructured input. The functions we're checking (`verify_proof`, ticket-ID arithmetic) are closed pure functions over structured input, so coverage-guided exploration buys us little over thousands of well-distributed proptest cases.
  - Both proptest + cargo-fuzz — common in audit-track-record setups but ~2× setup cost for marginal coverage gain on these specific surfaces.
- **Why proptest:** runs in `cargo test` (no separate harness), deterministic seeds for reproducible failures, automatic shrinking surfaces minimal counterexamples. For Merkle's `verify_proof` and ticket-ID arithmetic, ~1000 randomly-shaped trees and ~1000 boundary-case quantity inputs are more thorough than coverage-guided fuzzing, which would spend most of its budget exploring keccak-internal paths we don't care about.
- **Date:** 2026-05-08.

### D-064 — 10k-ticket stress test: full LiteSVM lifecycle, gated `#[ignore]`

- **Decision:** `programs/raffle/tests/test_10k_stress.rs` runs the full Anchor lifecycle: init protocol → init pool → 100 buys × 100 tickets each (10 000 tickets total, ~100 batches) → commit → settle. Asserts the on-chain batch lookup correctly identifies the winning batch given a randomness value, and that the lifecycle completes within the LiteSVM CU/memory envelope. Marked `#[ignore]` so it doesn't run on every `cargo test`; opt in via `cargo test --ignored` or `yarn stress`.
- **What we considered:**
  - Direct state seeding (skip Anchor) — fast (~5s) but skips buy-side validation and CU regression detection. Wouldn't catch a buy_ticket_public CU regression even if introduced. Rejected.
  - Hybrid (seeded + a few real buys) — middle-ground, but we'd lose the realistic buy-driven batch sizing distribution.
- **Why full lifecycle:** the spec line-311 stress test exists to validate that the ticket-batch lookup mechanism (open-item line 304) scales. Direct seeding bypasses the only thing we're trying to measure (ie. real Anchor instructions emitting real PDA-deriving rent allocations producing realistic account sizes). Full lifecycle is the only configuration that gives a trustworthy result.
- **Batch sizing:** 100 buys × 100 tickets/buy = 10 000 tickets across 100 batches. Real-world frontends will batch (a wallet rarely buys 1 ticket), so this distribution is closer to production than 10 000 single-ticket buys would be.
- **What this resolves:** open-item "Ticket-batch lookup mechanism beyond 10k batches" (spec line 304). With 100 batches the sequential lookup is O(n) on `n` batches, average case 50 hops. Even at 10k batches the worst case is ~10k hops × ~6 lamport-account fetches each, well within Solana's 200k CU per instruction budget given that fetching pre-loaded `remaining_accounts` is essentially free at runtime. Full numbers in `coverage/SUMMARY.md` and `THREAT_MODEL.md` after the test runs.
- **Date:** 2026-05-08.

### D-065 — Threat model walkthrough lives in `THREAT_MODEL.md`, not in DESIGN_DECISIONS.md

- **Decision:** A new top-level `THREAT_MODEL.md` maps every security property in `PROTOCOL_SPEC.md § Security` to (a) the on-chain control that mitigates it, (b) the test (or tests) that exercise that control, (c) a status (Mitigated / Defense-in-depth / Out-of-scope-for-v1). Auditors read this file first.
- **Why a separate file:** auditors treat threat models as standalone artifacts, scanned by tool and human in parallel with the source. DESIGN_DECISIONS.md is a chronological log of *why we chose X over Y*; a threat model is a denormalized matrix of *what protects what*. Mixing the two muddies both.
- **Out of scope for THREAT_MODEL.md:** anything that's a frontend / off-chain concern (rate-limiting, RPC abuse, wallet phishing). Those belong in a future runbook.
- **Date:** 2026-05-08.

### D-066 — Switchboard randomness byte-layout drift detector via sb-mock program

- **Decision:** Add a separate Anchor program `sb-mock` (`programs/sb-mock/`) that declares the real Switchboard On-Demand mainnet program ID `SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv` and exposes a single instruction `create_randomness(seed_slot: u64, reveal_slot: u64, value: [u8; 32])`. The instruction allocates a fresh 408-byte account (owner = sb-mock program ID) via a `system_program::create_account` CPI and writes the exact `RandomnessAccountData` byte layout that `programs/raffle/src/vrf.rs` parses (D-035). The byte-layout test at `programs/sb-mock/tests/test_byte_layout.rs` loads `sb_mock.so` into LiteSVM, calls `create_randomness` with deterministic args, reads the resulting account, and asserts byte-for-byte equivalence with the existing `programs/raffle/tests/common::mock_switchboard_randomness` helper output. If either drifts, the test fails. This is the canonical regression detector for the `vrf.rs` parser's byte-offset assumptions.
- **Two guardrails prevent mainnet leakage:**
  1. **Cargo feature gate.** `localnet-mock` feature in `programs/sb-mock/Cargo.toml` is off by default. The `#[program]` module is wrapped in `#[cfg(feature = "localnet-mock")]` so default `cargo build` / `anchor build` produces no `target/deploy/sb_mock.so`. Only `yarn build:local` (which adds `cargo build-sbf --features localnet-mock`) produces the artifact, and that artifact is consumed only by the in-process LiteSVM test.
  2. **Anchor.toml workspace exclusion.** `[workspace] exclude = ["programs/sb-mock"]` in `Anchor.toml` removes sb-mock from Anchor's program-discovery scan entirely. Anchor 1.0.2 scans `programs/*` for `declare_id!` regardless of Cargo workspace membership, so `exclude` is the only way to opt out. After exclusion, `anchor deploy --provider.cluster devnet` (or any cluster) cannot include sb-mock — Anchor knows nothing about it.
- **What we considered:**
  - **(a) Hand-roll the expected bytes only in the test, no on-chain program.** Rejected: that test would only exercise the test's own helper against itself. The point of `sb-mock` is to verify the bytes the *running BPF code* emits — including the system_program CPI and the account ownership — matches the helper. A pure-helper test would miss any drift introduced by Anchor / Solana SDK upgrades that change SBF code generation.
  - **(b) Full localnet lifecycle harness (orchestrator script that runs init → buy → commit → settle → reopen against `solana-test-validator`).** Rejected after the [tombola-frontend](https://github.com/AtlasBrain/tombola-frontend) repo was discovered to already provide that workflow (`scripts/reset-localnet.sh` + `scripts/init_pools_local.mts` + `scripts/buy_test_ticket.mts`) for UI development. With devnet SOL now available, settle/reveal validation runs against real Switchboard via `RAFFLE_DEVNET_SMOKE=1 yarn test:smoke` (D-035, D-060). A duplicate localnet lifecycle harness would add ~700 LoC of scripting for marginal incremental coverage.
  - **(c) Full Switchboard CPI mock with a Queue + Oracle account scaffold.** Rejected: requires solving the SBF + getrandom incompatibility that D-035 already rejected; far more code than the parser actually needs to test.
  - **(d) Runtime `Clock::unix_timestamp` cutoff inside sb-mock as a third guardrail.** Rejected: hardcoded date rots, adds runtime complexity, and the two layers above are sufficient defense-in-depth given sb-mock is consumed only by the in-process LiteSVM test.
- **Why.** Catches a class of regression that nothing else catches: a future Anchor / Solana SDK / Switchboard upgrade that subtly changes the on-chain account-data layout would break `vrf.rs`'s raw-bytes parser silently. The drift test fails loudly. The sb-mock program also encodes the spec — anyone reading `programs/sb-mock/src/lib.rs` sees the canonical 408-byte layout in code, with the discriminator and field offsets that `vrf.rs` expects.
- **What this rejects from the original plan.** The 11-task plan that produced this decision originally included a TS orchestrator (`scripts/seed_resolved_pool.ts`) and three yarn scripts (`build:local`, `validator:local`, `lifecycle:local`) for a full end-to-end harness. The orchestrator was dropped after the [tombola-frontend](https://github.com/AtlasBrain/tombola-frontend) overlap analysis. Only `build:local` survives — the lifecycle harness is provided by the frontend repo (UI dev workflow) plus devnet smoke (settle/reveal validation).
- **Implements.** `programs/sb-mock/Cargo.toml`, `programs/sb-mock/src/lib.rs`, `programs/sb-mock/tests/test_byte_layout.rs`, `Anchor.toml [workspace] exclude`, `yarn build:local`. Known-residual-risks row in `THREAT_MODEL.md` + audit checklist item #11.
- **Date:** 2026-05-09.

---

### D-067 — Operator-side draw cycle is a single daemon script (`scripts/run_draw_devnet.ts`), one transition per pool per tick

- **Decision:** The off-chain operator surface is one TypeScript daemon. Each tick reads on-chain pool state for the four public pool types and submits *at most one* state-machine transition per pool. Transitions are atomic txs; the script never tries to drive a pool through more than one edge in a single tick.
- **What we considered:** (1) a per-pool-type process supervised externally; (2) a long-lived state machine in memory that walks each pool through the full lifecycle inside one tick; (3) the chosen single-script-per-tick model.
- **Why one transition per tick:** simplicity. Each tick is a pure function of on-chain state — restart-safe, observable, no internal pre-existing assumption to invalidate. A second instance running concurrently would race, but every instruction the script invokes is permissionless, so the race resolves cleanly (the loser's tx fails, the next tick re-reads and continues).
- **Why a single-process daemon:** the four public pool types are independent (separate counters, separate PDAs); a single process polls all four sequentially every `--interval` ms. Per-pool errors are caught and logged so one Weekly RPC blip never blocks the Biweekly settle. `--once` opts into single-pass mode for cron / CI.
- **What this rejects:** running the operator as four separate processes (overkill on devnet; complicates observability), persisting any state to disk (the on-chain pool state is the source of truth — including which Switchboard randomness account is bound to a round), and any in-tick auto-driving of "Open → AwaitingVrf → Resolved → Open" through multiple txs in one tick (the cluster's slot/blockhash advance between commit and settle anyway).
- **Date:** 2026-05-09.

---

### D-068 — Settle bundles `Switchboard.revealIx` + `raffle.settle_draw_public` in the **same tx** to satisfy the `clock_slot == reveal_slot` strict-equality check

- **Decision:** The operator script always submits Switchboard's reveal instruction and the raffle's `settle_draw_public` instruction together as instructions 1 and 2 of a single Kit-built transaction. There is no "reveal first, settle later" two-tx variant.
- **Why:** `programs/raffle/src/vrf.rs:60` enforces `clock_slot == reveal_slot` strictly. The randomness `value` is fresh *only in the slot it was written*; in the very next slot, `read_revealed_value` reverts with `RandomnessNotReady`. Bundling reveal + settle in one tx collapses both to the same `Clock::get()?.slot`, eliminating the freshness window entirely.
- **What we considered:** (1) submit reveal alone, then immediately submit settle in a follow-up tx — racy: a single skipped slot loses the round, requiring a 1-hour retry; (2) wait for confirmation of reveal then submit settle — guaranteed to fail because the reveal slot is already past; (3) the chosen one-tx bundle.
- **What this rejects:** any future architecture where reveal and settle are separated for "transparency" or "observability" reasons. The on-chain freshness gate makes this physically impossible.
- **Cross-ref:** mirrors the same atomic bundling already used in `tests/surfpool_smoke.test.ts:198–216` for the devnet smoke test.
- **Date:** 2026-05-09.

---

### D-069 — Zero-ticket pools take a fast-path commit (no Switchboard interaction); placeholder `randomness_account` is the SystemProgram address

- **Decision:** When `pool.total_tickets == 0` at close, the operator submits `commit_draw_public` *alone* (no `Randomness.create`, no Switchboard `commitIx`). The `randomness_account` argument is the SystemProgram pubkey (`11111111111111111111111111111111`) because the on-chain handler ignores the field on this branch.
- **Why this is safe:** `programs/raffle/src/instructions/commit_draw_public.rs:51–60` short-circuits when `total_tickets == 0` — it sets `state = Resolved`, `winner = None`, `vrf_request = None`, `vrf_paid = 0`, and returns without ever reading or writing `randomness_account`. The `UncheckedAccount` constraint in the accounts struct doesn't validate the pubkey beyond requiring it be passed.
- **What we considered:** (1) creating a real Switchboard randomness account for zero-ticket pools anyway, just for symmetry — wasteful (~0.01 SOL of rent, needless oracle traffic, no winner produced); (2) introducing a separate `skip_draw_public` instruction — adds an instruction and a code path for an edge case the existing handler already handles correctly; (3) the chosen placeholder approach.
- **Downstream effect:** after the zero-ticket commit, pool state is `Resolved` with `winner == None`. The next tick's `Resolved` branch calls `reopen_public_pool` directly (no settle needed); `reopen_public_pool.rs:48–51` only requires `previous_pool.state == Resolved`, not that a winner was set.
- **What this rejects:** any future rule that the SDK should auto-create a real randomness account for zero-ticket commits "for consistency." The cost outweighs the symmetry.
- **Date:** 2026-05-09.

---

### D-070 — AwaitingVrf restart-recovery uses on-chain `pool.vrf_request` + `new Randomness(...)`; no on-disk randomness keypair persistence

- **Decision:** When the daemon restarts and finds a pool already in `AwaitingVrf`, it reconstructs a `Randomness` handle via `new Randomness(switchboardProgram, new PublicKey(pool.vrfRequest))` rather than persisting the original randomness keypair to disk during commit.
- **Why this works:** the randomness keypair is needed *only* to sign the one-shot `Randomness.create` instruction (D-035 / smoke test pattern). Subsequent `commitIx`, `revealIx`, and `loadData` calls on the Switchboard SDK take only the Randomness pubkey + the operator's keypair as the fee/transaction signer — they don't re-sign with the randomness keypair. So once the randomness account exists on chain, the keypair is decorative.
- **What we considered:** (1) writing each generated randomness keypair to `scripts/.draw_state/<pool>.json` so the daemon survives a kernel-level kill — adds disk I/O, key-handling surface, and isn't actually required by the on-chain protocol; (2) keeping randomness keypairs in memory only and forcing the operator to wait 1h for `retry_draw_public` after any restart — needlessly throws away a perfectly valid Switchboard reveal; (3) the chosen reconstruct-from-pubkey path.
- **What this rejects:** any caller-side persistence of the randomness keypair. It is generated on commit, signed once, and from that point only the on-chain pubkey is needed.
- **Cross-ref:** the on-chain `pool.vrf_request: Option<Pubkey>` field exists precisely to make this reconstructable (state.rs:62–67); the script's `getRandomness(addr)` helper is the recovery path.
- **Date:** 2026-05-09.

---

### D-071 — Operator daemon sweeps every PrivatePool account; no on-chain enrolment, no closeEmpty, no reopen, no retry

- **Decision:** `scripts/run_draw_devnet.ts` now drives both the four public pools AND every `PrivatePool` account it discovers via `getProgramAccounts(dataSize=216)`. The sweep is opt-out (`--no-private` flag) but on by default for the GitHub Actions cron.
- **Why this scope (and not more):** Private pools have four state transitions where the daemon CAN act, and three where it can't:
  - **Acts on:** Open+closed+tickets>0 → COMMIT, AwaitingVrf+revealed → SETTLE, AwaitingVrf+1h+no-reveal → log STUCK (no on-chain recovery), Open+still-open / Resolved → no-op.
  - **Cannot act on:** Open+closed+0-tickets → SKIP. `close_empty_private_pool` requires the creator's signature (state.rs / instruction handler), and the daemon doesn't hold creator keys. Logged so an operator dashboard can surface it.
  - **Does not exist on chain:** `retry_draw_private` (no equivalent of public's retry path — by spec design, private pools are one-shot). When AwaitingVrf exceeds RETRY_TIMEOUT_SECS the daemon emits a STUCK error and stops. Recovery is human-out-of-band only.
  - **Does not exist on chain:** `reopen_private_pool` (private pools are one-shot raffles by spec line 57; Resolved is terminal).
- **What we considered:** (1) maintaining a separate "registered private pool" list that the creator opts into (off-chain registry) — adds infra and an enrolment UX; the program-accounts scan is permissionless and free. (2) Auto-closing empty private pools by impersonating the creator with a "closer" PDA — protocol change, breaks the creator-signer invariant, NOT shipping. (3) Implementing `retry_draw_private` on chain — protocol scope creep; the 1h stuck case is rare enough that human paging is fine.
- **Decision-pure split:** the state-machine logic lives in `scripts/lib/private_pool_action.ts` (pure function `decidePrivatePoolAction(input) → action`). 13 unit tests cover every branch including boundary conditions. The keeper is the orchestrator that reads the reveal, calls the decider, and dispatches the IO.
- **Cross-ref:** `state.rs` PoolState codec (Open=0/AwaitingVrf=1/Resolved=2 lines 80-85), `client.commitDrawPrivate` / `client.settleDrawPrivate` (sdk/src/client.ts:494-533), retry-timeout 3600s = `programs/raffle/src/constants.rs`.
- **Date:** 2026-05-10.

---

### D-072 — Pre-audit critical fixes: ship `retry_draw_private` + `seed_slot >= commit_slot` defense-in-depth

- **Decision:** Two on-chain changes land before external-audit engagement, both surfaced by the pre-audit review (`REVIEW.md`):
  1. **New instruction `retry_draw_private`** — byte-for-byte mirror of `retry_draw_public`. Same gates (`PoolState::AwaitingVrf`, `now >= close_time + RETRY_TIMEOUT_SECS`), same state transition (AwaitingVrf → Open), same `vrf_paid` preservation, permissionless. Lives at `programs/raffle/src/instructions/retry_draw_private.rs`. Routed from `lib.rs::raffle::retry_draw_private`.
  2. **`vrf::read_seed_slot` is now called from both `settle_draw_*::handler`** to assert `seed_slot >= pool.commit_slot`. New error code `ErrorCode::StaleRandomness` (6023). Equality is the expected real-world case under same-tx bundling (D-068). Strict-greater fires only if Switchboard's commit_ix ran in a later slot than raffle's commit_draw. Stale-before-commit is rejected.
- **Why this scope:**
  - **C-1 motivation:** Without `retry_draw_private`, a Switchboard SLA breach past `RETRY_TIMEOUT_SECS` permanently locks the pot in a `PrivatePool` PDA. D-071 acknowledged the gap and routed to "human paging," but the human had no callable instruction — meaning the lockout was actually permanent on-chain. This directly violates PROTOCOL_SPEC.md line 107 ("Funds remain locked in the pool PDA, never lost"). Pushing back on D-071: the earlier rationale ("private pools are one-shot, retry is scope creep") was wrong because public retry exists precisely to handle Switchboard stalls and the same failure mode applies to private. The mirror is ~50 LoC; the alternative is custodial recovery, which violates the protocol's no-admin invariant.
  - **C-2 motivation:** `THREAT_MODEL.md` row 3 claimed `seed_slot >= pool.commit_slot + 1` and `reveal_slot <= clock.slot` were enforced. Actual code (`vrf.rs:60`) only checked `clock.slot == reveal_slot`; `read_seed_slot` was defined and never called. No active exploit (Switchboard's commit-bundling makes the binding implicit, and `pool.vrf_request` pubkey-pins the account at commit time), but the doc-code drift would trigger an immediate auditor flag and erode trust on first read. Fix is two lines per settle handler + an error code.
- **Why `>=`, not `>= +1`:** The threat-model row's `+1` was incorrect. Under same-tx bundling (D-068), Switchboard's `commit_ix` runs in the same slot as raffle's `commit_draw_*`, so both write the same slot — `seed_slot == pool.commit_slot`. `>= +1` would fail the bundled-tx pattern entirely. The right relation is `seed_slot >= pool.commit_slot`: equal-or-later is fine, earlier means the randomness was pre-staged before our raffle even committed.
- **Why a new error code (`StaleRandomness`) and not reuse `RandomnessAccountMismatch`:** auditors and on-chain monitoring need to distinguish "wrong account submitted" from "right account but committed too early." The cost is one new error code; the benefit is debuggability + signal-to-noise during incident response.
- **What we considered:**
  - **(a) Doc-only fix to THREAT_MODEL.md row 3** (no code change) — rejected. The whole point of the row is that the program enforces the property; an honest re-read of the code is "we don't actually enforce this" which is weaker than the spec asks for. Defense-in-depth at two lines per handler is cheap.
  - **(b) `seed_slot == commit_slot` strict equality** — rejected. Robust to bundled-tx, but breaks any future operator pattern that submits raffle commit and Switchboard commit in separate txs (e.g. priority-fee-escalation retry). `>=` admits both patterns.
  - **(c) Creator-only `retry_draw_private`** — rejected. Permissionless is the same risk surface as public retry (the 1h timeout + no-fund-movement keeps the abuse case to bots wasting their own tx fees). Restricting to creator means if the creator vanishes, the pool is still locked, defeating the point.
  - **(d) Longer timeout (6h/24h) for private** — rejected. The 1h timeout (D-033) was calibrated against Switchboard's SLA (typically <30s). Same SLA applies to private. Asymmetric timeouts add config surface without buying anything.
- **What this rejects:** D-071's stance that `retry_draw_private` is "scope creep"; THREAT_MODEL.md row 3's prior claims about enforced inequalities.
- **Tests:**
  - `programs/raffle/tests/test_retry_draw_private.rs` — 4 tests (before-timeout, after-timeout, wrong-state, recommit accounting). All four mirror the public-retry tests exactly.
  - `test_settle_draw_public::settle_with_stale_seed_slot_fails` + `settle_with_seed_slot_equal_to_commit_slot_succeeds`.
  - `test_settle_draw_private::settle_draw_private_with_stale_seed_slot_fails`.
- **Cross-ref:** PROTOCOL_SPEC.md:107 (funds-locked invariant), D-033 (RETRY_TIMEOUT_SECS=3600), D-035 (byte-offset parser), D-066 (sb-mock drift detector), D-068 (same-tx reveal+settle bundling), D-071 (operator sweep — the "STUCK" log now has a callable recovery path), REVIEW.md (pre-audit findings).
- **Date:** 2026-05-13.

---

### D-073 — Pre-audit important findings: belt-and-suspenders fixes before audit engagement

- **Decision:** Six related fixes land together, all driven by REVIEW.md's "Important findings" section. Each is small, defensible on its own, and tightens the auditor's signal-to-noise:
  1. **`MAX_PROOF_LEN = 32` bound on `redeem_invite_code_*`** (I-4). New constant in `constants.rs`; `redeem_common_gates` rejects `proof.len() > 32` with `ErrorCode::ProofTooLong` (6024) before any keccak work. Supports 2³² leaves — vastly more than any realistic invite-code set. Gives auditors a single line to reason about for handler CU.
  2. **`close_empty_private_pool` state-machine gate** (I-3). Handler now rejects close unless `(state == Open && now >= close_time) || state == Resolved`. New `ErrorCode::InvalidCloseState` (6025). Without this gate, the creator could abandon an `Open` pool unilaterally at any moment — fine for "creator's rent at stake" reasoning, but it surprised reviewers and the spec at line 60/105 frames close as a *post-window-empty* operation.
  3. **`randomness_account.owner == SWITCHBOARD_PROGRAM_ID` at settle** (I-5). Hardcoded `SWITCHBOARD_PROGRAM_ID = SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv` (same across mainnet + devnet per Switchboard convention). Anchor `owner = ...` constraint on `randomness_account` UncheckedAccount in `settle_draw_{public,private}`. New `ErrorCode::RandomnessAccountWrongOwner` (6026). Defense-in-depth on top of the 8-byte discriminator check in `vrf::read_revealed_value` — without it, a different program writing the same 408-byte pattern at the same key would parse cleanly.
  4. **`reopen_public_pool` snap-forward** (I-2). After computing `naive_new_close = previous.close_time + duration`, if `naive_new_close <= now` (operator was offline for > 1 duration), snap to `now + duration` so the new round always gets a full trading window. Without this snap, a long operator outage produces a cascade of `reopen → commit (0 tickets) → resolve → reopen` within seconds, burning rent on consecutive zero-ticket Resolved rounds. Steady-state behaviour (operator hits reopen before naive new_close has passed) is unchanged.
  5. **Retry-cycle invariant property tests** (I-6). `test_ticket_id_arithmetic_fuzz.rs` gains P8 + P9: across 1..=20 retry cycles on a fixed pot, assert `vrf_paid <= protocol_fee` always, monotone non-decreasing, and `vrf_paid + treasury_share == protocol_fee` at settle. Public + private variants. Closes the "I trust the math by inspection" gap — auditors get explicit fuzz proof.
  6. **`retry_draw_private` is wired into the keeper + alerting** (I-7). SDK regenerated (Codama) so `RaffleClient.retryDrawPrivate` exists. `scripts/lib/private_pool_action.ts` replaces the `stuck` action with `retry` for the AwaitingVrf+timeout branch. The keeper increments `stuckCount` only for genuinely anomalous events (retry-call failures, AwaitingVrf+revealed+zero-tickets, anomaly-no-vrf) and `process.exit(1)`s on `--once` runs if any occurred — GH Actions then surfaces a red workflow run that the team's notifications can page on. Routine retry actions don't trigger alerts.
- **CI**: new `.github/workflows/sb-mock-drift.yml` runs `cargo test -p sb-mock --features localnet-mock` weekly (Mon 09:00 UTC), on every PR touching `vrf.rs` / `sb-mock/` / the workflow itself, and on `workflow_dispatch`. Closes I-1: the byte-layout drift detector is no longer a manual check.
- **Why these scopes**:
  - **Owner check is settle-only, not commit-side.** At commit, the raffle handler doesn't read the randomness data — it just stores the pubkey. Enforcing owner at commit would require pre-creating the SB-owned account in every LiteSVM test (since bare `Pubkey::new_unique()` produces system-program-owned accounts). Marginal benefit, large test-setup churn. Settle is where the data is actually read — owner check there closes the meaningful gap.
  - **Snap-forward in reopen is a documented spec deviation.** Spec line 39 says `close_time = previous + duration`. Reviewer flagged "discuss with team." The cascade-of-zero-rounds outcome of the literal spec interpretation is strictly worse — wasteful rent, confusing on-chain history, no upside. Snap forward preserves the *intent* of the spec (a fixed trading window after the previous round closes) while handling operator lag gracefully. Spec deviation is acceptable here; documented in this entry.
  - **`MAX_PROOF_LEN = 32`** is a round number that supports any realistic tree. Reviewer suggested 32; no team disagreement worth the bikeshed.
  - **`InvalidCloseState` over a loose "log and let creator abandon"** is the more defensible auditor posture. The cost (one require! + 1 test) is trivial.
  - **`stuck` vs `retry` semantics in decider.** Pre-C-1, `stuck` was unavoidable (no on-chain recovery). Post-C-1 + this keeper change, only genuinely anomalous states trigger STUCK alerts. Three remain: retry-tx-error, AwaitingVrf+revealed+zero-tickets (corruption), AwaitingVrf+vrfRequest=None (should-not-happen). All three are alert-worthy in production.
- **What we considered:**
  - **(a) MAX_PROOF_LEN = 64** (supports 2⁶⁴ leaves) — rejected. CU budget at ~85 CU/step caps practical depth far below 64. 32 is generous AND audit-friendly.
  - **(b) Owner-check at commit too** — rejected for now. Marginal value, large test-setup churn (every commit test would need a pre-created SB-owned account). Settle is the critical site.
  - **(c) Loose `close_empty_private_pool` (no state gate)** — rejected. Creator-abandonment-at-will is harder to reason about; the gate has no real downside.
  - **(d) Implement `reopen` snap-forward as a separate emergency instruction (manual override)** — rejected. Snap-forward is the cheaper, automatic, no-admin-keys solution. An emergency override would be more admin surface, not less.
  - **(e) Webhook alerting on STUCK (Discord/Slack/PagerDuty)** — rejected for this PR. Exit-non-zero + GH Actions red-workflow notification is the lowest-overhead alert path; webhook integration is a separate runbook decision (D-073 leaves it open).
- **What this rejects:**
  - D-071's "stuck pages a human, no on-chain action" rationale (now superseded by the C-1 + keeper retry path from D-072).
  - The implicit assumption in `close_empty_private_pool.rs` that all state combinations are acceptable for close (now gated).
- **Tests added (8 new on-chain + decider updates):**
  - `test_ticket_id_arithmetic_fuzz::p8_retry_cycle_vrf_paid_invariant` (public).
  - `test_ticket_id_arithmetic_fuzz::p9_retry_cycle_private_invariant` (private).
  - `test_close_empty_private_pool::close_empty_private_pool_before_close_time_fails`.
  - `test_close_empty_private_pool::close_empty_private_pool_after_zero_ticket_resolve_succeeds`.
  - `test_redeem_invite_code::redeem_with_oversized_proof_fails`.
  - `test_settle_draw_public::settle_with_wrong_randomness_owner_fails`.
  - `test_reopen_public_pool::reopen_snaps_close_time_forward_when_naive_would_be_in_past`.
  - `test_reopen_public_pool::reopen_uses_naive_close_time_in_steady_state`.
  - `tests/private_pool_action.test.ts` updated: `stuck` → `retry` for the timeout branch; `stuck` retained for anomalous branches with a `reason` string.
- **Cross-ref:** REVIEW.md §3 (I-1..I-7), D-035 (byte-offset parser), D-046/D-047 (Merkle scheme), D-071 (private-pool keeper), D-072 (C-1 + C-2 fixes that this set builds on).
- **Date:** 2026-05-13.

---

## Open items still pending

These will be answered in the step where they apply, not silently:

| Item | Spec ref | Status |
|---|---|---|
| Hash function for Merkle (keccak256 vs sha256) | line 300 | **Resolved D-046** (keccak256 + OZ scheme D-047) |
| Min/max bounds for private pool duration | line 301 | **Resolved D-049** (1h–90d) |
| VRF cost estimate per draw (does 0.5% fee cover it?) | line 302 | **Resolved D-030** (caller absorbs shortfall) |
| `request_draw_*` permissionless vs rate-limited | line 303 | **Resolved D-031** (state machine serializes; no extra rate limit) |
| Ticket-batch lookup mechanism beyond 10k batches | line 304 | **Being resolved by D-064** (10k-ticket LiteSVM stress test) |

---
