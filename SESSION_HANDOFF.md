# Session Handoff — Project Tombola (Solana Raffle Protocol)

**Last updated:** 2026-05-08, end of step 11.
**Read this file first when resuming. Then read `PROTOCOL_SPEC.md` (source of truth) and skim `DESIGN_DECISIONS.md` (D-001 through D-061).**

---

## Where we are

The Rust on-chain program is **feature-complete** and the TypeScript SDK + deployment scripts + devnet smoke test scaffolding is shipped. Steps 1–11 of the 12-step build sequence (PROTOCOL_SPEC.md § Build sequence, lines 271–284) are done. **Only step 12 (audit prep) remains.**

| step | what | commit |
|---|---|---|
| 1 | Anchor v1 scaffold | `dda4273` |
| 2 | State + protocol init | `e5dfdf5` (+ `ff777f5` hygiene) |
| 3 | `buy_ticket_public` + `TicketBatch` | `38f34c2` |
| 4 | VRF commit/settle/retry (Switchboard On-Demand) | `ba897a7` (+ `58eea7b` decisions) |
| 5 | `reopen_public_pool` | `fd61423` |
| 6 | Public-pool E2E lifecycle | `810a7cc` |
| 7 | Merkle proof verification module | `43c8acf` |
| 8 | `create_private_pool` | `ebf043d` |
| 9 | `redeem_invite_code` (whitelist + one-ticket modes) | `22b7279` |
| 10 | Private-pool buy + draw + close (3-way payout) | `84b5d49` |
| 11 | TS SDK + deploy scripts + devnet smoke (D-058–D-061) | _this commit_ |

Steps remaining:
- **Step 12** — Audit prep: fuzz tests on Merkle (spec line 310), 10k-ticket stress test (spec line 311), security review pass, full coverage report, threat model walkthrough. Also resolve the last open-item: ticket-batch lookup mechanism beyond 10k batches.

---

## Working state

**Branch:** `claude/hungry-poincare-cd2701` (worktree off `main`). Working tree clean.

**Versions of record:** Anchor 1.0.2, Solana CLI 3.1.14 (Agave), Rust 1.89.0, yarn 1.22.22 via corepack at `~/.local/bin/yarn`, Node ≥ 20.

**Tests:**
- **Rust:** 70 across 17 binaries (cargo test).
- **TS unit:** 36 across 3 files (vitest, default config). Run via `yarn test:unit`.
  - `sdk/src/merkle.test.ts` — 14 tests (keccak256 gold vectors + parallels of every Rust merkle test, plus sorted-pair invariant).
  - `sdk/src/codes.test.ts` — 12 tests (invite-code generation + tree).
  - `sdk/src/pdas.test.ts` — 10 tests (cross-checked against `@solana/web3.js` v1's `findProgramAddressSync` for every PDA in `state.rs`).
- **TS smoke (devnet):** `tests/surfpool_smoke.test.ts` — env-gated by `RAFFLE_DEVNET_SMOKE=1`; skipped by default. Run via `yarn test:smoke` once a near-close pool exists on devnet.

**Hygiene check at any time:**
```bash
cd "/Users/marwanchahboun/Desktop/Project Tombola/.claude/worktrees/hungry-poincare-cd2701"
source "$HOME/.cargo/env" && export PATH="$HOME/.local/share/solana/install/active_release/bin:$HOME/.local/bin:$PATH"
NO_DNA=1 anchor build
cargo test
cargo clippy --all-targets
cargo fmt --check
yarn test:unit
yarn build:ts
yarn lint
```

---

## Step 11 deliverables — what shipped

### TS stack (D-058, D-059, D-061)

- **Client:** `@solana/kit` 6.9.0 + `@solana/kit-plugin-rpc` + `@solana/kit-plugin-signer`. **No `@coral-xyz/anchor` at our runtime** (Switchboard pulls it in transitively as `@coral-xyz/anchor-31`, isolated to `sdk/src/switchboard.ts`).
- **Codegen:** Codama 1.6 + `@codama/nodes-from-anchor` + `@codama/renderers-js`. Output committed to `sdk/src/generated/`. Regenerate via `yarn codegen` (reads `target/idl/raffle.json`).
- **Switchboard SDK:** `@switchboard-xyz/on-demand` 3.10. Web3.js types are quarantined in `sdk/src/switchboard.ts` (boundary helpers) and in the smoke test only.
- **Hashing dep:** `js-sha3` for keccak256 (matches Rust on-chain hash).
- **Test runner:** vitest 1.6.

### Files added

```
package.json                            # rewritten — Kit + Codama + Switchboard deps
tsconfig.json                           # rewritten — ESM, strict, ES2022, bundler resolution
vitest.config.ts                        # vitest config (excludes generated/ + smoke test)
yarn.lock                               # regenerated

scripts/codegen.ts                      # Anchor IDL → Codama → Kit TS client
scripts/_helpers.ts                     # cluster/keypair/rpc shared helpers
scripts/deploy.ts                       # initialize_protocol on chosen cluster
scripts/init_public_pools.ts            # day-0 launch: 4 pools w/ staggered closes

sdk/src/index.ts                        # public surface
sdk/src/client.ts                       # RaffleClient facade (all 14 instructions)
sdk/src/pdas.ts                         # all 7 PDAs from state.rs
sdk/src/pdas.test.ts                    # cross-check vs web3.js v1
sdk/src/merkle.ts                       # keccak256 + OZ-style verify (mirror of Rust)
sdk/src/merkle.test.ts                  # gold vectors + parallels of Rust merkle tests
sdk/src/codes.ts                        # invite-code generation + tree builder
sdk/src/codes.test.ts                   # codes API tests
sdk/src/switchboard.ts                  # web3.js boundary (D-058)
sdk/src/generated/                      # Codama output (committed; regen with yarn codegen)

tests/surfpool_smoke.test.ts            # devnet-gated full lifecycle (D-060)
```

### Yarn scripts

| script | what |
|---|---|
| `yarn codegen` | regenerate `sdk/src/generated/` from `target/idl/raffle.json` |
| `yarn build:ts` | tsc --noEmit on the whole workspace |
| `yarn test:unit` | vitest unit tests (excludes smoke) |
| `yarn test:smoke` | sets `RAFFLE_DEVNET_SMOKE=1` and runs the devnet smoke test |
| `yarn lint` / `yarn lint:fix` | prettier --check / --write |
| `yarn deploy:devnet` | initialize ProtocolConfig on devnet |
| `yarn init:devnet` | open all four public pools on devnet w/ staggered close times |

### How the smoke test works (D-060)

The test is named `tests/surfpool_smoke.test.ts` (for spec-scaffold continuity) but it actually runs against **devnet**, not Surfpool — Switchboard's reveal needs the real off-chain oracle network, which a forked node lacks. Devnet was picked because it's the highest-fidelity environment that produces real Switchboard reveals without spending mainnet SOL.

To run, the test requires:
1. Program binary deployed: `anchor deploy --provider.cluster devnet`
2. Protocol initialized: `yarn deploy:devnet` with `RAFFLE_TREASURY` + `RAFFLE_VRF_ORACLE` env
3. A public pool initialized **with a near-future close_time** (≤10 min) for testability — easiest is to run a custom one-off init pointed at a fresh program ID
4. `RAFFLE_KEYPAIR` pointing at a funded devnet keypair (~0.1 SOL)
5. `RAFFLE_DEVNET_SMOKE=1 yarn test:smoke`

---

## Open items

| item | spec ref | status |
|---|---|---|
| Hash function for Merkle | line 300 | **Resolved D-046** (keccak256 + OZ scheme D-047) |
| Min/max bounds for private pool duration | line 301 | **Resolved D-049** (1h–90d) |
| VRF cost estimate; does 0.5% fee cover it? | line 302 | **Resolved D-030** (caller absorbs shortfall) |
| `request_draw_*` permissionless vs rate-limited | line 303 | **Resolved D-031** (state machine serializes) |
| Ticket-batch lookup mechanism beyond 10k batches | line 304 | **Step 12 audit-prep** |
| Real-Switchboard byte-offset validation | D-035, D-060 | **Wired**; user runs `yarn test:smoke` on devnet to confirm |

---

## Suggested first message in the new session

> Continuing from `SESSION_HANDOFF.md` (step 11 done, step 12 next). Step 12 is audit prep: Merkle fuzz tests, 10k-ticket stress test, security pass, ticket-batch lookup mechanism. Want to start with `gsd-secure-phase` for the security review or jump straight to fuzz tests?

---

## Architecture summary (unchanged from step 10 — recap for context)

### Account types (state.rs)

- `ProtocolConfig` — singleton; `[CONFIG_SEED]`. Stores `treasury`, fee bps, vrf_oracle.
- `PoolTypeCounter` — one per public pool type; `[COUNTER_SEED, &[pool_type]]`. Tracks `current_round`.
- `PublicPool` — per-round; `[PUBLIC_POOL_SEED, &[pool_type], &round.to_le_bytes()]`.
- `PrivatePool` — per (creator, pool_id); `[PRIVATE_POOL_SEED, creator, &pool_id.to_le_bytes()]`. No counter (D-050).
- `TicketBatch` — one per *purchase*; `[BATCH_SEED, pool, &first_ticket_id.to_le_bytes()]`.
- `RedeemedCode` — replay marker; `[REDEEM_SEED, pool, &code_hash]`.
- `Whitelisted` — eligibility marker; `[WHITELISTED_SEED, pool, wallet]`.

### State machine

```
Open ──[commit_draw, now ≥ close_time]──→ AwaitingVrf
AwaitingVrf ──[settle_draw, randomness ready]──→ Resolved
AwaitingVrf ──[retry_draw, > 1h past close]──→ Open  (vrf_paid persists)
Resolved (public) ──[reopen_public_pool]──→ Open (round N+1)
Resolved (private) ──[stays Resolved; close_empty_private_pool only if zero tickets]
```

### Switchboard On-Demand integration (D-035)

**No `switchboard-on-demand` crate at runtime** — its `solana-v3` feature pulls `getrandom 0.3` which doesn't compile on the SBF target. `programs/raffle/src/vrf.rs` parses `RandomnessAccountData` via hardcoded byte offsets. The TS smoke test (D-060) is the production check on this assumption.

### Payout math

```
Public:   protocol_fee = pot * 50 / 10_000
          treasury     = protocol_fee - vrf_paid
          winner       = pot - protocol_fee

Private:  protocol_fee = pot * 50 / 10_000
          creator_fee  = pot * creator_fee_bps / 10_000   # 0–500 bps
          treasury     = protocol_fee - vrf_paid
          winner       = pot - protocol_fee - creator_fee
```

`creator_fee_bps + protocol_fee_bps ≤ 5.5%` is structurally guaranteed by D-049 + D-056.

---

## Conventions to keep using

- **TDD discipline per instruction.** Stub → test → RED → impl → GREEN. For tests that pass trivially against a stub, validate by deliberately breaking the implementation, watching the right tests fail, then restoring. Document the validation in DESIGN_DECISIONS.
- **Numbered design-decision entries in DESIGN_DECISIONS.md.** Append, never renumber. Each entry: Decision / What we considered / Why / What this rejects / Date.
- **Hygiene gate before commit:** clippy 0 warnings, fmt clean, tests green, TS clean, prettier clean.
- **AskUserQuestion for ambiguous calls.** Don't silently decide. Mark a recommendation. Headers ≤ 12 chars.
- **End-of-step recap format** (table + 1-2 sentences on the most interesting call + pointer to next step).
- **Anchor error codes start at 6000 and are append-only.** D-023.
- **Lamport movement asymmetry:** `system_program::transfer` for system-owned source (wallets); raw `**lamports.borrow_mut()` for raffle-owned source (PDAs). D-026, D-037.
- **Numeric arithmetic is `checked_*` everywhere.** Spec § Security line 232.
- **TS-side: `@solana/kit` only at runtime; web3.js types are isolated in `sdk/src/switchboard.ts`** (D-058 boundary).

---

## Files of interest

- [PROTOCOL_SPEC.md](PROTOCOL_SPEC.md) — source of truth, never modify
- [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) — D-001 through D-061
- [README.md](README.md) — public-facing overview
- [programs/raffle/src/lib.rs](programs/raffle/src/lib.rs) — instruction routing
- [programs/raffle/src/state.rs](programs/raffle/src/state.rs) — account structs
- [programs/raffle/src/instructions/](programs/raffle/src/instructions/) — one file per instruction
- [programs/raffle/src/merkle.rs](programs/raffle/src/merkle.rs) — keccak256 + OZ-style verification
- [programs/raffle/src/vrf.rs](programs/raffle/src/vrf.rs) — inlined Switchboard parse
- [sdk/src/index.ts](sdk/src/index.ts) — TS public surface
- [sdk/src/client.ts](sdk/src/client.ts) — RaffleClient facade
- [sdk/src/generated/](sdk/src/generated/) — Codama output (regen with `yarn codegen`)
- [tests/surfpool_smoke.test.ts](tests/surfpool_smoke.test.ts) — devnet-gated lifecycle test
