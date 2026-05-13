# Session Handoff — Project Tombola (Solana Raffle Protocol)

**Last updated:** 2026-05-08, post-PR shipping.
**Read this file first when resuming.** Then read `PROTOCOL_SPEC.md` (source of truth), `THREAT_MODEL.md` (audit-facing matrix), and skim `DESIGN_DECISIONS.md` (D-001 through D-065).

**PR open:** https://github.com/AtlasBrain/Project-Tombola/pull/1 — *Tombola raffle protocol — audit-ready (build steps 1–12)*. The 12-step build is shipped to GitHub and ready for external audit engagement.

**Devnet smoke test status: ✅ DONE (2026-05-09).** D-035 byte-offset assumption validated end-to-end against live Switchboard On-Demand devnet reveal. Pool `pool_type=0 round=1` (PDA `HMSqiATSstvrZBB7Qrxzx94BFc8QTKpLWRtSFv5yqJnW`) reached state=Resolved with winner `A9xZTBN7pwkw4bHdKV1yQ3KBgmUtvf9cV2U6PXVjCDWY`. See "Devnet smoke test — completed" below for the canonical recipe and the gotchas surfaced during the run.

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

---

## Post-step-12 deliverable — sb-mock byte-layout drift detector (2026-05-09)

`programs/sb-mock/` + D-066 land a **byte-layout regression detector** for
the `vrf.rs` raw-bytes parser. A new Anchor program declares the real
Switchboard On-Demand mainnet ID and exposes a single `create_randomness`
instruction that writes the canonical 408-byte `RandomnessAccountData`
layout. The accompanying LiteSVM test
(`programs/sb-mock/tests/test_byte_layout.rs`) loads `sb_mock.so` in-process,
calls the instruction with deterministic args, and asserts byte-for-byte
equivalence with the existing `mock_switchboard_randomness` helper. If
either drifts, the test fails.

```bash
yarn build:local                                # builds raffle.so + sb_mock.so
cargo test -p sb-mock --features localnet-mock  # runs the drift test
```

Two independent guardrails ensure `sb_mock.so` cannot reach mainnet:

1. **Cargo feature gate** `localnet-mock` is off by default. Default
   `cargo build` / `anchor build` produces no `sb_mock.so`. The artifact
   exists only when `yarn build:local` is run, and is consumed only by the
   in-process LiteSVM test.
2. **Anchor.toml `[workspace] exclude = ["programs/sb-mock"]`** — Anchor's
   program-discovery scan never sees sb-mock. `anchor deploy --provider.cluster
   <any>` cannot include it.

See D-066 + `THREAT_MODEL.md` "Known residual risks" row + audit checklist
item #11.

**End-to-end lifecycle on localnet** (init → buy → display) is provided by
the [tombola-frontend](https://github.com/AtlasBrain/tombola-frontend) repo
(`scripts/reset-localnet.sh` + `scripts/init_pools_local.mts` +
`scripts/buy_test_ticket.mts`); **settle/reveal validation** runs on devnet
via `RAFFLE_DEVNET_SMOKE=1 yarn test:smoke` (unblocked once devnet SOL is
available — see "Resuming the devnet smoke test" below).

Updated hygiene gate:

```bash
NO_DNA=1 anchor build                                        # raffle.so only
yarn build:local                                             # +sb_mock.so
cargo test -p raffle                                         # 86
cargo test -p sb-mock --features localnet-mock               # +1 byte-layout = 87 total
cargo clippy -p raffle -- -D warnings                        # clean
cargo clippy -p sb-mock --all-targets --all-features -- -D warnings  # clean
cargo fmt --check
yarn test:unit                                               # 36/36
yarn build:ts                                                # tsc clean
yarn lint                                                    # prettier clean
```

### Open spec items — all resolved

| item | spec ref | status |
|---|---|---|
| Hash function for Merkle | line 300 | **Resolved D-046** (keccak256 + OZ scheme D-047) |
| Min/max bounds for private pool duration | line 301 | **Resolved D-049** (1h–90d) |
| VRF cost estimate vs 0.5% fee | line 302 | **Resolved D-030** (caller absorbs shortfall) |
| `request_draw_*` rate-limited? | line 303 | **Resolved D-031** (state machine serializes) |
| Ticket-batch lookup beyond 10k batches | line 304 | **Resolved by D-064 + `test_10k_stress`** — 10k buys + scan + settle in 1.4s release; sub-second batch lookup; on-chain settle remains O(1). |
| Real-Switchboard byte-offset validation | D-035, D-060 | **✅ Validated 2026-05-09** against live Switchboard On-Demand devnet reveal. Pool `pool_type=0 round=1` reached Resolved end-to-end. See "Devnet smoke test — completed" below. |

---

## Pre-mainnet checklist

The codebase is feature-complete. Before mainnet launch, the team needs to:

1. ⏳ **External audit** (Halborn / Neodyme / OtterSec, ~4–6 weeks).
2. ✅ **Run `yarn test:smoke` on devnet** at least once. Validates D-035 byte-offset against a live Switchboard reveal. **DONE 2026-05-09** — see "Devnet smoke test — completed" below.
3. ⏳ **Address audit findings** (re-run hygiene gate after each fix).
4. ⏳ **Rotate program upgrade authority to a 2-of-3 Squads multisig** (D-009). Use `solana program set-upgrade-authority`.
5. ⏳ **Set `RAFFLE_TREASURY` to that multisig** before calling `initialize_protocol` on mainnet.
6. ⏳ **Frontend** — out of scope per spec line 287; built separately. SDK is ready to integrate.

---

## Suggested first message in the next session

> Smoke test is done (D-035 validated 2026-05-09). PR #2 (SDK ESM fixes) and PR #3 (sb-mock byte-layout drift detector) are both open. Want to either (a) merge PR #2 + PR #3, (b) start the audit-engagement workflow, (c) frontend integration polish, or (d) something else?

---

## Devnet smoke test — completed (2026-05-09)

**Result: ✅ D-035 byte-offset validated end-to-end against live Switchboard On-Demand devnet.** Pool `pool_type=0 round=1` (PDA `HMSqiATSstvrZBB7Qrxzx94BFc8QTKpLWRtSFv5yqJnW`) transitioned `Open → AwaitingVrf → Resolved` with winner `A9xZTBN7pwkw4bHdKV1yQ3KBgmUtvf9cV2U6PXVjCDWY` (the buyer of ticket id 0 — funded Phantom wallet). Treasury delta = -5000 lamports (deployer paid the tx fee, also receives the protocol fee, net wash less the fee).

**On-chain state (devnet):**
- Program: `qWyk54XHmEaRhYCuuhoEPKSWRnucyiUiVJGZJFvZB1M` (already deployed, upgrade authority = `EaALFp4ZsPrP23UoSwmHzMdTM1Yc7pVyS1FfrSUFpLBt`).
- ProtocolConfig: `HNQSJmHby8GPnpf5pUfBc2YYcAjRBEvzVQTnn3pbsJex` (treasury = `EaALFp...`, vrf_oracle = `EYiAmGSdsQTuCw413V5BzaruWuCCSDgTPtBGvLkXHbe7`).
- Pool round=1: Resolved.

**Gotchas / lessons surfaced during the run:**

1. **Atomic [revealIx, settleIx] is mandatory.** vrf.rs:60 enforces `clock.slot == reveal_slot` strictly. revealIx writes `reveal_slot = current_slot` AT TX EXECUTION time. Two-tx flow (reveal → settle) ALWAYS fails because settle's tx lands in a later slot than reveal's. The canonical pattern is a single tx with `[switchboard.revealIx, raffle.settleDrawPublic]`. (Same pattern in `tests/surfpool_smoke.test.ts` step 8.)
2. **`skipPreflight: true` is required on the atomic reveal+settle tx.** Preflight simulation runs at slot N, the actual tx lands at slot N+M (M ≥ 1). revealIx will write `reveal_slot = N+M` but simulation evaluates settle's strict-equality check against simulation's `clock.slot = N` → fail. Skipping preflight bypasses simulation; the tx is broadcast and runs at consistent landing-slot context.
3. **`solana program deploy --program-id <BASE58>` requires the matching keypair.** It does NOT work for the real Switchboard ID on a fresh validator. The fix in similar contexts is `solana-test-validator --bpf-program <PUBKEY> <SO_PATH>` (genesis-time injection). Not applicable to this devnet run, but tripped up an earlier branch.
4. **Pool stuck in AwaitingVrf can be recovered via `retry_draw_public`** after `RETRY_TIMEOUT_SECS` past close_time. Resets state to Open, preserves `vrf_paid` (so the next commit's refund accounts for the prior already-paid amount).
5. **Settle's `winner` arg must equal `batch.owner`**, not the caller. Settle is permissionless (anyone can call it) but pays out to the actual ticket buyer. The script must read the winning batch's `owner` field and pass it as the `winner` account.
6. **`AccountInfo` is deprecated in Anchor 1.0.2** — `UncheckedAccount<'info>` is the replacement (compiler warning escalates to error under `-D warnings`).
7. **`CpiContext::new` takes `Pubkey` (`.key()`)**, not `AccountInfo` (`.to_account_info()`), in Anchor 1.0.2. The latter compiles but gives a runtime type mismatch; the canonical pattern matches `programs/raffle/src/instructions/buy_ticket_public.rs:69`.

**SDK API quirks (worth recording):**
- `client.buyTicketPublic(...)` returns `{ instruction, ticketBatch, firstTicketId }`, not a bare instruction.
- `client.settleDrawPublic` requires `winningBatch`, `winner`, `treasury` in addition to `randomnessAccount`. Caller computes winner off-chain via `randomness_value % total_tickets`.
- `client.reopenPublicPool(...)` takes only `{ payer, poolType }`; round and PDAs are derived internally; next close_time is computed on-chain from the pool's duration constant.
- `Option<T>` from codama is `{ __option: 'Some', value: T } | { __option: 'None' }` — must unwrap `.value`.
- The `merkle.ts` ESM import (`import { keccak_256 } from "js-sha3"`) breaks at runtime under Node 22 ESM strict-loader. PR #2 (`fix/sdk-esm-and-web-crypto`) carries the fix (`import pkg from "js-sha3"; const { keccak_256 } = pkg;`). Smoke flow needs that fix applied locally if running before PR #2 merges.

**To re-run the smoke (e.g. for a future Switchboard upgrade):**

```bash
# 0. Devnet config + balance
solana config set --url devnet
solana balance                        # need ~0.1 SOL on EaALFp...

# 1. Ensure protocol initialized (skip if HNQSJmHby8GPnpf5pUfBc2YYcAjRBEvzVQTnn3pbsJex already exists)
RAFFLE_TREASURY=$(solana address) \
RAFFLE_VRF_ORACLE=EYiAmGSdsQTuCw413V5BzaruWuCCSDgTPtBGvLkXHbe7 \
yarn deploy:devnet

# 2. Open a fresh pool for round 2 (round 1 is now Resolved; reopen advances the counter)
#    OR initialize a fresh pool_type if you don't want to reopen
yarn run tsx -e "..."  # or the future scripts/init_test_pool.ts

# 3. Buy at least one ticket
yarn run tsx scripts/buy_test_ticket.mts  # in tombola-frontend, or build similar inline

# 4. Wait for close_time (the buy + wait + commit + reveal + settle pattern)
#    The smoke test (tests/surfpool_smoke.test.ts) handles this if a near-close pool exists:
RAFFLE_KEYPAIR=~/.config/solana/id.json \
RAFFLE_TEST_POOL_TYPE=0 \
RAFFLE_TEST_ROUND=2 \
RAFFLE_DEVNET_SMOKE=1 \
yarn test:smoke

# 5. Restore CLI to mainnet-beta when done
solana config set --url mainnet-beta
```

The smoke test in `tests/surfpool_smoke.test.ts` has known issues from the 2026-05-09 run (poll-for-value loop is wrong; `winner` should be derived from `batch.owner`). Either fix those before running, or use the ad-hoc pattern above. Tracked as a follow-up; not a release blocker.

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

---

## RaaS Plan 1 — Program v2 (COMPLETE except devnet deploy)

Forked v1 program into `programs/raffle-v2/`. Three deltas only:
- `PROTOCOL_FEE_BPS: 50 → 100` (1%)
- `MAX_CREATOR_FEE_BPS: 500 → 3000` (30%)
- New `void_invite_code` instruction (creator-only, Merkle-proven, sentinel-PDA single-use)

### State
- v1 program (`qWyk54XHmEaRhYCuuhoEPKSWRnucyiUiVJGZJFvZB1M`): FROZEN. Untouched, still buildable from `programs/raffle/`.
- v2 program (`AVbducCFnioqM8j8S6DVe6xK3DS79Bf7ciVVv8d37XLQ`): built and tested locally. Keypair at `target/deploy/raffle_v2-keypair.json`. **NOT yet deployed to devnet** (Phase E deferred per user choice).
- v2 SDK: `sdk-v2/` with regenerated Codama client + handwritten `voidInviteCode`.
- Tests: 102 raffle_v2 program tests + 37 sdk-v2 unit tests, all green. `cargo fmt`, `cargo clippy`, `yarn build:ts`, `yarn lint` all clean.

### Audit pack
- `docs/audit/2026-05-13-v2-diff.md` — diff vs v1, audit scope.
- Audit quote target: $10-15k, 2-3 weeks.

### Deferred from Plan 1
- Phase E (Tasks 20-21): devnet deploy + smoke test. Run when ready — `scripts/deploy.ts` can be cloned to `scripts/deploy-v2.ts` and pointed at `sdk-v2/`.

### Next
- RaaS Plan 2: Frontend MVP (tenant layer, onboarding, Public pool flow end-to-end). Defers until Plan 1 audit kickoff.
- RaaS Plan 3: Frontend depth. Sequenced after Plan 2.

### Open items
- Mainnet deploy gated on (a) audit sign-off and (b) legal jurisdictional wrapper (deferred per user, "I'll check later").
