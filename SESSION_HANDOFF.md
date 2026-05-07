# Session Handoff — Project Tombola (Solana Raffle Protocol)

**Last updated:** 2026-05-08, end of step 10.
**Read this file first when resuming. Then read `PROTOCOL_SPEC.md` (source of truth) and skim `DESIGN_DECISIONS.md` (D-001 through D-057).**

---

## Where we are

The Rust on-chain program is **feature-complete**. Every instruction in the spec exists, all 70 tests across 17 binaries are green, clippy + rustfmt clean.

Steps 1–10 of the 12-step build sequence (PROTOCOL_SPEC.md § Build sequence, lines 271–284) shipped:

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

Steps remaining:
- **Step 11** — TypeScript SDK (`sdk/`) + deployment scripts (`scripts/`) + day-0 launch script + one Surfpool/devnet smoke test that actually exercises real Switchboard On-Demand (D-032). Largest remaining piece by LoC.
- **Step 12** — Audit prep: fuzz tests on Merkle (spec line 310), 10k-ticket stress test (spec line 311), security review pass, full coverage report, threat model walkthrough. Also resolve the last open-item: ticket-batch lookup mechanism beyond 10k batches.

---

## Working state

**Branch:** `main`. Working tree clean. Last commit `84b5d49`.

**Versions of record:** Anchor 1.0.2, Solana CLI 3.1.14 (Agave), Rust 1.89.0 host (project pin), 1.95.0 also installed but not used. yarn 1.22.22 via corepack at `~/.local/bin/yarn`.

**Tests:** 70 across 17 binaries — 1 lib unit (test_id) + 10 merkle unit tests + 14 instruction test files (initialize_protocol, initialize_public_pool, buy_ticket_public, commit_draw_public, settle_draw_public, retry_draw_public, reopen_public_pool, full_public_lifecycle, create_private_pool, redeem_invite_code, buy_ticket_private, commit_draw_private, settle_draw_private, close_empty_private_pool, full_private_lifecycle).

**Hygiene check at any time:**
```bash
cd "/Users/marwanchahboun/Desktop/Project Tombola"
source "$HOME/.cargo/env" && export PATH="$HOME/.local/share/solana/install/active_release/bin:$HOME/.local/bin:$PATH"
NO_DNA=1 anchor build
cargo test
cargo clippy --all-targets
cargo fmt --check
```

---

## Architecture summary

### Account types (state.rs)

- `ProtocolConfig` — singleton; `[CONFIG_SEED]`. Stores `treasury`, fee bps, vrf_oracle.
- `PoolTypeCounter` — one per public pool type; `[COUNTER_SEED, &[pool_type]]`. Tracks `current_round`.
- `PublicPool` — per-round; `[PUBLIC_POOL_SEED, &[pool_type], &round.to_le_bytes()]`. Fields include `commit_slot`, `vrf_paid`, `state` (Open/AwaitingVrf/Resolved).
- `PrivatePool` — per (creator, pool_id); `[PRIVATE_POOL_SEED, creator, &pool_id.to_le_bytes()]`. Adds `creator_fee_bps`, `access_mode`, `merkle_root`. No counter (D-050).
- `TicketBatch` — one per *purchase*; `[BATCH_SEED, pool, &first_ticket_id.to_le_bytes()]`. Holds inclusive `[first_ticket_id, last_ticket_id]` and `owner`.
- `RedeemedCode` — replay marker; `[REDEEM_SEED, pool, &code_hash]`. Existence = code consumed.
- `Whitelisted` — eligibility marker for WhitelistMode; `[WHITELISTED_SEED, pool, wallet]`.

### Instruction routing (lib.rs)

```
initialize_protocol
initialize_public_pool
buy_ticket_public
commit_draw_public
settle_draw_public
retry_draw_public
reopen_public_pool
create_private_pool
redeem_invite_code_whitelist     // split per D-052
redeem_invite_code_one_ticket    // split per D-052
buy_ticket_private
commit_draw_private
settle_draw_private              // 3-way payout
close_empty_private_pool
```

### State machine

```
Open ──[commit_draw, now ≥ close_time]──→ AwaitingVrf
AwaitingVrf ──[settle_draw, randomness ready]──→ Resolved
AwaitingVrf ──[retry_draw, > 1h past close]──→ Open  (vrf_paid persists)
Resolved (public) ──[reopen_public_pool]──→ Open (round N+1)
Resolved (private) ──[stays Resolved; close_empty_private_pool only if zero tickets]
```

Zero-ticket short-circuit in commit_draw_*: if `total_tickets == 0`, skip VRF entirely and go straight to Resolved (spec line 105).

### Switchboard On-Demand integration (D-035)

**No `switchboard-on-demand` crate at runtime** — its `solana-v3` feature pulls `getrandom 0.3` which doesn't compile on the SBF target. Instead `programs/raffle/src/vrf.rs` parses `RandomnessAccountData` via hardcoded byte offsets:

```
0..8     : discriminator [10, 66, 229, 135, 220, 239, 217, 114]
104..112 : seed_slot u64 LE
144..152 : reveal_slot u64 LE
152..184 : value [u8; 32]
```

Tests fabricate the account via `tests/common/mod.rs::mock_switchboard_randomness`. Step 11's devnet smoke test will catch any drift from real Switchboard.

### Payout math

**Public (settle_draw_public):**
```
protocol_fee  = pot * 50 / 10_000
winner_share  = pot - protocol_fee
treasury      = protocol_fee - vrf_paid
```

**Private (settle_draw_private):**
```
protocol_fee  = pot * 50 / 10_000              // 0.5%
creator_fee   = pot * creator_fee_bps / 10_000 // 0–5%
winner_share  = pot - protocol_fee - creator_fee
treasury      = protocol_fee - vrf_paid
```

`creator_fee_bps + protocol_fee_bps ≤ 5.5%` is structurally guaranteed by D-049's hard cap, so checked_sub never underflows (D-056).

`vrf_paid` is the cumulative refund the protocol paid commit-callers; capped at `protocol_fee` so treasury share never goes negative even after retries (D-036).

---

## Conventions to keep using

- **TDD discipline per instruction.** Stub → write test → see RED → implement → GREEN. For tests that pass trivially against stub (init constraints, address checks), validate by *deliberately breaking* the implementation, watching the test fail, then restoring. Document the validation in DESIGN_DECISIONS (e.g. D-021, D-045, D-053).
- **Numbered design-decision entries in DESIGN_DECISIONS.md.** Append, never renumber. Each entry: Decision / Spec ref / Why / What this rejects / Date.
- **Hygiene gate before commit:** clippy 0 warnings, fmt clean, tests green. (User caught me on this after step 2.)
- **AskUserQuestion for ambiguous calls.** Don't silently decide. Mark a recommendation. Headers ≤ 12 chars.
- **End-of-step recap format** (table + 1-2 sentences on the most interesting call + pointer to next step).
- **Anchor error codes start at 6000 and are append-only.** D-023.
- **Lamport movement asymmetry:** `system_program::transfer` for system-owned source (wallets); raw `**lamports.borrow_mut()` for raffle-owned source (PDAs). D-026, D-037.
- **Numeric arithmetic is `checked_*` everywhere.** Spec § Security line 232.

---

## Open items

| item | spec ref | status |
|---|---|---|
| Hash function for Merkle | line 300 | **Resolved D-046** (keccak256 + OZ scheme D-047) |
| Min/max bounds for private pool duration | line 301 | **Resolved D-049** (1h–90d) |
| VRF cost estimate; does 0.5% fee cover it? | line 302 | **Resolved D-030** (caller absorbs shortfall) |
| `request_draw_*` permissionless vs rate-limited | line 303 | **Resolved D-031** (state machine serializes) |
| Ticket-batch lookup mechanism beyond 10k batches | line 304 | **Step 12 audit-prep** (defer until stress numbers in) |

---

## Suggested first message in the new session

> Continuing from `SESSION_HANDOFF.md` (step 10 done, step 11 next). Before diving into TS SDK + deploy scripts, I want to lock in the TS stack — `@solana/kit` vs `@coral-xyz/anchor` for the client, plus the Switchboard On-Demand JS SDK choice. Open AskUserQuestion?

That's the natural gate — the TS-side stack choice is the kind of decision the user will want to make explicitly.

---

## Files of interest

- [PROTOCOL_SPEC.md](PROTOCOL_SPEC.md) — source of truth, never modify
- [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) — D-001 through D-057
- [README.md](README.md) — public-facing overview
- [programs/raffle/src/lib.rs](programs/raffle/src/lib.rs) — instruction routing
- [programs/raffle/src/state.rs](programs/raffle/src/state.rs) — account structs
- [programs/raffle/src/instructions/](programs/raffle/src/instructions/) — one file per instruction
- [programs/raffle/src/merkle.rs](programs/raffle/src/merkle.rs) — keccak256 + OZ-style verification
- [programs/raffle/src/vrf.rs](programs/raffle/src/vrf.rs) — inlined Switchboard parse
- [programs/raffle/tests/common/mod.rs](programs/raffle/tests/common/mod.rs) — shared LiteSVM + Merkle + mock helpers
