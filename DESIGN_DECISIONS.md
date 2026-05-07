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

## Open items still pending

These will be answered in the step where they apply, not silently:

| Item | Spec ref | Decided in step |
|---|---|---|
| Hash function for Merkle (keccak256 vs sha256) | line 300 | Step 7 |
| Min/max bounds for private pool duration | line 301 | Step 8 |
| VRF cost estimate per draw (does 0.5% fee cover it?) | line 302 | Step 4 |
| `request_draw_*` permissionless vs rate-limited | line 303 | Step 4 |
| Ticket-batch lookup mechanism beyond 10k batches | line 304 | Step 6 |

---
