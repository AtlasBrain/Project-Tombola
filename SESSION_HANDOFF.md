# Session Handoff — Project Tombola (Solana Raffle Protocol)

**Last updated:** 2026-05-08, end of step 12.
**Read this file first when resuming.** Then read `PROTOCOL_SPEC.md` (source of truth), `THREAT_MODEL.md` (audit-facing matrix), and skim `DESIGN_DECISIONS.md` (D-001 through D-065).

---

## Where we are

**🎯 The 12-step build sequence is complete. The codebase is audit-ready.**

| step | what | commit |
|---|---|---|
| 1 | Anchor v1 scaffold | `dda4273` |
| 2 | State + protocol init | `e5dfdf5` (+ `ff777f5` hygiene) |
| 3 | `buy_ticket_public` + `TicketBatch` | `38f34c2` |
| 4 | VRF commit/settle/retry | `ba897a7` (+ `58eea7b` decisions) |
| 5 | `reopen_public_pool` | `fd61423` |
| 6 | Public-pool E2E lifecycle | `810a7cc` |
| 7 | Merkle proof verification | `43c8acf` |
| 8 | `create_private_pool` | `ebf043d` |
| 9 | `redeem_invite_code` | `22b7279` |
| 10 | Private buy + draw + close | `84b5d49` |
| 11 | TS SDK + deploy scripts + devnet smoke | `41e2748` |
| 12 | Audit prep — fuzz + stress + coverage + threat model | _this commit_ |

**Next phase = audit engagement, not a step-13.**

---

## Working state

**Branch:** `claude/hungry-poincare-cd2701` (worktree off `main`). Working tree clean.

**Versions of record:** Anchor 1.0.2, Solana CLI 3.1.14 (Agave), Rust 1.89.0, yarn 1.22.22, Node ≥ 20, cargo-llvm-cov 0.8.5, proptest 1.5.

**Tests:**
- **Rust:** 86 across 18 binaries (default `cargo test`); +1 `#[ignore]`'d stress test (opt-in via `--ignored`).
  - 70 LiteSVM integration tests (one file per instruction + lifecycle E2Es).
  - 6 Merkle proptest properties (`test_merkle_fuzz.rs` — 5 properties × 256 cases + 1 smoke).
  - 10 ticket-arithmetic proptest properties (`test_ticket_id_arithmetic_fuzz.rs` — 7 properties × 512 cases + 3 smoke).
  - `test_10k_stress.rs` — 10 000 single-ticket buys + draw + settle, runs in **1.4s release-mode**.
- **TS unit:** 36 across 3 files (vitest). Run via `yarn test:unit`.
- **TS smoke (devnet):** `tests/surfpool_smoke.test.ts` — env-gated by `RAFFLE_DEVNET_SMOKE=1`.

**Hygiene check at any time:**
```bash
cd "/Users/marwanchahboun/Desktop/Project Tombola/.claude/worktrees/hungry-poincare-cd2701"
source "$HOME/.cargo/env" && export PATH="$HOME/.local/share/solana/install/active_release/bin:$HOME/.local/bin:$PATH"
NO_DNA=1 anchor build
cargo test                                                         # 86 default
cargo test --release -- --ignored                                  # +1 stress
cargo clippy --all-targets                                          # 0 warnings
cargo fmt --check                                                   # clean
yarn test:unit                                                      # 36/36
yarn build:ts                                                       # tsc clean
yarn lint                                                           # prettier clean
```

---

## Step 12 deliverables — what shipped

### Decisions (D-062 through D-065)

- **D-062**: cargo-llvm-cov 0.8.5 is the coverage tool of record (rejected: cargo-tarpaulin).
- **D-063**: proptest 1.5 for fuzz; two suites (Merkle + ticket-arithmetic) (rejected: cargo-fuzz, both).
- **D-064**: 10k-ticket stress test runs the full LiteSVM lifecycle, marked `#[ignore]` (rejected: state seeding, hybrid).
- **D-065**: `THREAT_MODEL.md` is a separate audit-facing artifact at the project root (rejected: section in DESIGN_DECISIONS.md, gsd-secure-phase output).

### Files added

```
THREAT_MODEL.md                                     # audit-facing matrix
coverage/SUMMARY.md                                 # coverage report + SBF caveat
programs/raffle/tests/test_merkle_fuzz.rs           # 6 tests
programs/raffle/tests/test_ticket_id_arithmetic_fuzz.rs  # 10 tests
programs/raffle/tests/test_10k_stress.rs            # 1 test (#[ignore])
```

### Files modified

```
DESIGN_DECISIONS.md          # D-062 → D-065 + open-item table update
README.md                    # full deploy + SDK + audit-checklist rewrite
SESSION_HANDOFF.md           # this file
.gitignore                   # coverage/html/, .profraw, .proptest-regressions
programs/raffle/Cargo.toml   # +proptest 1.5 dev-dep
```

### Open spec items — all resolved

| item | spec ref | status |
|---|---|---|
| Hash function for Merkle | line 300 | **Resolved D-046** (keccak256 + OZ scheme D-047) |
| Min/max bounds for private pool duration | line 301 | **Resolved D-049** (1h–90d) |
| VRF cost estimate vs 0.5% fee | line 302 | **Resolved D-030** (caller absorbs shortfall) |
| `request_draw_*` rate-limited? | line 303 | **Resolved D-031** (state machine serializes) |
| Ticket-batch lookup beyond 10k batches | line 304 | **Resolved by D-064 + `test_10k_stress`** — 10k buys + scan + settle in 1.4s release; sub-second batch lookup; on-chain settle remains O(1). |
| Real-Switchboard byte-offset validation | D-035, D-060 | **Wired** in step 11; user runs `RAFFLE_DEVNET_SMOKE=1 yarn test:smoke` once on devnet to confirm before mainnet. |

---

## Pre-mainnet checklist

The codebase is feature-complete. Before mainnet launch, the team needs to:

1. ⏳ **External audit** (Halborn / Neodyme / OtterSec, ~4–6 weeks).
2. ⏳ **Run `yarn test:smoke` on devnet** at least once. Validates D-035 byte-offset against a live Switchboard reveal. Requires deploying the program + initializing protocol on devnet first.
3. ⏳ **Address audit findings** (re-run hygiene gate after each fix).
4. ⏳ **Rotate program upgrade authority to a 2-of-3 Squads multisig** (D-009). Use `solana program set-upgrade-authority`.
5. ⏳ **Set `RAFFLE_TREASURY` to that multisig** before calling `initialize_protocol` on mainnet.
6. ⏳ **Frontend** — out of scope per spec line 287; built separately. SDK is ready to integrate.

---

## Suggested first message in the next session

> The 12-step build is done; codebase is audit-ready. I want to either (a) run the devnet smoke test to validate the Switchboard byte-offset assumption, (b) ship the PR for audit engagement, or (c) start the frontend. What's the priority?

---

## Architecture summary (steady-state recap)

### Account types (state.rs)

- `ProtocolConfig` — singleton; `[CONFIG_SEED]`. Stores `treasury`, fee bps, vrf_oracle.
- `PoolTypeCounter` — one per public pool type; `[COUNTER_SEED, &[pool_type]]`.
- `PublicPool` — per-round; `[PUBLIC_POOL_SEED, &[pool_type], &round.to_le_bytes()]`.
- `PrivatePool` — per (creator, pool_id); `[PRIVATE_POOL_SEED, creator, &pool_id.to_le_bytes()]`.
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

`programs/raffle/src/vrf.rs` parses `RandomnessAccountData` via hardcoded byte offsets — the `switchboard-on-demand` crate's `solana-v3` feature pulls `getrandom 0.3` which doesn't compile on the SBF target. The TS smoke test (D-060) is the production check on this assumption.

### Payout math

```
Public:   protocol_fee = pot * 50 / 10_000
          treasury     = protocol_fee - min(vrf_paid, protocol_fee)
          winner       = pot - protocol_fee

Private:  protocol_fee = pot * 50 / 10_000
          creator_fee  = pot * creator_fee_bps / 10_000   # 0–500 bps
          treasury     = protocol_fee - min(vrf_paid, protocol_fee)
          winner       = pot - protocol_fee - creator_fee
```

Verified by `test_ticket_id_arithmetic_fuzz` properties P4–P7 across ~3 500 boundary inputs.

---

## Conventions to keep using (post-12)

- **TDD discipline per change.** Stub → test → RED → impl → GREEN. Validate negative tests by deliberately breaking the impl.
- **Numbered design-decision entries.** Append, never renumber. Each entry: Decision / What we considered / Why / What this rejects / Date.
- **Hygiene gate before commit:** clippy 0 warnings, fmt clean, all tests green, TS clean, prettier clean.
- **AskUserQuestion for ambiguous calls.** Don't silently decide.
- **End-of-step recap format** (table + 1-2 sentences on the most interesting call + pointer to next step).
- **Anchor error codes start at 6000 and are append-only.** D-023.
- **Lamport movement asymmetry:** `system_program::transfer` for system-owned source; raw `**lamports.borrow_mut()` for raffle-owned source. D-026, D-037.
- **Numeric arithmetic is `checked_*` everywhere.** Spec § Security line 232.
- **TS-side: `@solana/kit` only at runtime; web3.js types are isolated in `sdk/src/switchboard.ts`** (D-058 boundary).
- **Audit-facing artifacts:** `THREAT_MODEL.md` (per spec § Security mapping), `coverage/SUMMARY.md` (per-handler test mapping with the SBF caveat).

---

## Files of interest

- [PROTOCOL_SPEC.md](PROTOCOL_SPEC.md) — source of truth, never modify.
- [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) — D-001 through D-065.
- [THREAT_MODEL.md](THREAT_MODEL.md) — audit-facing security matrix.
- [coverage/SUMMARY.md](coverage/SUMMARY.md) — coverage report with SBF caveat.
- [README.md](README.md) — public-facing overview, deploy guide, SDK quickstart.
- [programs/raffle/src/lib.rs](programs/raffle/src/lib.rs) — instruction routing.
- [programs/raffle/src/state.rs](programs/raffle/src/state.rs) — account structs.
- [programs/raffle/src/instructions/](programs/raffle/src/instructions/) — one file per instruction.
- [programs/raffle/src/merkle.rs](programs/raffle/src/merkle.rs) — keccak256 + OZ-style verification.
- [programs/raffle/src/vrf.rs](programs/raffle/src/vrf.rs) — inlined Switchboard parser.
- [programs/raffle/tests/test_merkle_fuzz.rs](programs/raffle/tests/test_merkle_fuzz.rs) — proptest Merkle fuzz.
- [programs/raffle/tests/test_ticket_id_arithmetic_fuzz.rs](programs/raffle/tests/test_ticket_id_arithmetic_fuzz.rs) — proptest arithmetic fuzz.
- [programs/raffle/tests/test_10k_stress.rs](programs/raffle/tests/test_10k_stress.rs) — `#[ignore]`'d stress test.
- [sdk/src/index.ts](sdk/src/index.ts) — TS public surface.
- [sdk/src/client.ts](sdk/src/client.ts) — RaffleClient facade.
- [sdk/src/generated/](sdk/src/generated/) — Codama output.
- [tests/surfpool_smoke.test.ts](tests/surfpool_smoke.test.ts) — devnet-gated lifecycle test.
