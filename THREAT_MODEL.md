# Threat Model — Tombola Raffle Protocol

**Status:** v1, audit-ready (end of step 12, 2026-05-08).
**Scope:** the on-chain Anchor program at `programs/raffle/` only. Off-chain
client behaviour, RPC abuse, and frontend security are out of scope (see
[Out-of-scope](#out-of-scope)).
**Source of truth:** `PROTOCOL_SPEC.md § Security requirements` (lines 230–239).
This file maps every spec requirement to (a) the on-chain control that
mitigates it, (b) the test that exercises that control, (c) status.

---

## Trust model

| actor | trusted to | NOT trusted to |
|---|---|---|
| **Program upgrade authority** | Deploy + upgrade the BPF binary; call `initialize_protocol` exactly once | Touch any pool; drain treasury; mutate pool state. D-009 mandates rotation to a 2-of-3 Squads multisig before mainnet. |
| **Treasury pubkey** (multisig) | Receive 0.5% fees; sign multisig spends from the treasury account | Sign on the program's behalf — the program never treats `treasury` as a signer, only as a transfer destination (see `initialize_protocol.rs`, `settle_draw_*.rs`). |
| **Switchboard On-Demand oracle** | Produce verifiable randomness via Intel-SGX commit-reveal | Manipulate randomness — handler verifies discriminator + slot freshness + seed binding. |
| **Pool creator (private pool)** | Set `creator_fee_bps` (0–500), `duration` (1h–90d), `merkle_root` | Mutate the pool after creation; receive funds before settle; redeem their own codes more than once. |
| **Anyone (permissionless)** | Buy tickets, call `commit_draw_*`, `settle_draw_*`, `reopen_public_pool` | Bypass close-time gates, claim non-winning batches, double-redeem invite codes. |
| **Ticket buyer** | Sign their own purchase tx, redeem their own invite code | Tamper with another buyer's tickets, modify pool state directly. |

---

## Spec § Security requirements — mitigation matrix

| # | Spec requirement (line) | On-chain control | Test(s) | Status |
|---|---|---|---|---|
| 1 | "Use `checked_*` arithmetic everywhere. No silent overflow." (232) | Every `+`, `-`, `*`, `/` on `u64` ledger fields uses `checked_add`/`sub`/`mul`/`div` and propagates `RaffleError::Overflow`. | `test_ticket_id_arithmetic_fuzz.rs` (P1–P7, ~3 500 boundary inputs); 70 integration tests assert correct lamport flows. | ✅ Mitigated |
| 2 | "All PDAs derived with bumps stored in their accounts." (233) | Every account struct has a `bump: u8` field; every `seeds = [...]` has the matching `bump = pool.bump` form on subsequent re-derivations. | `pdas.test.ts` cross-checks every PDA against `web3.js` v1's `findProgramAddressSync`. Every integration test re-derives PDAs from stored bumps. | ✅ Mitigated |
| 3 | "VRF result must be cryptographically verified by Switchboard before use." (234) | `vrf.rs::read_revealed_value` checks the 8-byte discriminator and `clock.slot == reveal_slot` (strict equality — the value is fresh only in the slot it was written, mirroring Switchboard's own `get_value(clock.slot)` semantics). `vrf.rs::read_seed_slot` is called by `settle_draw_*::handler` to assert `seed_slot >= pool.commit_slot` — equality is the expected real-world case because the client bundles raffle `commit_draw` and Switchboard `commit_ix` in the same tx (so both write the same slot); strict-greater fires only if the randomness account was committed in a later slot than the raffle. `randomness_account.key() == pool.vrf_request` is asserted in `settle_draw_*::handler` (the pubkey-binding check from commit time). All byte offsets are pinned by D-035 and cross-checked at every CI run by the `sb-mock` byte-layout drift detector (D-066). | `test_settle_draw_public.rs::settle_with_wrong_randomness_account_fails`, `settle_before_randomness_ready_fails`, `settle_with_stale_seed_slot_fails` (D-072), `settle_with_seed_slot_equal_to_commit_slot_succeeds` (D-072); `test_settle_draw_private.rs::settle_draw_private_with_stale_seed_slot_fails` (D-072); plus the devnet smoke test validating against a real Switchboard reveal (2026-05-09). | ✅ Mitigated. **Auditor note:** byte-offset assumption from D-035 was validated end-to-end against live Switchboard On-Demand devnet on 2026-05-09 (see `SESSION_HANDOFF.md`). The seed_slot check is defense-in-depth on top of the pubkey-binding to `pool.vrf_request` set at commit time. |
| 4 | "No authority/admin keys with pool-mutation power. Treasury pubkey only receives funds, never authorizes anything." (235) | `lib.rs` exposes no instruction that takes the treasury or upgrade-authority as a signer except `initialize_protocol` (one-shot, `init` constraint blocks replay). No pause, no drain, no admin-set instructions exist. | `test_initialize_protocol.rs::reinitialize_protocol_fails` (replay rejection). Code-search audit: zero `Signer` annotations on `treasury` accounts in the entire `instructions/` tree. | ✅ Mitigated |
| 5 | "Reentrancy is not a Solana concern in the same way as EVM, but ensure state mutations precede external transfers within instructions." (236) | All handlers follow the pattern: read inputs → validate → mutate `pool` / `batch` state → emit any system-transfer CPIs → return. The buy_ticket_*, settle_draw_* handlers explicitly comment on this ordering at the lamport-movement site. | Behavioural assertions in 70 integration tests verify that the post-tx state matches the post-transfer expected balances. No CPIs follow the lamport-movement step in any handler (code audit). | ✅ Mitigated. **Auditor note:** `system_program::transfer` is the only CPI in any handler, and it's the last operation before `Ok(())`. Reentrancy via re-entry into the raffle program from `system_program` is impossible (system program does not invoke user programs). |
| 6 | "Time checks use `Clock::get()?.unix_timestamp`, not user-supplied timestamps." (237) | `Clock::get()?.unix_timestamp` is the source for every `now < pool.close_time` check. The only user-supplied time is `first_close_time` for `initialize_public_pool` (set once, validated against `now`). | `test_buy_ticket_public::buy_after_close_time_fails`, `test_commit_draw_public::commit_before_close_fails`, `test_retry_draw_public::retry_before_timeout_fails`. | ✅ Mitigated |
| 7 | "Merkle proof verification must use a constant-time comparison and a documented hash function." (238) | `merkle.rs::verify_proof` uses `constant_time_eq` (manual XOR-fold). Hash function is keccak256 (FIPS-202), documented in D-046, D-047, with gold vectors locked by `merkle.test.ts`. Sorted-pair node hashing per OpenZeppelin scheme prevents direction-encoding attacks. | `test_merkle_fuzz.rs` P1–P5 (~1 280 random trees); `merkle.rs::tests` (10 unit tests including `tampered_root_fails_verification` and the `c0`–`c6` unbalanced tree); `merkle.test.ts` keccak256 gold vectors. | ✅ Mitigated |
| 8 | "Test the 'winning ticket lookup' path against malicious inputs: the caller could submit a `TicketBatch` that doesn't contain the winning ID. Program must reject." (239) | `settle_draw_*::handler` re-checks `winning_batch.first_ticket_id <= winner_id <= winning_batch.last_ticket_id` AND `winning_batch.pool == pool.key()`. Anchor account-discriminator check rejects non-`TicketBatch` accounts. | `test_settle_draw_public::settle_with_wrong_winning_batch_fails`, `test_settle_draw_private::settle_draw_private_with_wrong_winning_batch_fails`. | ✅ Mitigated |

---

## Defense-in-depth controls (not directly required by spec)

| control | purpose | code | test |
|---|---|---|---|
| `init` constraint on every singleton (`ProtocolConfig`, per-type `PoolTypeCounter`) | One-shot creation; replay = collision = Anchor-rejected | `initialize_protocol.rs:23`, `initialize_public_pool.rs:24` | `test_initialize_protocol::reinitialize_protocol_fails`, `test_initialize_public_pool::reinitialize_pool_fails` |
| `RedeemedCode` PDA marker | Replay protection for invite-code redemption | `redeem_invite_code.rs:108` (PDA seeded by `code_hash`) | `test_redeem_invite_code::replay_same_code_fails` |
| `Whitelisted` PDA per (pool, wallet) | Eligibility gate for `buy_ticket_private` (whitelist mode) | `buy_ticket_private.rs:38` | `test_buy_ticket_private::non_whitelisted_buyer_fails` |
| 1-hour retry timeout | Prevents `retry_draw_{public,private}` denial-of-service via early reset | `retry_draw_public.rs:48`, `retry_draw_private.rs:46` (`now >= close_time + 3600`) | `test_retry_draw_public::retry_before_timeout_fails`, `test_retry_draw_private::retry_draw_private_before_timeout_fails` |
| `vrf_paid` cap at `protocol_fee` | Treasury share never goes negative even after retries (D-036) | `commit_draw_*.rs`, `settle_draw_*.rs` | `test_retry_draw_public::retry_then_recommit_caps_refund_at_remaining_protocol_fee`, `test_retry_draw_private::retry_then_recommit_caps_refund_at_remaining_protocol_fee_private` |
| Private-pool lock-out recovery (D-072) | Without `retry_draw_private`, a Switchboard stall past 1h would permanently lock the pot in the `PrivatePool` PDA (no `reopen` path on private pools). | `retry_draw_private.rs` (mirror of `retry_draw_public`; same gates, same `vrf_paid` preservation) | `test_retry_draw_private::*` (4 tests covering before/after timeout, wrong-state, and recommit accounting) |
| `seed_slot >= commit_slot` defense-in-depth (D-072) | Blocks settling against a randomness account whose Switchboard commit predates the raffle's own `commit_draw` (would require a `pool.vrf_request` pubkey collision or upstream bug, but cheap to assert). | `vrf.rs::read_seed_slot` + `settle_draw_{public,private}::handler` | `test_settle_draw_public::settle_with_stale_seed_slot_fails`, `settle_with_seed_slot_equal_to_commit_slot_succeeds`; `test_settle_draw_private::settle_draw_private_with_stale_seed_slot_fails` |
| 5.5% combined-fee structural cap | `creator_fee + protocol_fee ≤ pot` always (D-049 + D-056) | `create_private_pool.rs::handler` (rejects bps > 500) | `test_ticket_id_arithmetic_fuzz::p5_private_split_conserves_pot` (~512 inputs) |
| Sorted-pair Merkle nodes (D-047) | Proofs don't encode left/right; second-preimage forgery requires breaking keccak256 | `merkle.rs::verify_proof` | `test_merkle_fuzz::p3_tampered_proof_step_never_verifies` |

---

## Out-of-scope

The following risk classes are **explicitly out of scope** for this on-chain
threat model. Each requires its own document or runbook:

1. **Frontend / wallet UX** — phishing, wallet-adapter spoofing, fake "buy ticket" UIs that send to attacker addresses. Mitigation = users verify the program ID + treasury via `solana program show` before signing.
2. **RPC abuse** — public RPC providers may rate-limit or de-prioritise raffle txs near close-time. Mitigation = production deployments use private RPC with priority-fee escalation; out of scope for v1.
3. **MEV around close-time** — a sufficiently motivated validator could reorder buy-ticket and commit-draw txs in the same block. Solana has no inclusion-list-style MEV mitigation. We accept this; in practice the close-time + slot freshness check makes the attack window tiny (one slot).
4. **Switchboard oracle compromise** — if Switchboard's SGX enclave is broken, randomness becomes predictable. We trust Switchboard's threat model; this is not under our control.
5. **Solana SDK or Anchor framework bugs** — depending on Anchor 1.0.2 + Solana CLI 3.1.14. Bugs in those layers are above our line.
6. **Treasury multisig key management** — the 2-of-3 Squads multisig that owns treasury post-mainnet (D-009) is governed by Spartan Advisory's key-management runbook; that runbook is the authoritative document for keyholder rotation, threshold changes, etc.
7. **Off-chain code generation** — invite codes (`generateInviteCode`) use `node:crypto.randomBytes`; quality of randomness on the *creator's* machine is a creator-controlled concern. The program never sees the bytes, only their double-keccak hash.

---

## Known residual risks

These are documented for auditor consideration. None are blockers for mainnet
launch under the trust model above:

| residual risk | impact | accepted because |
|---|---|---|
| **Ticket-batch DoS via micro-buys** | An attacker buying single tickets to spam the batch list could drive the off-chain "find winning batch" scan up to ~150ms at 10k batches (per `test_10k_stress` measurement). | Sub-second is fine; the cost is dominated by RPC round-trips, not on-chain computation. Settle itself remains O(1). For >100k batches, an indexer is recommended (out of scope for v1). |
| **`vrf_paid` shortfall absorbed by commit caller** (D-030) | If `VRF_COST_LAMPORTS` exceeds the pot's accumulated protocol-fee at commit time (only possible for tiny pools), the commit caller is reimbursed less than the actual Switchboard cost. | Sub-1-SOL pools are vanishingly rare; the gap is at most ~0.001 SOL. Public pools with the spec-mandated weekly close cadence will accumulate enough fee long before commit. Documented in D-030. |
| **Single-signer treasury spends post-launch** | Until `solana program set-upgrade-authority` rotates the treasury to the multisig, the deployer wallet temporarily controls treasury inflows but NOT outflows (the program never authorises a treasury transfer). | The deployer wallet has no on-chain power except calling `initialize_protocol` once. Post-init it's effectively a no-op until rotation. D-009 mandates rotation pre-launch. |
| **Test-only `sb-mock` program shipped to mainnet** (D-066) | Critical-if-shipped — sb-mock would let any caller fabricate "revealed" Switchboard randomness, breaking VRF integrity for every pool. | Two independent guardrails each block release independently: (1) Cargo feature `localnet-mock` off by default — default `cargo build` / `anchor build` produces no `sb_mock.so`, and the artifact (when built) is consumed only by the in-process LiteSVM byte-layout test; (2) `[workspace] exclude = ["programs/sb-mock"]` in `Anchor.toml` — Anchor knows nothing about sb-mock, cannot include it in any cluster deploy. Audit checklist line item #11 verifies `target/deploy/sb_mock.so` is absent before any production release. Residual = Negligible. |

---

## Audit checklist

Reviewers should verify, in order:

1. ✅ All `checked_*` arithmetic — grep `programs/raffle/src/instructions/` for any bare `+`/`-`/`*` on `u64` (none found at audit time).
2. ✅ All PDAs have `bump` stored — grep account structs in `state.rs`.
3. ✅ No `Signer` annotation on `treasury` accounts — code-walk every `*Accounts` struct in `instructions/`.
4. ✅ Switchboard randomness binding — `vrf.rs` byte offsets match upstream `RandomnessAccountData` layout (last validated against `@switchboard-xyz/on-demand` 3.10.1).
5. ⏳ Real-Switchboard end-to-end — run `RAFFLE_DEVNET_SMOKE=1 yarn test:smoke` once on devnet (post-deployment).
6. ✅ Fuzz coverage — `cargo test --test test_merkle_fuzz --test test_ticket_id_arithmetic_fuzz`.
7. ✅ Stress validation — `cargo test --release --test test_10k_stress -- --ignored`.
8. ✅ TS SDK matches on-chain seeds — `yarn test:unit` (cross-check vs `web3.js` v1).
9. ✅ Coverage report — read `coverage/SUMMARY.md` for the SBF-instrumentation caveat + per-handler test mapping.
10. ⏳ Treasury multisig rotation — pre-mainnet only; not required for devnet/audit.
11. ⏳ **Pre-release artifact scan** — confirm `target/deploy/sb_mock.so` is ABSENT after `NO_DNA=1 anchor build` from a clean `target/deploy/`. Per D-066, sb-mock is a localnet-only test program; its presence in any production build artifact is a release blocker. Verify the `[workspace] exclude` block in `Anchor.toml` is intact.

---

**Last updated:** 2026-05-09, post-step-12 (D-066 byte-layout drift detector landed).
