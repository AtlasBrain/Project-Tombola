# Tombola Raffle Protocol — Pre-External-Audit Review

**Reviewer scope:** worktree `7056f8d`, full codebase, read-only.
**Reference:** PROTOCOL_SPEC.md, DESIGN_DECISIONS.md (D-001..D-071), THREAT_MODEL.md, SESSION_HANDOFF.md.

---

## 1. Verdict

The code is unusually clean for a self-described pre-audit drop: arithmetic is checked everywhere, PDA derivations are consistent, the threat model is mapped one-for-one against the spec's security clauses, fuzz + stress tests are real, and the design-decision log makes deviations defensible rather than hand-waved. An auditor will give it a positive first impression.

It is **not** audit-ready as it stands, however. There is one acknowledged-but-untreated structural gap — **no `retry_draw_private` instruction** — that turns the entire private-pool product line into a permanent funds-lock if Switchboard ever stalls past the 1-hour timeout for a private pool. The team has explicitly acknowledged this in D-071 and ships a keeper that logs "STUCK" and pages a human, but on-chain there is no recovery path: the lamports in the `PrivatePool` PDA become unspendable. An external auditor will flag this as Critical regardless of D-071, because the spec's own line 107 ("Funds remain locked in the pool PDA, never lost") is contradicted for private pools.

A second issue — the inconsistency between THREAT_MODEL.md's stated VRF binding ("`seed_slot >= pool.commit_slot + 1`") and the actual `vrf.rs` (which only checks `clock.slot == reveal_slot` and never calls the defined-but-unused `read_seed_slot`) — is not a fund-loss vector but will burn auditor trust. It signals "doc and code drifted." Fix both gaps and the codebase is genuinely ready for a serious auditor.

Recommendation: **2–3 days of fixes**, then engage.

---

## 2. Critical findings

### C-1. No `retry_draw_private` — stuck private pools brick the pot forever
**File:** `programs/raffle/src/lib.rs` (no instruction defined); `programs/raffle/src/instructions/` (no file).
**Surfaced in:** D-071, `scripts/run_draw_devnet.ts:46-48, 588-592`.

The public flow has `retry_draw_public` (constants.rs:59, retry_draw_public.rs) which any wallet can call 1 hour past close_time to reset `AwaitingVrf → Open` and allow a fresh commit. The private flow has **no equivalent**. If Switchboard fails to fulfill a randomness commit for any reason (queue offline during the reveal slot, fee market spike causing the reveal tx to drop, oracle SLA breach), the `PrivatePool` is permanently stuck in `AwaitingVrf`:

- `settle_draw_private` requires `clock.slot == reveal_slot` (vrf.rs:60) — irrecoverable once that slot passes.
- `close_empty_private_pool` requires `total_tickets == 0` (close_empty_private_pool.rs:17) — fails by definition once tickets have been sold.
- No instruction exists that resets `state == AwaitingVrf → Open` for a private pool.

The pot lamports are therefore unspendable. D-071 acknowledges this and dismisses it as "human paging only" — but the human has no on-chain action available. PROTOCOL_SPEC.md line 107 explicitly says "Funds remain locked in the pool PDA, never lost," which applies to both pool types per the line's context. **This is a direct spec contradiction**.

**Fix:** Add `retry_draw_private` mirroring the public version: same `state == AwaitingVrf` + `now >= close_time + RETRY_TIMEOUT_SECS` gates, same `vrf_paid` accumulation semantics. Wire into the keeper's STUCK branch.

### C-2. Doc/code drift on Switchboard slot binding will be flagged by any auditor
**Files:** `THREAT_MODEL.md` row 3 of mitigation matrix vs. `programs/raffle/src/vrf.rs:60` and `programs/raffle/src/vrf.rs:69-84` (`read_seed_slot` defined but never called from any instruction).

THREAT_MODEL.md claims `vrf.rs::parse_randomness_account_data` checks "`seed_slot >= pool.commit_slot + 1`, `reveal_slot <= clock.slot`, and that `randomness_account` matches the one stored at commit time." The actual code does **none** of those things in that form. It checks `clock.slot == reveal_slot` (strict equality, vrf.rs:60) and pubkey match (settle_draw_public.rs:65-69). `read_seed_slot` exists but is never called.

In practice the binding **is** strong enough: bundling Switchboard's `commitIx` with `commit_draw_*` in the same tx pins `seed_slot` to the commit slot, and the strict-equality reveal-slot check makes the reveal a single-slot window. So there is **no exploitable bug** here — but the audit firm will read the threat model first and the code second and immediately call out the mismatch. That kind of finding makes them dig harder everywhere else and inflates the engagement cost.

**Fix:** Either (a) actually call `read_seed_slot` and assert `seed_slot == pool.commit_slot + 1` (or whatever Switchboard guarantees — verify against `@switchboard-xyz/on-demand` SDK source), making the threat model accurate, or (b) rewrite the threat model row to describe what the code actually does. Option (a) is more defensible because it makes the binding explicit and auditable on a single line.

### C-3. (Not a critical — see "important" §3)

No other fund-loss-class issues found. Arithmetic, PDA seeds, fee splits, account close flows, and treasury authority are all sound under the trust model.

---

## 3. Important findings

### I-1. `vrf.rs` byte-offset parser is the single point of failure for randomness integrity
**File:** `programs/raffle/src/vrf.rs:32-37`.

The offsets `SEED_SLOT_OFFSET=104`, `REVEAL_SLOT_OFFSET=144`, `VALUE_OFFSET=152`, `SB_RANDOMNESS_DATA_LEN=408`, and the discriminator `[10, 66, 229, 135, 220, 239, 217, 114]` are hardcoded. Switchboard On-Demand can change the layout of `RandomnessAccountData` in any minor release (their crate is pre-1.0). The discriminator check pins the *type* but not the *version* — Switchboard could re-derive the discriminator under the same type name if they restructure.

Mitigations in place:
- `programs/sb-mock` is a feature-gated drift detector (D-066) that builds the canonical layout from the Switchboard crate types and compares offsets against this file.
- The 2026-05-09 devnet smoke test validated the offsets against live Switchboard.

What's missing:
- The drift detector is not wired into CI. A Switchboard upgrade would only be caught if someone manually re-runs `cargo build --features localnet-mock` on the sb-mock program — which nobody will do at 3am when an upgrade lands.
- There is no on-chain "minimum compatible Switchboard program version" assertion (Switchboard programs deploy at fixed program IDs; we could match against the expected program ID owner of the randomness account at commit time).

**Fix:** Add a GitHub Actions job that runs the sb-mock drift detector weekly against the latest Switchboard crate version. Additionally, in `commit_draw_*`, enforce `randomness_account.owner == SB_PROGRAM_ID` via Anchor account constraint.

### I-2. `reopen_public_pool` can produce already-past-close rounds on long operator lag
**File:** `programs/raffle/src/instructions/reopen_public_pool.rs:62-67`.

`new_close = previous.close_time + duration` — fine in steady state. But if reopen runs `2 × duration` late (operator was down for two weeks on the Weekly pool), `new_close < now`. The new round is born in `Open` state with `close_time` in the past, which means:
- No tickets can be bought (`buy_ticket_public.rs:54` requires `now < close_time`).
- `commit_draw_public` can immediately be called for a 0-ticket pool, marking it Resolved.
- The cron will then immediately reopen again, possibly cascading several rounds before catching up.

Not a fund-loss vector, but produces a confusing on-chain history (multiple zero-ticket Resolved rounds within seconds) and wastes rent. Also: if the lag is long enough that consecutive `reopen → commit (zero) → resolve → reopen` cycles fire, you'll burn through 3+ pool PDAs of rent per operator outage.

**Fix:** In `reopen_public_pool.rs`, after computing `new_close`, if `new_close <= now`, snap forward: `new_close = now + duration` (or `now + ((now - previous.close_time).div_ceil(duration) * duration)`). This is a spec deviation worth documenting; the spec's `close_time = previous + duration` assumes timely operation. Discuss with team.

### I-3. `close_empty_private_pool` has no state-machine gate
**File:** `programs/raffle/src/instructions/close_empty_private_pool.rs:11-19`.

The only gate is `pool.total_tickets == 0` plus `has_one = creator`. There is no `state == Open` requirement. Today this is safe by code paths: a 0-ticket pool that hits `commit_draw_private` is fast-pathed to `Resolved` (commit_draw_private.rs:43-52), and after that close still works (Anchor's `close = creator` is state-agnostic). But this *also* means the creator can close the pool while it is still `Open` and before `close_time` — i.e., they can abandon the pool unilaterally at any moment as long as nobody has bought yet.

The "creator abandons their pool" outcome is arguably fine (only creator's rent at stake), but the spec at line 60 says "Creator pays rent for pool PDA at creation" and line 105 frames close as "creator can reclaim their PDA rent" specifically in the zero-ticket-after-close case. The current code allows close at any time.

**Fix:** Add `constraint = pool.state == PoolState::Open && now >= pool.close_time || pool.state == PoolState::Resolved` (or similar). Or document explicitly that creators may abandon `Open` empty pools at will.

### I-4. Sorted-pair Merkle has no proof-length bound
**File:** `programs/raffle/src/merkle.rs:24-34`, `programs/raffle/src/instructions/redeem_invite_code.rs:217`.

`verify_proof` iterates `proof.len()` keccak hashes. Solana's CU budget caps this in practice (~200k CU at 1 keccak ~85 CU... well within budget for tree depths up to ~64, supporting 2^64 leaves which is irrelevant). Not a real DoS vector. But: there is no explicit `require!(proof.len() <= MAX_PROOF_LEN)`. An auditor will ask why. Easy line item to add (`MAX_PROOF_LEN = 32`, supporting 4B-leaf trees — vastly more than any practical invite-code set).

Also note: the leaf-hash double-hash (`keccak(keccak(code))`) provides the standard OpenZeppelin domain separation between 32-byte leaves and 64-byte internal node preimages. This is correct and prevents second-preimage forgery. ✅

### I-5. Permissionless `settle_draw_*` + caller-controlled `winner` arg validation
**Files:** `programs/raffle/src/instructions/settle_draw_public.rs:24-30, 88-102`; `settle_draw_private.rs:19-23, 76-90`.

The `winner` account is passed as `UncheckedAccount` and validated against `winning_batch.owner` via `require_keys_eq!` in the handler. The `winning_batch` is also caller-supplied and validated by re-deriving the ticket range. This is correct: an attacker can only succeed if they pass the *actual* winning batch (since `winner_id = random_u64 % total_tickets` is determined on-chain). No way to redirect funds.

But two minor concerns:
- The randomness `value` is converted to `u64` by taking only `value[0..8]` (settle_draw_public.rs:76-80). The other 24 bytes are discarded. This is acceptable for a uniform distribution since `random_u64 % total_tickets` is unbiased only when `total_tickets` is a power of 2 — for arbitrary `N`, there's a small modulo bias proportional to `(2^64 mod N) / 2^64`, which for `N ≤ 10^9` is ~5×10^-12 bias. Negligible but worth documenting.
- "Permissionless settle" means any wallet pays the tx fee to settle. No incentive issue (winner doesn't sign), but if winner is a Squads multisig that can't easily receive plain lamports... not a problem on Solana, just noting.

### I-6. `vrf_paid` clamping is correct but undertested for the adversarial-inflation scenario
**Files:** `programs/raffle/src/instructions/commit_draw_public.rs:75-76`, `settle_draw_public.rs:112-114`.

The cap logic `remaining_fee = protocol_fee.saturating_sub(pool.vrf_paid); refund = remaining_fee.min(VRF_COST_LAMPORTS)` ensures `pool.vrf_paid ≤ protocol_fee` always, so settle's `treasury_share = protocol_fee - vrf_paid` never underflows. Reviewed against an adversarial caller spamming retry-recommit: each cycle adds at most `VRF_COST_LAMPORTS` but caps at `protocol_fee`, so total drainage from treasury share is at most `protocol_fee` itself. ✅

The integration test `retry_then_recommit_caps_refund_at_remaining_protocol_fee` exists (per THREAT_MODEL row 5 of defense-in-depth). I'd suggest adding a *property* test: random pot sizes, random number of retries, assert `pool.vrf_paid + treasury_share == protocol_fee` invariant always holds.

### I-7. Operator daemon failure modes & cron idempotency
**Files:** `.github/workflows/draw.yml`, `scripts/run_draw_devnet.ts`.

Reviewed:
- ✅ Concurrency group prevents overlapping cron runs.
- ✅ Each transition is atomic-permissionless on-chain (D-067), so race-on-double-fire resolves cleanly (second tx fails with a state error, no fund risk).
- ✅ Secret keypair is staged via `printf '%s'` (no shell interpolation, no echo of secret) and chmod'd 600.
- ✅ Operator keypair only pays tx fees + receives commit refund — losing the key is annoying but not catastrophic (rotate the workflow secret, no funds at risk).
- ⚠️ GH Actions schedules can be delayed >15 min under load. 1-hour `RETRY_TIMEOUT_SECS` is enough margin, but in a sustained GH outage the daemon stalls. Public pools self-heal via `retry_draw_public`. Private pools cannot (see C-1).
- ⚠️ No alerting on the keeper's "STUCK" log line. If the GitHub Actions runner emits a STUCK warning, nobody is paged. For private pools where this is non-recoverable, this is bad operational hygiene.

**Fix:** Wire STUCK detection to a Discord/Slack webhook or PagerDuty. Or, more conservatively, fail the GH Actions job on any STUCK log so the red workflow shows up in the team's GitHub notifications.

### I-8. SDK ↔ on-chain ABI drift risk
**Files:** `sdk/src/generated/` (Codama-emitted, not reviewed line-by-line).

D-061 documents Codama-generated builders + a handwritten facade. As long as the SDK is regenerated whenever instruction signatures change, drift is impossible. The risk is: does CI fail when the SDK is out of date relative to the IDL? Looking at `package.json` (not opened — flagging for verification), there should be a `yarn build:ts` step that depends on regen, AND a CI assertion that `git diff sdk/src/generated/` is clean post-regen. If that assertion is missing, ABI drift can land silently in a PR.

**Fix:** Confirm CI has a "SDK is regenerated" check. If not, add it.

---

## 4. Minor findings & code-quality notes

- **`initialize_public_pool.rs`** does not explicitly initialize `commit_slot` and `vrf_paid` on the `pool` struct. They default to 0 from account init zeroing, but every other handler that touches `PublicPool` explicitly sets all fields. Inconsistent.
- **`reopen_public_pool.rs:34`** uses `.expect("round overflow")` which panics rather than returning a clean `ErrorCode::Overflow`. Practically unreachable (u64::MAX rounds), but inconsistent with the rest of the codebase's checked-arithmetic style.
- **`close_empty_private_pool.rs:30`** has `let _ = ErrorCode::NonEmptyPool;` — looks like a TDD artifact (D-057 confirms this is intentional to keep `NonEmptyPool` referenced from the handler too, but a normal reader will read it as dead code). Replace with `#[allow(dead_code)]` on the enum variant or remove the stub.
- **`vrf.rs`** uses `try_borrow_data()` twice for the two reader fns; could be one borrow and two slice reads if both are ever called in one instruction. Minor.
- **Error code re-ordering:** `Unauthorized = 6000` but it's only used in `initialize_protocol` (one place). It would be clearer to group errors by lifecycle (init, buy, draw, redeem, close) rather than by step number in the build sequence. Auditors reading error.rs cold will appreciate the regroup.
- **`PoolState` enum:** no `#[non_exhaustive]`. If a future migration adds a state, IDL consumers will silently truncate. Worth `#[non_exhaustive]` or at minimum a doc-comment about adding new variants only at the end.
- **`TicketBatch`'s `pool` field is redundant** with the PDA seed (the seed already encodes the pool). Keeping it is defensive against PDA seed-substitution attacks (Anchor's seed check prevents that anyway, but defense-in-depth). Fine to keep — just note it's redundant.
- **Test gaps I noticed (not exhaustive):**
  - No test that exercises the close-time skew case (I-2).
  - No proptest on the `vrf_paid` invariant across N retries (I-6).
  - No test that `close_empty_private_pool` rejects `state == AwaitingVrf` (it currently doesn't — see I-3).
  - The `coverage/SUMMARY.md` SBF-instrumentation caveat is acknowledged but means line coverage numbers are not directly auditable.

---

## 5. Improvement advice (pre-audit checklist, ordered)

1. **(Critical) Add `retry_draw_private`.** Mirror `retry_draw_public` exactly: same gates, same `vrf_paid` accumulation semantics, same permissionless. Add the keeper STUCK→RETRY transition. Without this, the auditor's first email will be about funds lockup. Land this with new integration tests covering: AwaitingVrf < 1h fails, AwaitingVrf >= 1h succeeds and resets state, post-retry recommit caps refund correctly. ~½ day.
2. **(Critical) Reconcile vrf.rs and THREAT_MODEL.md.** Either call `read_seed_slot` and assert `seed_slot == commit_slot + 1` (preferred — makes the binding explicit and on-chain), or rewrite the threat model row to describe the actual `clock.slot == reveal_slot` strict-equality semantics. Get this consistent before any auditor reads either file. ~2 hours.
3. **(High) Add `randomness_account.owner == SWITCHBOARD_PROGRAM_ID` constraint** at `commit_draw_*` and `settle_draw_*` boundaries. Today the discriminator check alone could theoretically be forged by a Switchboard program upgrade or a different program writing the same byte pattern (extremely unlikely but auditors love this kind of belt-and-suspenders).
4. **(High) Wire the sb-mock drift detector into CI** on a weekly schedule, against the latest `switchboard-on-demand` crate version on crates.io. Currently it's a manual check.
5. **(High) Fix `close_empty_private_pool` state-machine gate** (I-3) — at minimum add `constraint = pool.state == PoolState::Resolved || (pool.state == PoolState::Open && now >= pool.close_time)`. Doc the spec-vs-code resolution in DESIGN_DECISIONS.md.
6. **(High) Decide on the `reopen_public_pool` close-time-snap behavior** (I-2). Either accept the "born past close" outcome and document it as expected, or implement the snap-forward. Either way, write a test.
7. **(Medium) Formalize the state-machine in a single diagram** in the repo (`docs/state-machine.svg` or ASCII in PROTOCOL_SPEC.md). Auditors will rebuild this on their own — give them the canonical version, with retry transitions and zero-ticket fast-paths annotated.
8. **(Medium) Add invariant property tests:**
   - `pool.vrf_paid + treasury_share == protocol_fee` at every settle.
   - `winner_share + treasury_share + creator_fee == pot` at every private settle.
   - For any sequence of `buy → buy → commit → retry → commit → settle`, ending lamports equal expected by construction.
9. **(Medium) Add `MAX_PROOF_LEN` constant** and `require!(proof.len() <= MAX_PROOF_LEN)` in `redeem_common_gates`. 32 supports 4B-leaf trees; gives auditors an explicit upper bound to reason about.
10. **(Low) Tighten error-code naming and grouping** (move `Unauthorized` near the only handler that uses it; group by lifecycle not by build step).
11. **(Low) Confirm CI fails on stale SDK regen.** A `yarn build:ts && git diff --exit-code sdk/src/generated/` step is the standard fix.
12. **(Low) Document the modulo-bias** in the randomness-to-winner mapping (settle_draw_*.rs comment near line 85): bias is negligible at any realistic ticket count but worth a sentence so auditors don't ask.

---

## 6. Post-audit / pre-mainnet items

These are explicitly **not** pre-audit blockers but the team must address them before any mainnet deploy:

1. **Treasury multisig rotation (D-009).** Generate a fresh program keypair offline, `anchor keys sync`, deploy to mainnet, transfer `upgrade_authority` to the Squads 2-of-3, wipe the local keypair. Tracked but not done.
2. **Treasury pubkey rotation.** `ProtocolConfig.treasury` is set once at init and never changeable. If the multisig pubkey is ever compromised or rotated, the protocol has no migration path. Decide now whether to add a one-time admin-gated `update_treasury` (would deviate from "no admin keys" — high risk of misuse) or accept that treasury rotation = full redeploy. Document the decision.
3. **Monitoring & runbook.** STUCK detection on private pools (post C-1 fix → page on retry needed > N times in a row). Treasury-balance alerting. Pool-not-resolved-past-T alerting. RPC-fee-spike alerting.
4. **VRF cost canary.** Run a probe daily that measures real Switchboard On-Demand cost on mainnet. If it ever exceeds `VRF_COST_LAMPORTS = 0.002 SOL`, you'll start under-refunding callers — the protocol still functions but commit becomes economically unattractive. Adjust the constant via upgrade.
5. **Mainnet operator key in a real KMS**, not a GH Actions secret. The devnet pattern of `printf` into a temp file is fine for devnet; production should use AWS KMS / GCP KMS / similar with the operator daemon running on a dedicated VM rather than in GH Actions.
6. **`target/deploy/sb_mock.so` artifact scan** in the mainnet release pipeline (THREAT_MODEL audit checklist item 11). Make this a hard build-time gate, not a manual check.
7. **Post-audit re-deployment of the program with a fresh keypair** if the audit firm finds any issue requiring the program ID to be rotated. Plan for it.
8. **Indexer / batch-lookup optimisation** if/when any pool routinely exceeds ~5k batches per round. Current settle is O(1) on-chain but the off-chain "find the winning batch" RPC scan grows linearly. Spec line 195 acknowledges this. Not a launch blocker.
9. **MEV / priority-fee policy near close time.** Today the keeper does not bid priority fees. On mainnet, the commit tx may need to outbid spam. Add a configurable priority-fee floor.
10. **Decide whether private pool creators should be allowed to set `merkle_root = [0u8; 32]`.** Today it's allowed (no validation) and produces a permanently-unredeemable pool (the creator wastes their rent). Either reject explicitly or add a `close_unused_private_pool` path that lets the creator reclaim rent before any tickets are sold (related to I-3).

---

## Closing note

The protocol's structural choices — perpetual public pools, single-shot private pools, parimutuel-by-construction, no admin keys — are all sound and well-implemented. The pre-audit gaps above are concentrated in two narrow areas: (1) private-pool failure recovery, and (2) one threat-model documentation drift. Fix both and an external auditor will spend their time on the genuinely interesting questions (VRF binding subtleties, Merkle scheme edge cases, fee-split invariants) rather than burning hours on "the docs say X but the code does Y."

Recommendation: address C-1, C-2, I-2/I-3 and the I-1 CI hookup before engaging an audit firm. Estimated 2–3 engineering days. Everything else in §3-§4 can be addressed during or after the audit.
