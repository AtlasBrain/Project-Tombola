# Localnet Randomness Seeding via sb-mock — Design

**Date:** 2026-05-09
**Author:** AtlasBrain
**Status:** **DOWNSIZED** (2026-05-09). Originally approved as a full localnet lifecycle harness; downscoped to byte-layout drift detector only after the [tombola-frontend](https://github.com/AtlasBrain/tombola-frontend) overlap analysis surfaced (a) an existing localnet UI-dev workflow in the frontend repo and (b) Phantom's incompatibility with localhost RPC. The orchestrator (`scripts/seed_resolved_pool.ts`) and the `validator:local` / `lifecycle:local` yarn scripts described in Sections 4–7 below were dropped. The implemented scope is: `programs/sb-mock/` (program + Cargo manifest + src/lib.rs) plus `programs/sb-mock/tests/test_byte_layout.rs` (the drift detector) plus `Anchor.toml [workspace] exclude` plus `yarn build:local`. See D-066 in `DESIGN_DECISIONS.md` for the as-shipped record. The original sections below are preserved for historical reference.
**Implements:** D-066 in DESIGN_DECISIONS.md
**Branch:** `claude/charming-montalcini-fc6020`

---

## Goal

Allow a developer to run the full raffle lifecycle (`init_protocol → init_pool → buy → commit_draw → fake reveal → settle_draw → reopen`) end-to-end against a local `solana-test-validator`, with no devnet SOL, no real Switchboard, and zero risk of the test scaffolding leaking onto mainnet.

The current state forces every lifecycle dry-run through either (a) LiteSVM in Rust (in-process; can't exercise the TS SDK or RPC code paths) or (b) devnet (requires real SOL and the deferred smoke test). This adds the missing middle tier: real RPC + real validator + faked Switchboard.

## Non-Goals

- Any change to the raffle program. `vrf.rs` keeps its raw-bytes parser (D-035).
- Surfpool / Mollusk integration. Out of scope; byte layout is already compatible if added later.
- Resuming the deferred devnet smoke test. Tracked separately in SESSION_HANDOFF.md.
- A general-purpose Switchboard simulator. sb-mock implements exactly the post-reveal layout `vrf.rs` parses, nothing more.

## Architecture

```
programs/
  raffle/                # existing — untouched
  sb-mock/               # NEW
    Cargo.toml
    src/lib.rs           # one instruction: create_randomness
scripts/
  seed_resolved_pool.ts  # NEW orchestrator
  _helpers.ts            # existing — reused for RPC, kit setup, signers
docs/specs/
  2026-05-09-localnet-mock-design.md  # this document
DESIGN_DECISIONS.md      # +D-066
THREAT_MODEL.md          # +1 row (test-only program leakage)
SESSION_HANDOFF.md       # post-12 deliverable note
package.json             # +"lifecycle:local", +"build:local"
Anchor.toml              # +sb-mock under [programs.localnet] only
Cargo.toml               # workspace +programs/sb-mock
```

`sb-mock` declares `id!("SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv")` — the real Switchboard On-Demand mainnet program ID. On a fresh `solana-test-validator` that ID is unallocated, so `solana program deploy --program-id SBondMD...` succeeds and the binary lives at the same address Switchboard would occupy on mainnet. The raffle program never CPIs to Switchboard (`vrf.rs` uses `try_borrow_data` only), so the only thing sb-mock has to do is write the right 408 bytes to the randomness account passed into `commit_draw` / `settle_draw`.

## sb-mock Program

### Instruction

```rust
pub fn create_randomness(
    ctx: Context<CreateRandomness>,
    seed_slot: u64,
    reveal_slot: u64,
    value: [u8; 32],
) -> Result<()>
```

### Account context

| account          | role                  | constraint                                                                                         |
| ---------------- | --------------------- | -------------------------------------------------------------------------------------------------- |
| `randomness`     | `Signer`, `mut`       | fresh keypair, allocated within the handler via `system_program::create_account` CPI (408 bytes, owner = `sb_mock::ID`) |
| `payer`          | `Signer`, `mut`       | funds rent for the 408-byte account                                                                |
| `system_program` | program               | invoked for the `create_account` CPI                                                               |

The `randomness` account is a fresh keypair-signed account — the script generates it, signs the tx with both the payer and the randomness keypair, and sb-mock allocates + writes the data via `system_instruction::create_account` (Anchor's `#[account(init, ...)]` macro can't set a custom owner on non-PDA accounts, so we call the system program manually).

### Body — exact byte layout

Mirrors `programs/raffle/tests/common/mod.rs:188-258` and `programs/raffle/src/vrf.rs:17-26`:

```
0..8     : SB_DISCRIMINATOR = [10, 66, 229, 135, 220, 239, 217, 114]
8..40    : authority Pubkey (zero)
40..72   : queue Pubkey (zero)
72..104  : seed_slothash [u8; 32] (zero)
104..112 : seed_slot u64 LE       (from arg)
112..144 : oracle Pubkey (zero)
144..152 : reveal_slot u64 LE     (from arg)
152..184 : value [u8; 32]         (from arg)
184..280 : _ebuf2 [u8; 96] (zero)
280..408 : _ebuf1 [u8; 128] (zero)
```

### Errors

`SbMockError::WrongAccountSize` — fires if `data.len() != 408`. Defensive only; `init` with `space = 408` should make this unreachable.

### Cargo manifest

`programs/sb-mock/Cargo.toml`:

```toml
[package]
name = "sb-mock"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib", "lib"]
name = "sb_mock"

[features]
default = []
localnet-mock = []
no-entrypoint = []
no-idl = []
cpi = ["no-entrypoint"]
anchor-debug = []
idl-build = ["anchor-lang/idl-build"]

[dependencies]
anchor-lang = "1.0.2"
```

The `localnet-mock` feature gates the `#[program]` module and the Anchor-generated entrypoint via `#[cfg(feature = "localnet-mock")]`. Without the feature, the crate compiles to a stub library with no `entrypoint!` macro emitted — default `anchor build` produces no `target/deploy/sb_mock.so`. (Verification step in the implementation plan: build with and without the feature, confirm the `.so` is present in one and absent in the other.)

### Rust integration test

`programs/sb-mock/tests/test_byte_layout.rs` — runs only with `--features localnet-mock`:

1. Spin up LiteSVM, load `sb_mock.so`.
2. Call `create_randomness(seed=42, reveal=99, value=[0xAB; 32])`.
3. Read the account data back.
4. Assert byte-for-byte equivalence with the existing `mock_switchboard_randomness` helper called with the same args.

This is the drift-detection harness: if either the helper or the program changes layout, the test fails.

## Mainnet Guardrails (three layers)

### Layer 1 — Cargo feature gate
- `localnet-mock` feature off by default in `programs/sb-mock/Cargo.toml`.
- `#[cfg(feature = "localnet-mock")]` on the `#[program]` module → no entrypoint without the feature.
- Workspace `Cargo.toml` lists `programs/sb-mock` as a member but does not enable the feature.
- Default `cargo build`, `cargo test`, and `anchor build` produce no `sb_mock.so`.

### Layer 2 — Anchor.toml cluster gating
```toml
[programs.localnet]
raffle = "qWyk54XHmEaRhYCuuhoEPKSWRnucyiUiVJGZJFvZB1M"
sb-mock = "SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv"

[programs.devnet]
raffle = "qWyk54XHmEaRhYCuuhoEPKSWRnucyiUiVJGZJFvZB1M"
# sb-mock intentionally absent
```

`anchor deploy --provider.cluster devnet` cannot include sb-mock. There is no `[programs.mainnet]` entry to add to.

### Layer 3 — Script preflight
`scripts/seed_resolved_pool.ts` resolves the configured RPC URL and asserts it matches `^https?://(127\.0\.0\.1|localhost)(:|$)`. Mismatch → throw with a message pointing to D-066.

### Skipped: runtime date check
A hardcoded `Clock::unix_timestamp` cutoff inside sb-mock would silently break in 2030+ and adds runtime complexity. The three layers above are sufficient defense-in-depth.

## scripts/seed_resolved_pool.ts

### Preconditions
- `solana-test-validator` running on `127.0.0.1:8899` with a clean ledger.
- `target/deploy/raffle.so` and `target/deploy/sb_mock.so` exist (built via `yarn build:local`).
- A funded keypair at `~/.config/solana/id.json` (test-validator airdrop is fine).

### Lifecycle

1. **Preflight** — assert RPC URL is localhost; abort otherwise.
2. **Build & deploy check** — confirm both `.so` files exist; deploy each with `solana program deploy --program-id <DECLARED_ID>` if not already deployed.
3. **`initialize_protocol`** — `treasury = deployer`, `vrf_oracle = deployer` (both arbitrary on localnet).
4. **`initialize_public_pool`** — `pool_type = 0` (Weekly), `first_close_time = now + 30s`.
5. **Buy phase** — three buyers, varying quantities (e.g. 5/3/2 = 10 tickets total). Each is a fresh airdropped keypair calling `buy_ticket_public`.
6. **Wait** — sleep until `close_time + 5s`.
7. **Generate randomness keypair** — `rk = Keypair::generate()`.
8. **`commit_draw_public`** — pool transitions Open → AwaitingVrf, randomness pubkey bound to round.
9. **Atomic tx with retry**:
   ```
   tx = [
     sb_mock::create_randomness(rk, seed_slot=current, reveal_slot=current, value=H(seed)),
     raffle::settle_draw_public(pool, rk, ...),
   ]
   ```
   - Fetch `slot = await rpc.getSlot({commitment: 'processed'})` immediately before signing.
   - Set `reveal_slot = slot` in the create_randomness arg.
   - Submit with `commitment: 'processed'`.
   - On `RandomnessNotReady` (slot drift), retry up to 5 times. Empirically resolves in 1–2 attempts at ~400ms slots.
10. **`reopen_public_pool`** — round 2 opens with `first_close_time = now + 30s`.
11. **Assertions** —
    - Round 1 `PublicPool.status == Resolved` and `winning_ticket_id` is set.
    - Round 2 `PublicPool.status == Open` at PDA `[public_pool, [0], 2_le]`.
    - Treasury balance increased by `protocol_fee` (with `vrf_paid` accounted).
12. **Print summary** — pool addresses, winner ticket, treasury delta, total tickets.

### Same-tx-bundling rationale

`vrf.rs:60` enforces `clock.slot == reveal_slot` strictly. Any two-tx approach (write randomness, then settle) races the slot ticker — by the time settle lands, slot has advanced past reveal_slot. Bundling both into one atomic tx guarantees both see the same `Clock::slot` (Solana evaluates all instructions in a tx at one slot context), so as long as the script's pre-fetched slot matches the landing slot, settle passes.

The retry loop absorbs the rare case where slot drifts between `getSlot()` and tx landing. With `commitment: 'processed'` the round-trip is ~1 slot, so 1–2 retries always succeed.

## Tests

### Existing test suite (must remain green)
- 86 Rust LiteSVM tests + 1 `#[ignore]` stress test.
- 36 TS unit tests (vitest).

### New tests
- `programs/sb-mock/tests/test_byte_layout.rs` — 1 test, gated on `--features localnet-mock`. Asserts byte-for-byte equivalence with `mock_switchboard_randomness` helper.
- `scripts/seed_resolved_pool.ts` — itself is the integration test. Exits 0 on success.
- `package.json` adds:
  - `"build:local": "anchor build --features localnet-mock"`
  - `"lifecycle:local": "tsx scripts/seed_resolved_pool.ts"`

### Hygiene gate
```
NO_DNA=1 anchor build                                        # no sb_mock.so
NO_DNA=1 anchor build --features localnet-mock               # sb_mock.so produced
cargo test --workspace                                       # 86 + new layout test = 87
cargo clippy --all-targets --all-features                    # 0 warnings
cargo fmt --check                                            # clean
yarn test:unit                                               # 36/36
yarn build:ts                                                # tsc clean
yarn lint                                                    # prettier clean
solana-test-validator --reset &                              # background
yarn lifecycle:local                                         # exit 0
```

## Documentation updates

### D-066 (DESIGN_DECISIONS.md)
> **Decision:** Localnet randomness seeding is implemented as a separate Anchor program `sb-mock` deployed at the real Switchboard On-Demand mainnet program ID (`SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv`) on a fresh `solana-test-validator`. A single instruction `create_randomness(seed_slot, reveal_slot, value)` writes the 408-byte `RandomnessAccountData` layout that `vrf.rs` parses. Three guardrails prevent mainnet leakage: (1) Cargo feature `localnet-mock` off by default, (2) Anchor.toml lists sb-mock under `[programs.localnet]` only, (3) `seed_resolved_pool.ts` asserts RPC URL is localhost. Settle's strict `clock.slot == reveal_slot` constraint is satisfied by atomic-tx-bundling create_randomness with settle_draw, with retry on slot drift.
>
> **What we considered:** (a) raw account-data injection without a program — rejected: account ownership wouldn't match Switchboard, harder to audit. (b) Full Switchboard CPI mock — rejected: requires solving SBF + getrandom which D-035 already rejected; far more code than needed. (c) Runtime epoch/timestamp check inside sb-mock as a fourth guardrail — rejected: hardcoded date rots, runtime complexity for negligible marginal safety beyond three existing layers.
>
> **Why:** unblocks full TS-SDK + RPC lifecycle testing without devnet SOL; covers the gap between LiteSVM (in-process) and devnet (real but expensive). Maintains audit posture — sb-mock is provably absent from any non-localnet build artifact.
>
> **Date:** 2026-05-09.

### THREAT_MODEL.md
Add row:

| # | Threat | Likelihood | Impact | Mitigation | Residual |
| - | ------ | ---------- | ------ | ---------- | -------- |
| 13 | Test-only `sb-mock` program shipped to mainnet | Critical-if-shipped | Total compromise of randomness | (1) Cargo feature `localnet-mock` off by default; (2) Anchor.toml `[programs.localnet]` only; (3) `seed_resolved_pool.ts` localhost preflight; (4) audit checklist line item | Negligible |

### SESSION_HANDOFF.md
Append a "Post-12 deliverables" subsection describing the localnet seeding lifecycle, with a one-line resume command (`yarn lifecycle:local`). Update the hygiene-check block to include `--features localnet-mock` and `yarn lifecycle:local`.

## Risks and open questions

- **None blocking.** Slot-drift retry has a theoretical worst-case of unbounded retries on a stalled validator; bounded to 5 attempts, fail-fast on validator issues.
- **Future-friendly:** if the Switchboard layout changes in `RandomnessAccountData` v2, the byte-layout test fails and the helper + sb-mock + vrf.rs all need to be updated together. Drift detection is by design.

## Out of scope

- Frontend dev workflow (separate repo).
- Devnet smoke test resumption.
- Multi-pool lifecycle (only the weekly public-pool path is covered; private pool seeding could be added later by extending the script).
- Surfpool integration.
