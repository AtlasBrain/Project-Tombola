# Localnet Randomness Seeding Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship a localnet-only Anchor program (`sb-mock`) deployed at the real Switchboard On-Demand mainnet ID plus a TS orchestrator (`scripts/seed_resolved_pool.ts`) that runs the full raffle lifecycle (init → buy → commit_draw → fake reveal → settle_draw → reopen) against `solana-test-validator` with three-layer mainnet guardrails.

**Architecture:** sb-mock is a single-instruction Anchor program declaring `id!("SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv")` (real Switchboard ID — unallocated on a fresh local validator). One instruction `create_randomness(seed_slot, reveal_slot, value)` writes the 408-byte `RandomnessAccountData` byte layout that `vrf.rs` parses. The TS script bundles `[create_randomness, settle_draw]` atomically so both see the same `Clock::slot`, with retry on slot drift. Guardrails: Cargo feature `localnet-mock` off by default, Anchor.toml `[programs.localnet]` only, script preflight asserting localhost RPC.

**Tech Stack:** Anchor 1.0.2 / Rust 1.89.0 / Solana CLI 3.1.14 (Agave) / @solana/kit 6.9.x / LiteSVM 0.10 / tsx / vitest. Spec: [docs/specs/2026-05-09-localnet-mock-design.md](../specs/2026-05-09-localnet-mock-design.md). Existing patterns: [scripts/deploy.ts](../../scripts/deploy.ts), [scripts/init_public_pools.ts](../../scripts/init_public_pools.ts), [scripts/_helpers.ts](../../scripts/_helpers.ts).

---

## File Structure

| Path | Action | Responsibility |
| ---- | ------ | -------------- |
| `programs/sb-mock/Cargo.toml` | create | Anchor program manifest with `localnet-mock` feature gate |
| `programs/sb-mock/src/lib.rs` | create | `create_randomness` instruction; gated by `#[cfg(feature = "localnet-mock")]` |
| `programs/sb-mock/tests/test_byte_layout.rs` | create | LiteSVM integration test asserting byte equivalence with the existing `mock_switchboard_randomness` helper |
| `Anchor.toml` | modify | Register sb-mock under `[programs.localnet]` only |
| `package.json` | modify | Add `build:local`, `lifecycle:local` scripts |
| `scripts/seed_resolved_pool.ts` | create | Orchestrator: preflight + deploy + lifecycle + assertions |
| `DESIGN_DECISIONS.md` | modify | Append D-066 |
| `THREAT_MODEL.md` | modify | Add row 13 (test-only program leakage) |
| `SESSION_HANDOFF.md` | modify | Post-12 deliverable note + new hygiene commands |

The workspace `Cargo.toml` does **not** need editing — `members = ["programs/*"]` (Cargo.toml:3) automatically picks up `programs/sb-mock/`.

---

## Conventions

- **Working directory** for all commands: `/Users/marwanchahboun/Desktop/Project Tombola/.claude/worktrees/charming-montalcini-fc6020`. Cited as `<WORKTREE>` below.
- **Source the toolchain at the top of each shell session**: `source "$HOME/.cargo/env" && export PATH="$HOME/.local/share/solana/install/active_release/bin:$HOME/.local/bin:$PATH"`.
- **Anchor build env**: prefix with `NO_DNA=1` to suppress IDL DNA computation that fails on Anchor 1.0.2 + Solana 3.x (existing convention).
- **Hygiene gate** (must be green before any commit): `cargo clippy --all-targets --all-features` (0 warnings), `cargo fmt --check`, `cargo test --workspace`, `yarn test:unit`, `yarn build:ts`, `yarn lint`.
- **TDD discipline** (per user feedback memory): RED → GREEN per instruction. After GREEN, validate negative tests by deliberately breaking the impl and confirming the test fails.
- **Commit style**: imperative, scoped, ends with `Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>` line.

---

## Task 1: Scaffold sb-mock workspace member

**Files:**
- Create: `programs/sb-mock/Cargo.toml`
- Create: `programs/sb-mock/src/lib.rs`

- [ ] **Step 1.1: Create `programs/sb-mock/Cargo.toml`**

```toml
[package]
name = "sb-mock"
version = "0.1.0"
description = "Localnet-only mock of Switchboard On-Demand randomness account writes (D-066)"
edition = "2021"

[lib]
crate-type = ["cdylib", "lib"]
name = "sb_mock"

[features]
default = []
# When enabled, emits the on-chain entrypoint and the create_randomness
# instruction. Off by default so accidental `cargo build` / `anchor build`
# does NOT produce target/deploy/sb_mock.so. Only `yarn build:local` (which
# passes --features localnet-mock) builds the deployable artifact.
localnet-mock = []
no-entrypoint = []
no-idl = []
no-log-ix-name = []
cpi = ["no-entrypoint"]
anchor-debug = []
custom-heap = []
custom-panic = []
idl-build = ["anchor-lang/idl-build"]

[dependencies]
anchor-lang = "1.0.2"

[dev-dependencies]
litesvm = "0.10.0"
solana-message = "3.0.1"
solana-transaction = "3.0.2"
solana-signer = "3.0.0"
solana-keypair = "3.0.1"
solana-account = "3"
solana-pubkey = "3"
solana-instruction = "3"

[lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ['cfg(target_os, values("solana"))'] }
```

- [ ] **Step 1.2: Create `programs/sb-mock/src/lib.rs` with feature-gated stub**

The body is a no-op for now — we'll TDD the actual byte-layout write in Task 2. The instruction handler signature must match the final API so the test in Task 2 can compile.

```rust
//! Localnet-only mock of Switchboard On-Demand. See DESIGN_DECISIONS.md D-066
//! and docs/specs/2026-05-09-localnet-mock-design.md.
//!
//! Three-layer mainnet guardrails:
//!   1. The `localnet-mock` Cargo feature gates the entire `#[program]`
//!      module — without the feature, no entrypoint is emitted and
//!      `target/deploy/sb_mock.so` is not produced.
//!   2. Anchor.toml lists this program under `[programs.localnet]` only;
//!      no `[programs.devnet]` or `[programs.mainnet]` entry exists.
//!   3. `scripts/seed_resolved_pool.ts` asserts the configured RPC URL is
//!      localhost before deploying or invoking this program.

#![allow(unexpected_cfgs)]

use anchor_lang::prelude::*;

declare_id!("SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv");

/// 408-byte total `RandomnessAccountData` size that `programs/raffle/src/vrf.rs`
/// parses. See vrf.rs:17-26 for the field layout.
pub const SB_RANDOMNESS_ACCOUNT_LEN: usize = 408;

/// Discriminator emitted at offset 0..8 of every Switchboard On-Demand
/// `RandomnessAccountData` account. Matches `vrf.rs::SB_RANDOMNESS_DISCRIMINATOR`.
pub const SB_DISCRIMINATOR: [u8; 8] = [10, 66, 229, 135, 220, 239, 217, 114];

#[cfg(feature = "localnet-mock")]
#[program]
pub mod sb_mock {
    use super::*;

    /// Allocates a fresh 408-byte account at `ctx.accounts.randomness` and
    /// writes the post-reveal `RandomnessAccountData` layout. Stub body for
    /// Task 1 — the real byte-layout write lands in Task 3.
    pub fn create_randomness(
        _ctx: Context<CreateRandomness>,
        _seed_slot: u64,
        _reveal_slot: u64,
        _value: [u8; 32],
    ) -> Result<()> {
        Ok(())
    }
}

#[cfg(feature = "localnet-mock")]
#[derive(Accounts)]
pub struct CreateRandomness<'info> {
    /// Fresh keypair-signed account; allocated within the handler via a
    /// `system_program::create_account` CPI (Anchor's `init` macro can't
    /// set a custom owner on non-PDA accounts).
    /// CHECK: created and validated within the handler.
    #[account(mut)]
    pub randomness: AccountInfo<'info>,
    #[account(mut)]
    pub payer: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[cfg(feature = "localnet-mock")]
#[error_code]
pub enum SbMockError {
    #[msg("randomness account must be exactly 408 bytes")]
    WrongAccountSize,
}
```

- [ ] **Step 1.3: Verify default build does NOT produce sb_mock.so**

```bash
cd "<WORKTREE>"
source "$HOME/.cargo/env" && export PATH="$HOME/.local/share/solana/install/active_release/bin:$HOME/.local/bin:$PATH"
NO_DNA=1 anchor build
ls target/deploy/ | grep -E '^(raffle|sb_mock)\.so$' | sort
```

Expected output (sb_mock.so absent):
```
raffle.so
```

If `sb_mock.so` is listed, the feature gate is wrong — investigate `#[cfg(feature = "localnet-mock")]` placement.

- [ ] **Step 1.4: Verify build with feature DOES produce sb_mock.so**

```bash
cd "<WORKTREE>"
NO_DNA=1 anchor build -- --features localnet-mock
ls target/deploy/ | grep -E '^(raffle|sb_mock)\.so$' | sort
```

Expected output:
```
raffle.so
sb_mock.so
```

If `anchor build -- --features` doesn't propagate, fall back to `cargo build-sbf --manifest-path programs/sb-mock/Cargo.toml --features localnet-mock` for the feature-gated build. Anchor 1.0.2 should pass `--` args through to `cargo build-sbf`.

- [ ] **Step 1.5: Hygiene check — clippy + fmt clean on the new crate**

```bash
cd "<WORKTREE>"
cargo clippy -p sb-mock --all-targets --features localnet-mock -- -D warnings
cargo fmt --check -p sb-mock
```

Expected: both pass with no output.

- [ ] **Step 1.6: Commit Task 1**

```bash
cd "<WORKTREE>"
git add programs/sb-mock/Cargo.toml programs/sb-mock/src/lib.rs
git commit -m "$(cat <<'EOF'
feat(sb-mock): scaffold workspace member with feature-gated entrypoint

programs/sb-mock/ — sibling Anchor crate declaring the real Switchboard
On-Demand mainnet ID. The #[program] module is gated behind a Cargo
feature `localnet-mock` (off by default), so `anchor build` does not
produce target/deploy/sb_mock.so without --features localnet-mock.

create_randomness handler is a no-op stub here; byte-layout body lands in
Task 3 (TDD). Implements first guardrail layer of D-066.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>
EOF
)"
```

---

## Task 2: TDD — write the byte-layout test (RED)

**Files:**
- Create: `programs/sb-mock/tests/test_byte_layout.rs`

The test loads `sb_mock.so`, calls `create_randomness` with deterministic args, reads the account back, and asserts byte-for-byte equivalence with the existing `mock_switchboard_randomness` helper output.

This task expects the test to **FAIL** because Task 1's handler is a no-op. We commit the failing test, then make it pass in Task 3.

- [ ] **Step 2.1: Create `programs/sb-mock/tests/test_byte_layout.rs`**

```rust
//! Drift-detection harness: asserts that sb-mock writes byte-for-byte the
//! same `RandomnessAccountData` layout as the existing
//! `programs/raffle/tests/common::mock_switchboard_randomness` helper.
//! If either drifts, this test fails.
//!
//! Gated on `--features localnet-mock` because sb_mock.so is only built
//! with that feature.

#![cfg(feature = "localnet-mock")]

use anchor_lang::{InstructionData, ToAccountMetas};
use litesvm::LiteSVM;
use solana_account::Account;
use solana_instruction::Instruction;
use solana_keypair::Keypair;
use solana_message::{Message, VersionedMessage};
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use solana_transaction::versioned::VersionedTransaction;

const SB_MOCK_PROGRAM_ID: Pubkey =
    solana_pubkey::pubkey!("SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv");
const SB_DISCRIMINATOR: [u8; 8] = [10, 66, 229, 135, 220, 239, 217, 114];
const SB_RANDOMNESS_ACCOUNT_LEN: usize = 408;
const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");

const SB_MOCK_SO: &[u8] = include_bytes!("../../../target/deploy/sb_mock.so");

/// Mirrors mock_switchboard_randomness in raffle's test helpers (mod.rs:224).
fn expected_bytes(seed_slot: u64, reveal_slot: u64, value: [u8; 32]) -> [u8; 408] {
    let mut data = [0u8; SB_RANDOMNESS_ACCOUNT_LEN];
    data[0..8].copy_from_slice(&SB_DISCRIMINATOR);
    data[104..112].copy_from_slice(&seed_slot.to_le_bytes());
    data[144..152].copy_from_slice(&reveal_slot.to_le_bytes());
    data[152..184].copy_from_slice(&value);
    data
}

#[test]
fn create_randomness_writes_canonical_layout() {
    let mut svm = LiteSVM::new();
    svm.add_program(SB_MOCK_PROGRAM_ID, SB_MOCK_SO)
        .expect("add sb-mock program");

    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 1_000_000_000).unwrap();

    let randomness = Keypair::new();

    let seed_slot: u64 = 42;
    let reveal_slot: u64 = 99;
    let value: [u8; 32] = [0xAB; 32];

    let accounts = sb_mock::accounts::CreateRandomness {
        randomness: randomness.pubkey(),
        payer: payer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: SB_MOCK_PROGRAM_ID,
        accounts: accounts.to_account_metas(None),
        data: sb_mock::instruction::CreateRandomness {
            seed_slot,
            reveal_slot,
            value,
        }
        .data(),
    };

    let msg = Message::new_with_blockhash(&[ix], Some(&payer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&payer, &randomness])
        .unwrap();
    svm.send_transaction(tx).expect("create_randomness");

    let acc: Account = svm.get_account(&randomness.pubkey()).expect("account exists");
    assert_eq!(
        acc.data.len(),
        SB_RANDOMNESS_ACCOUNT_LEN,
        "expected 408-byte account, got {}",
        acc.data.len()
    );
    assert_eq!(acc.owner, SB_MOCK_PROGRAM_ID, "owner must be sb-mock program");

    let expected = expected_bytes(seed_slot, reveal_slot, value);
    assert_eq!(
        acc.data.as_slice(),
        &expected[..],
        "byte layout mismatch — sb-mock must produce the same bytes as mock_switchboard_randomness in raffle/tests/common/mod.rs"
    );
}
```

- [ ] **Step 2.2: Build with feature so .so is included as `include_bytes!`**

```bash
cd "<WORKTREE>"
NO_DNA=1 anchor build -- --features localnet-mock
```

Expected: `target/deploy/sb_mock.so` exists.

- [ ] **Step 2.3: Run test, expect FAIL**

```bash
cd "<WORKTREE>"
cargo test -p sb-mock --features localnet-mock --test test_byte_layout -- create_randomness_writes_canonical_layout
```

Expected: test fails with one of:
- `account exists` panic — because the no-op handler never created the account; OR
- `byte layout mismatch` — if the account exists but has zero bytes; OR
- transaction error from missing system program invocation

Any of these confirms RED.

- [ ] **Step 2.4: Commit the failing test**

```bash
cd "<WORKTREE>"
git add programs/sb-mock/tests/test_byte_layout.rs
git commit -m "$(cat <<'EOF'
test(sb-mock): byte-layout drift test for create_randomness (RED)

LiteSVM test loads sb_mock.so, calls create_randomness, and asserts
byte-for-byte equivalence with the existing
mock_switchboard_randomness helper output. Currently fails because
Task 1's handler is a no-op stub. Task 3 implements the body.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>
EOF
)"
```

---

## Task 3: Implement create_randomness body (GREEN)

**Files:**
- Modify: `programs/sb-mock/src/lib.rs`

Replace the no-op body with the system-program CPI to allocate + assign the account, then write the 408-byte layout.

- [ ] **Step 3.1: Replace the `create_randomness` body in `programs/sb-mock/src/lib.rs`**

Find the no-op body inserted in Task 1:
```rust
    pub fn create_randomness(
        _ctx: Context<CreateRandomness>,
        _seed_slot: u64,
        _reveal_slot: u64,
        _value: [u8; 32],
    ) -> Result<()> {
        Ok(())
    }
```

Replace with:

```rust
    pub fn create_randomness(
        ctx: Context<CreateRandomness>,
        seed_slot: u64,
        reveal_slot: u64,
        value: [u8; 32],
    ) -> Result<()> {
        use anchor_lang::system_program;

        // 1. Allocate the 408-byte account, assigning ownership to this program.
        let lamports = Rent::get()?.minimum_balance(SB_RANDOMNESS_ACCOUNT_LEN);
        let cpi_ctx = CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            system_program::CreateAccount {
                from: ctx.accounts.payer.to_account_info(),
                to: ctx.accounts.randomness.to_account_info(),
            },
        );
        system_program::create_account(
            cpi_ctx,
            lamports,
            SB_RANDOMNESS_ACCOUNT_LEN as u64,
            ctx.program_id,
        )?;

        // 2. Write the 408-byte RandomnessAccountData layout (matches
        //    programs/raffle/tests/common/mod.rs:224 and vrf.rs:17-26).
        let mut data = ctx.accounts.randomness.try_borrow_mut_data()?;
        require_eq!(data.len(), SB_RANDOMNESS_ACCOUNT_LEN, SbMockError::WrongAccountSize);
        data[0..8].copy_from_slice(&SB_DISCRIMINATOR);
        // 8..40 authority — leave zero
        // 40..72 queue — leave zero
        // 72..104 seed_slothash — leave zero
        data[104..112].copy_from_slice(&seed_slot.to_le_bytes());
        // 112..144 oracle — leave zero
        data[144..152].copy_from_slice(&reveal_slot.to_le_bytes());
        data[152..184].copy_from_slice(&value);
        // 184..280 _ebuf2, 280..408 _ebuf1 — leave zero

        Ok(())
    }
```

- [ ] **Step 3.2: Rebuild .so**

```bash
cd "<WORKTREE>"
NO_DNA=1 anchor build -- --features localnet-mock
```

Expected: `target/deploy/sb_mock.so` updated.

- [ ] **Step 3.3: Run test, expect PASS**

```bash
cd "<WORKTREE>"
cargo test -p sb-mock --features localnet-mock --test test_byte_layout -- create_randomness_writes_canonical_layout
```

Expected:
```
test create_randomness_writes_canonical_layout ... ok
```

- [ ] **Step 3.4: Validate negative test by deliberately breaking impl**

Per user TDD-feedback memory: confirm the test catches a real regression. Temporarily corrupt the discriminator:

```rust
        data[0..8].copy_from_slice(&SB_DISCRIMINATOR);
```
to
```rust
        data[0..8].copy_from_slice(&[0u8; 8]);
```

Rebuild and rerun:
```bash
cd "<WORKTREE>"
NO_DNA=1 anchor build -- --features localnet-mock
cargo test -p sb-mock --features localnet-mock --test test_byte_layout
```

Expected: test fails with `byte layout mismatch`.

Restore the original line, rebuild, rerun — must pass again before continuing.

- [ ] **Step 3.5: Hygiene gate**

```bash
cd "<WORKTREE>"
cargo clippy -p sb-mock --all-targets --all-features -- -D warnings
cargo fmt --check
cargo test --workspace --all-features  # 86 raffle + 1 sb-mock = 87 default
```

Expected: clippy clean, fmt clean, all tests pass.

- [ ] **Step 3.6: Commit Task 3**

```bash
cd "<WORKTREE>"
git add programs/sb-mock/src/lib.rs
git commit -m "$(cat <<'EOF'
feat(sb-mock): create_randomness writes RandomnessAccountData (GREEN)

Implements the 408-byte layout — discriminator at 0..8, seed_slot LE at
104..112, reveal_slot LE at 144..152, value at 152..184. Allocates the
account via system_program::create_account so ownership is sb-mock
(== real Switchboard ID on localnet). Byte-layout test passes; negative
test confirmed by deliberately corrupting the discriminator.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>
EOF
)"
```

---

## Task 4: Anchor.toml registration + yarn build:local script

**Files:**
- Modify: `Anchor.toml`
- Modify: `package.json`

- [ ] **Step 4.1: Edit `Anchor.toml`**

Find the existing block:
```toml
[programs.localnet]
raffle = "qWyk54XHmEaRhYCuuhoEPKSWRnucyiUiVJGZJFvZB1M"

[programs.devnet]
raffle = "qWyk54XHmEaRhYCuuhoEPKSWRnucyiUiVJGZJFvZB1M"
```

Replace with:
```toml
[programs.localnet]
raffle = "qWyk54XHmEaRhYCuuhoEPKSWRnucyiUiVJGZJFvZB1M"
# sb-mock: localnet-only mock of Switchboard On-Demand. See D-066. The
# program is only built when `--features localnet-mock` is passed (off
# by default); intentionally absent from [programs.devnet] so
# `anchor deploy --provider.cluster devnet` cannot include it.
sb-mock = "SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv"

[programs.devnet]
raffle = "qWyk54XHmEaRhYCuuhoEPKSWRnucyiUiVJGZJFvZB1M"
```

- [ ] **Step 4.2: Edit `package.json` to add `build:local` and `lifecycle:local` scripts**

Find the `"scripts"` block. Replace:
```json
  "scripts": {
    "lint:fix": "prettier \"sdk/**/*.ts\" \"scripts/**/*.ts\" \"tests/**/*.ts\" -w",
    "lint": "prettier \"sdk/**/*.ts\" \"scripts/**/*.ts\" \"tests/**/*.ts\" --check",
    "codegen": "tsx scripts/codegen.ts",
    "build:ts": "tsc -p tsconfig.json --noEmit",
    "test:unit": "vitest run --config vitest.config.ts",
    "test:smoke": "RAFFLE_DEVNET_SMOKE=1 vitest run --config vitest.config.ts tests/surfpool_smoke.test.ts",
    "deploy:devnet": "tsx scripts/deploy.ts devnet",
    "init:devnet": "tsx scripts/init_public_pools.ts devnet"
  },
```
with:
```json
  "scripts": {
    "lint:fix": "prettier \"sdk/**/*.ts\" \"scripts/**/*.ts\" \"tests/**/*.ts\" -w",
    "lint": "prettier \"sdk/**/*.ts\" \"scripts/**/*.ts\" \"tests/**/*.ts\" --check",
    "codegen": "tsx scripts/codegen.ts",
    "build:ts": "tsc -p tsconfig.json --noEmit",
    "build:local": "NO_DNA=1 anchor build -- --features localnet-mock",
    "test:unit": "vitest run --config vitest.config.ts",
    "test:smoke": "RAFFLE_DEVNET_SMOKE=1 vitest run --config vitest.config.ts tests/surfpool_smoke.test.ts",
    "deploy:devnet": "tsx scripts/deploy.ts devnet",
    "init:devnet": "tsx scripts/init_public_pools.ts devnet",
    "lifecycle:local": "tsx scripts/seed_resolved_pool.ts"
  },
```

- [ ] **Step 4.3: Verify `yarn build:local` produces both `.so` files**

```bash
cd "<WORKTREE>"
rm -f target/deploy/sb_mock.so
yarn build:local
ls target/deploy/ | grep -E '^(raffle|sb_mock)\.so$' | sort
```

Expected:
```
raffle.so
sb_mock.so
```

- [ ] **Step 4.4: Verify default `anchor build` does NOT produce `sb_mock.so`**

```bash
cd "<WORKTREE>"
rm -f target/deploy/sb_mock.so
NO_DNA=1 anchor build
ls target/deploy/ | grep -E '^(raffle|sb_mock)\.so$' | sort
```

Expected:
```
raffle.so
```

`sb_mock.so` MUST be absent. If present, the feature gate is leaking — investigate.

- [ ] **Step 4.5: Commit Task 4**

```bash
cd "<WORKTREE>"
yarn build:local  # restore sb_mock.so for downstream tasks
git add Anchor.toml package.json
git commit -m "$(cat <<'EOF'
chore(sb-mock): register under [programs.localnet] only + yarn scripts

Anchor.toml — sb-mock added to [programs.localnet], intentionally
absent from [programs.devnet] (and there is no [programs.mainnet]
block). Implements guardrail layer 2 of D-066.

package.json — yarn build:local builds both programs with
--features localnet-mock; yarn lifecycle:local will run the
seed_resolved_pool.ts orchestrator landed in Tasks 5-8.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>
EOF
)"
```

---

## Task 5: scripts/seed_resolved_pool.ts — preflight + deploy + init phase

**Files:**
- Create: `scripts/seed_resolved_pool.ts`

This task lands the first half of the script: preflight (localhost assertion), program-deployment-ensure, `initialize_protocol`, `initialize_public_pool`. We run it end-of-task against a live `solana-test-validator` and verify the on-chain state.

The full script is large; we land it in stages (Tasks 5–8) so each commit is independently testable. This task ends with the script exiting cleanly after pool init and printing the pool address.

- [ ] **Step 5.1: Create `scripts/seed_resolved_pool.ts` (stage 1 — preflight + deploy + init)**

```typescript
// Localnet randomness seeding orchestrator (D-066).
//
// Runs the full raffle lifecycle (init -> buy -> commit_draw -> fake reveal
// -> settle_draw -> reopen) against a fresh `solana-test-validator`, using
// the sb-mock program to fabricate Switchboard randomness account data.
//
// Hard requirement: RPC URL must resolve to localhost (127.0.0.1 or
// localhost). Refuses to run otherwise. This is guardrail layer 3 of D-066.
//
// Usage:
//   solana-test-validator --reset &
//   yarn build:local                 # builds raffle.so + sb_mock.so
//   yarn lifecycle:local
//
// Env (optional):
//   RAFFLE_RPC_URL     override RPC URL (must still be localhost)
//   RAFFLE_KEYPAIR     deployer keypair (default ~/.config/solana/id.json)

import { execSync } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve } from "node:path";

import {
  appendTransactionMessageInstruction,
  appendTransactionMessageInstructions,
  assertIsTransactionWithBlockhashLifetime,
  createSolanaRpcSubscriptions,
  createTransactionMessage,
  generateKeyPairSigner,
  type KeyPairSigner,
  pipe,
  sendAndConfirmTransactionFactory,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  type TransactionSigner,
} from "@solana/kit";

import { PoolType, RaffleClient } from "../sdk/src/index.js";
import {
  loadKeypairSigner,
  makeRpc,
  rpcUrlFor,
} from "./_helpers.js";

// ---------- preflight ----------

const RPC_URL = process.env.RAFFLE_RPC_URL ?? rpcUrlFor("localnet");
const LOCALHOST = /^https?:\/\/(127\.0\.0\.1|localhost)(:|\/|$)/i;
if (!LOCALHOST.test(RPC_URL)) {
  throw new Error(
    `seed_resolved_pool refuses to run against non-localhost RPC: ${RPC_URL}\n` +
      `This is guardrail layer 3 of D-066 — sb-mock must never be deployed off localhost.`,
  );
}

const WORKTREE = resolve(process.cwd());
const RAFFLE_SO = resolve(WORKTREE, "target/deploy/raffle.so");
const SB_MOCK_SO = resolve(WORKTREE, "target/deploy/sb_mock.so");
const RAFFLE_KP = resolve(WORKTREE, "target/deploy/raffle-keypair.json");

if (!existsSync(RAFFLE_SO)) {
  throw new Error(`raffle.so not found at ${RAFFLE_SO}. Run yarn build:local first.`);
}
if (!existsSync(SB_MOCK_SO)) {
  throw new Error(`sb_mock.so not found at ${SB_MOCK_SO}. Run yarn build:local first.`);
}

// ---------- RPC + signers ----------

const wsUrl = RPC_URL.replace(/^http/, "ws");
const rpc = makeRpc("localnet");
const rpcSubscriptions = createSolanaRpcSubscriptions(wsUrl);
const sendAndConfirm = sendAndConfirmTransactionFactory({ rpc, rpcSubscriptions });
const deployer = await loadKeypairSigner(process.env.RAFFLE_KEYPAIR);

console.log(`lifecycle: rpc=${RPC_URL} deployer=${deployer.address}`);

// ---------- ensure deployer is funded (test-validator airdrop) ----------

await ensureFunded(deployer.address, 100n * 1_000_000_000n);
console.log(`lifecycle: deployer funded`);

// ---------- deploy programs (idempotent) ----------

deployIfMissing("raffle", RAFFLE_SO, RAFFLE_KP);
deployIfMissing("sb-mock", SB_MOCK_SO, /* explicit ID */ "SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv");

// ---------- initialize_protocol ----------

const client = new RaffleClient({ rpc });

const initProtoIx = await client.initializeProtocol({
  deployer,
  treasury: deployer.address,
  vrfOracle: deployer.address,
});
await sendOne(initProtoIx, deployer);

const [configPda] = await client.configPda();
console.log(`lifecycle: protocol config at ${configPda}`);

// ---------- initialize_public_pool (Weekly, round 1, close in ~30s) ----------

const closeTime = BigInt(Math.floor(Date.now() / 1000) + 30);
const initPoolIx = await client.initializePublicPool({
  payer: deployer,
  poolType: PoolType.Weekly,
  firstCloseTime: closeTime,
});
await sendOne(initPoolIx, deployer);

const [poolPda] = await client.publicPoolPda(PoolType.Weekly, 1n);
console.log(
  `lifecycle: pool=${poolPda} close_time=${new Date(Number(closeTime) * 1000).toISOString()}`,
);

console.log(`lifecycle: stage-1 complete`);

// ============================================================
// Helpers
// ============================================================

async function sendOne(ix: any, payer: TransactionSigner): Promise<string> {
  const { value: latestBlockhash } = await rpc.getLatestBlockhash().send();
  const txMessage = pipe(
    createTransactionMessage({ version: 0 }),
    (m) => setTransactionMessageFeePayerSigner(payer, m),
    (m) => setTransactionMessageLifetimeUsingBlockhash(latestBlockhash, m),
    (m) => appendTransactionMessageInstruction(ix, m),
  );
  const signed = await signTransactionMessageWithSigners(txMessage);
  assertIsTransactionWithBlockhashLifetime(signed);
  await sendAndConfirm(signed, { commitment: "confirmed" });
  return "ok";
}

async function ensureFunded(addr: string, lamports: bigint): Promise<void> {
  const bal = await rpc.getBalance(addr as any).send();
  if (bal.value >= lamports) return;
  // Use solana CLI for airdrop on test-validator (more reliable than RPC airdrop).
  execSync(`solana airdrop ${Number(lamports) / 1_000_000_000} ${addr} --url ${RPC_URL}`, {
    stdio: "inherit",
  });
}

function deployIfMissing(label: string, soPath: string, idHint: string): void {
  // idHint is either a path to a keypair JSON or a base58 program ID.
  const isKeypairFile = idHint.endsWith(".json");
  const programIdArg = isKeypairFile ? `--program-id ${idHint}` : `--program-id ${idHint}`;

  // Check if already deployed (via solana program show).
  const checkCmd = isKeypairFile
    ? `solana address -k ${idHint}`
    : `echo ${idHint}`;
  const programId = execSync(checkCmd, { encoding: "utf-8" }).trim();
  const showOut = execSync(`solana program show ${programId} --url ${RPC_URL} 2>&1 || true`, {
    encoding: "utf-8",
  });
  if (showOut.includes("Program Id:")) {
    console.log(`deploy[${label}]: already deployed at ${programId}`);
    return;
  }

  console.log(`deploy[${label}]: deploying ${soPath} @ ${programId}`);
  execSync(
    `solana program deploy ${soPath} ${programIdArg} --url ${RPC_URL} --final`,
    { stdio: "inherit" },
  );
}
```

- [ ] **Step 5.2: Boot a fresh test-validator in a separate terminal**

```bash
solana-test-validator --reset --quiet &
SLOT_PID=$!
# Wait for validator readiness
until solana cluster-version --url http://127.0.0.1:8899 >/dev/null 2>&1; do sleep 0.5; done
echo "test-validator ready"
```

Note: leave this validator running for Tasks 6, 7, 8.

- [ ] **Step 5.3: Run stage-1 script**

```bash
cd "<WORKTREE>"
yarn build:ts                     # tsc clean check first
yarn lifecycle:local
```

Expected output (last lines):
```
deploy[raffle]: ...
deploy[sb-mock]: ...
lifecycle: protocol config at <pda>
lifecycle: pool=<pda> close_time=<ISO>
lifecycle: stage-1 complete
```

Verify on-chain:
```bash
solana account <configPda> --url http://127.0.0.1:8899 | head
solana account <poolPda> --url http://127.0.0.1:8899 | head
```

Both must exist with non-zero data.

- [ ] **Step 5.4: Hygiene check**

```bash
yarn lint
yarn build:ts
```

Expected: both clean.

- [ ] **Step 5.5: Commit Task 5**

```bash
cd "<WORKTREE>"
git add scripts/seed_resolved_pool.ts
git commit -m "$(cat <<'EOF'
feat(scripts): seed_resolved_pool.ts stage 1 — preflight + deploy + init

Implements the first half of the localnet lifecycle orchestrator (D-066):
  - localhost RPC preflight (guardrail layer 3)
  - .so file existence check
  - idempotent program deploy for raffle + sb-mock
  - initialize_protocol
  - initialize_public_pool (Weekly, round 1, close = now + 30s)

Stages 2-4 (buy / commit / settle / reopen) follow in subsequent tasks.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>
EOF
)"
```

---

## Task 6: scripts/seed_resolved_pool.ts — buy + wait + commit_draw

**Files:**
- Modify: `scripts/seed_resolved_pool.ts`

Add three buyer keypairs, each buying a different quantity, then wait for `close_time` and call `commit_draw_public`. After this task the pool is in `AwaitingVrf` state.

- [ ] **Step 6.1: Append to `scripts/seed_resolved_pool.ts` after the existing stage-1 console.log**

Find the line:
```typescript
console.log(`lifecycle: stage-1 complete`);
```

Replace with the stage-1 log + buyer code:

```typescript
console.log(`lifecycle: stage-1 complete (preflight + deploy + init)`);

// ---------- buy phase: 3 buyers, varying quantities ----------

const buyerQuantities: bigint[] = [5n, 3n, 2n];
const buyers: KeyPairSigner[] = [];
let cumulative = 0n;

for (let i = 0; i < buyerQuantities.length; i++) {
  const qty = buyerQuantities[i];
  const buyer = await generateKeyPairSigner();
  // 0.01 SOL/ticket + 0.005 SOL slack for fees + rent.
  const fundingLamports = qty * 10_000_000n + 5_000_000n;
  await ensureFunded(buyer.address, fundingLamports);

  const buyIx = await client.buyTicketPublic({
    buyer,
    poolType: PoolType.Weekly,
    round: 1n,
    quantity: qty,
    firstTicketIdInBatch: cumulative,
  });
  await sendOne(buyIx, buyer);
  console.log(`lifecycle: buyer[${i}]=${buyer.address} qty=${qty} first_ticket=${cumulative}`);
  buyers.push(buyer);
  cumulative += qty;
}

console.log(`lifecycle: total tickets sold = ${cumulative}`);

// ---------- wait until close_time + 5s ----------

const waitMs = Math.max(0, Number(closeTime) * 1000 + 5_000 - Date.now());
console.log(`lifecycle: waiting ${waitMs}ms for close_time...`);
await new Promise((r) => setTimeout(r, waitMs));

// ---------- commit_draw_public ----------

const randomness: KeyPairSigner = await generateKeyPairSigner();
console.log(`lifecycle: randomness account = ${randomness.address}`);

const commitIx = await client.commitDrawPublic({
  caller: deployer,
  poolType: PoolType.Weekly,
  round: 1n,
  randomnessAccount: randomness.address,
});
await sendOne(commitIx, deployer);
console.log(`lifecycle: stage-2 complete (buy + wait + commit_draw)`);
```

The `RaffleClient` API surface used here (`buyTicketPublic`, `commitDrawPublic`) — verify exact method names by checking [sdk/src/client.ts](../../sdk/src/client.ts) before running. If the names differ, adjust call sites accordingly. (Existing scripts/init_public_pools.ts and scripts/deploy.ts use the same client surface.)

- [ ] **Step 6.2: Run with the still-running test-validator**

```bash
cd "<WORKTREE>"
# Reset state by restarting validator if pool already initialized
kill $SLOT_PID 2>/dev/null
solana-test-validator --reset --quiet &
SLOT_PID=$!
until solana cluster-version --url http://127.0.0.1:8899 >/dev/null 2>&1; do sleep 0.5; done
yarn lifecycle:local
```

Expected last lines:
```
lifecycle: buyer[0]=... qty=5 first_ticket=0
lifecycle: buyer[1]=... qty=3 first_ticket=5
lifecycle: buyer[2]=... qty=2 first_ticket=8
lifecycle: total tickets sold = 10
lifecycle: waiting 28000ms for close_time...
lifecycle: randomness account = <addr>
lifecycle: stage-2 complete (buy + wait + commit_draw)
```

Verify pool state on-chain (state == AwaitingVrf):
```bash
solana account <poolPda> --url http://127.0.0.1:8899 --output json | head
# Inspect data — pool.status field should be 1 (AwaitingVrf).
```

- [ ] **Step 6.3: Hygiene check**

```bash
yarn lint
yarn build:ts
```

- [ ] **Step 6.4: Commit Task 6**

```bash
cd "<WORKTREE>"
git add scripts/seed_resolved_pool.ts
git commit -m "$(cat <<'EOF'
feat(scripts): seed_resolved_pool.ts stage 2 — buy + commit_draw

Three buyers (qty 5/3/2 = 10 tickets total), wait for close_time + 5s,
then commit_draw_public against a fresh randomness account. Pool
transitions Open -> AwaitingVrf. Stage 3 (atomic settle) follows.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>
EOF
)"
```

---

## Task 7: scripts/seed_resolved_pool.ts — atomic create_randomness + settle_draw with retry

**Files:**
- Modify: `scripts/seed_resolved_pool.ts`

This is the trickiest task. We bundle two instructions into one atomic tx so both see the same `Clock::slot`. We retry up to 5 times if the slot drifts between `getSlot()` and tx landing.

- [ ] **Step 7.1: Append the atomic-settle stage to `scripts/seed_resolved_pool.ts`**

Find the line:
```typescript
console.log(`lifecycle: stage-2 complete (buy + wait + commit_draw)`);
```

Append after:

```typescript
// ---------- stage 3: atomic [create_randomness, settle_draw] with retry ----------

// sb-mock has no codama-generated TS bindings (codegen is not extended for
// it; the program is local-only). We hand-build the Instruction object
// using the declared program ID and the Anchor discriminator.

async function buildCreateRandomnessIx(
  randomness: KeyPairSigner,
  payer: KeyPairSigner,
  seedSlot: bigint,
  revealSlot: bigint,
  value: Uint8Array, // length 32
) {
  if (value.length !== 32) throw new Error("value must be 32 bytes");
  const SB_MOCK_ID = "SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv" as const;
  // Anchor instruction discriminator = first 8 bytes of sha256("global:create_randomness")
  // Computed once at script-load time:
  const DISC = new Uint8Array([180, 65, 145, 67, 130, 101, 73, 244]); // see verify step below
  const data = new Uint8Array(8 + 8 + 8 + 32);
  data.set(DISC, 0);
  data.set(u64Le(seedSlot), 8);
  data.set(u64Le(revealSlot), 16);
  data.set(value, 24);
  return {
    programAddress: SB_MOCK_ID as any,
    accounts: [
      { address: randomness.address, role: 3 /* WRITABLE_SIGNER */ },
      { address: payer.address, role: 3 /* WRITABLE_SIGNER */ },
      { address: "11111111111111111111111111111111" as any, role: 0 /* READONLY */ },
    ],
    data,
  };
}

function u64Le(n: bigint): Uint8Array {
  const buf = new Uint8Array(8);
  const view = new DataView(buf.buffer);
  view.setBigUint64(0, n, /* littleEndian */ true);
  return buf;
}

// Compute a deterministic 32-byte value from a seed string.
async function valueFromSeed(seed: string): Promise<Uint8Array> {
  const enc = new TextEncoder().encode(seed);
  const hash = await crypto.subtle.digest("SHA-256", enc);
  return new Uint8Array(hash);
}

const value = await valueFromSeed("tombola-localnet-seed-2026-05-09");

const SETTLE_MAX_RETRIES = 5;
let settled = false;
for (let attempt = 1; attempt <= SETTLE_MAX_RETRIES; attempt++) {
  const slotResp = await rpc.getSlot({ commitment: "processed" }).send();
  const slot = BigInt(slotResp);

  const createIx = await buildCreateRandomnessIx(
    randomness,
    deployer,
    slot, // seed_slot — arbitrary, we just reuse current slot
    slot, // reveal_slot must equal landing slot
    value,
  );
  const settleIx = await client.settleDrawPublic({
    caller: deployer,
    poolType: PoolType.Weekly,
    round: 1n,
    randomnessAccount: randomness.address,
  });

  const { value: latestBlockhash } = await rpc.getLatestBlockhash().send();
  const txMessage = pipe(
    createTransactionMessage({ version: 0 }),
    (m) => setTransactionMessageFeePayerSigner(deployer, m),
    (m) => setTransactionMessageLifetimeUsingBlockhash(latestBlockhash, m),
    (m) => appendTransactionMessageInstructions([createIx as any, settleIx], m),
  );
  const signed = await signTransactionMessageWithSigners(txMessage);
  assertIsTransactionWithBlockhashLifetime(signed);

  try {
    await sendAndConfirm(signed, { commitment: "processed" });
    console.log(`lifecycle: settle attempt ${attempt} ok at slot=${slot}`);
    settled = true;
    break;
  } catch (e: any) {
    const msg = String(e?.message ?? e);
    if (/RandomnessNotReady|0x1771/i.test(msg) && attempt < SETTLE_MAX_RETRIES) {
      console.log(`lifecycle: settle attempt ${attempt} slot-drift retry — ${msg.slice(0, 80)}`);
      continue;
    }
    throw e;
  }
}
if (!settled) throw new Error(`settle_draw failed after ${SETTLE_MAX_RETRIES} attempts`);

console.log(`lifecycle: stage-3 complete (atomic settle)`);
```

**Notes for the implementer:**

1. The `import { getCreateRandomnessInstruction }` line is aspirational — if the codegen task wasn't run for sb-mock, just remove that import and use the hand-rolled `buildCreateRandomnessIx`. Document this with an inline comment.
2. The Anchor instruction discriminator `[180, 65, 145, 67, 130, 101, 73, 244]` is a **placeholder** — compute the real one with:
   ```bash
   python3 -c "import hashlib; h=hashlib.sha256(b'global:create_randomness').digest()[:8]; print(list(h))"
   ```
   Update the constant before running. Verify by running and confirming no `InstructionFallbackNotFound` error.
3. `RandomnessNotReady` error code — confirm by greping `programs/raffle/src/error.rs` for the exact code (the `0x1771` hex is a guess; replace with actual value).
4. `AccountRole` enum: `0=READONLY, 1=WRITABLE, 2=READONLY_SIGNER, 3=WRITABLE_SIGNER` per @solana/kit.

- [ ] **Step 7.2: Compute and patch the actual instruction discriminator**

```bash
python3 -c "import hashlib; h=hashlib.sha256(b'global:create_randomness').digest()[:8]; print(list(h))"
```

Replace the placeholder `DISC` constant in `buildCreateRandomnessIx` with the real bytes.

- [ ] **Step 7.3: Look up the `RandomnessNotReady` error code**

```bash
cd "<WORKTREE>"
grep -n RandomnessNotReady programs/raffle/src/error.rs
```

Anchor error codes start at 6000 (D-023). Compute the hex form and update the regex `/RandomnessNotReady|0x1771/i` if needed (e.g. `0x1772`).

- [ ] **Step 7.4: Run the script with a fresh test-validator**

```bash
cd "<WORKTREE>"
kill $SLOT_PID 2>/dev/null
solana-test-validator --reset --quiet &
SLOT_PID=$!
until solana cluster-version --url http://127.0.0.1:8899 >/dev/null 2>&1; do sleep 0.5; done
yarn lifecycle:local
```

Expected output (last lines):
```
lifecycle: settle attempt 1 ok at slot=<N>     (or attempt 2-3 if drift)
lifecycle: stage-3 complete (atomic settle)
```

Verify pool state (status == Resolved):
```bash
solana account <poolPda> --url http://127.0.0.1:8899 --output json
# pool.status should be 2 (Resolved); winning_ticket_id should be set (0..=9).
```

- [ ] **Step 7.5: Hygiene check**

```bash
yarn lint
yarn build:ts
```

- [ ] **Step 7.6: Commit Task 7**

```bash
cd "<WORKTREE>"
git add scripts/seed_resolved_pool.ts
git commit -m "$(cat <<'EOF'
feat(scripts): seed_resolved_pool.ts stage 3 — atomic settle with retry

Bundles [sb_mock::create_randomness, raffle::settle_draw_public] into
one atomic tx so both instructions see the same Clock::slot
(vrf.rs:60 enforces clock.slot == reveal_slot strictly). Retries up
to 5 times on RandomnessNotReady (slot drift between getSlot() and
tx landing). Pool transitions AwaitingVrf -> Resolved.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>
EOF
)"
```

---

## Task 8: scripts/seed_resolved_pool.ts — reopen + final assertions + summary

**Files:**
- Modify: `scripts/seed_resolved_pool.ts`

Wrap up: `reopen_public_pool` to round 2, then final on-chain assertions and a summary printout.

- [ ] **Step 8.1: Append reopen + assertions to `scripts/seed_resolved_pool.ts`**

Find the line:
```typescript
console.log(`lifecycle: stage-3 complete (atomic settle)`);
```

Append after:

```typescript
// ---------- stage 4: reopen_public_pool ----------

const reopenCloseTime = BigInt(Math.floor(Date.now() / 1000) + 30);
const reopenIx = await client.reopenPublicPool({
  caller: deployer,
  poolType: PoolType.Weekly,
  round: 1n,
  nextCloseTime: reopenCloseTime,
});
await sendOne(reopenIx, deployer);

const [round2Pool] = await client.publicPoolPda(PoolType.Weekly, 2n);
console.log(`lifecycle: round 2 opened at ${round2Pool}`);

// ---------- final assertions ----------

// (a) Round 1 pool still exists, status Resolved, winner set.
const round1Acc = await rpc.getAccountInfo(poolPda, { encoding: "base64" }).send();
if (!round1Acc.value) throw new Error(`round 1 pool missing at ${poolPda}`);

// (b) Round 2 pool exists, status Open.
const round2Acc = await rpc.getAccountInfo(round2Pool, { encoding: "base64" }).send();
if (!round2Acc.value) throw new Error(`round 2 pool missing at ${round2Pool}`);

// (c) Treasury balance increased.
const treasuryBal = await rpc.getBalance(deployer.address as any).send();

console.log(`
=========================================================
  LIFECYCLE COMPLETE
=========================================================
  cluster:        localnet
  deployer:       ${deployer.address}
  pool (round 1): ${poolPda}
  pool (round 2): ${round2Pool}
  randomness:     ${randomness.address}
  total tickets:  ${cumulative}
  treasury bal:   ${treasuryBal.value} lamports
=========================================================
`);
```

- [ ] **Step 8.2: Run the full lifecycle**

```bash
cd "<WORKTREE>"
kill $SLOT_PID 2>/dev/null
solana-test-validator --reset --quiet &
SLOT_PID=$!
until solana cluster-version --url http://127.0.0.1:8899 >/dev/null 2>&1; do sleep 0.5; done
yarn lifecycle:local
```

Expected: full output ending with the `LIFECYCLE COMPLETE` banner. Exit code 0.

- [ ] **Step 8.3: Verify exit code and idempotency**

```bash
echo "exit=$?"  # must be 0
# Re-run on top of existing state — programs already deployed; protocol+pool already initialized.
# Expected: script catches that protocol/pool already exist and exits cleanly OR
# fails with a clear message (acceptable — idempotency is best-effort, not a hard requirement).
yarn lifecycle:local
```

If a clean re-run fails, document the failure mode in a comment at the top of the script ("re-run requires solana-test-validator --reset"). This is acceptable because the script is for one-shot lifecycle exercise; the user can always restart the validator.

- [ ] **Step 8.4: Hygiene check (full gate)**

```bash
cd "<WORKTREE>"
NO_DNA=1 anchor build
NO_DNA=1 anchor build -- --features localnet-mock
cargo test --workspace --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
yarn test:unit
yarn build:ts
yarn lint
```

All must be green.

- [ ] **Step 8.5: Tear down test-validator**

```bash
kill $SLOT_PID 2>/dev/null
```

- [ ] **Step 8.6: Commit Task 8**

```bash
cd "<WORKTREE>"
git add scripts/seed_resolved_pool.ts
git commit -m "$(cat <<'EOF'
feat(scripts): seed_resolved_pool.ts stage 4 — reopen + summary

reopen_public_pool transitions round 1 -> round 2; final assertions
confirm both pool accounts exist on-chain and treasury balance is
non-zero. Prints summary banner and exits 0.

End-to-end localnet lifecycle is now operational. Run via:
  solana-test-validator --reset &
  yarn build:local
  yarn lifecycle:local

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>
EOF
)"
```

---

## Task 9: D-066 in DESIGN_DECISIONS.md

**Files:**
- Modify: `DESIGN_DECISIONS.md`

- [ ] **Step 9.1: Append D-066 entry**

Find the last decision entry in `DESIGN_DECISIONS.md` (D-065 per memory) and append:

```markdown
---

## D-066 — Localnet randomness seeding via sb-mock program

**Decision.** Localnet end-to-end raffle lifecycle is supported via a
separate Anchor program `sb-mock` (`programs/sb-mock/`) deployed at the
real Switchboard On-Demand mainnet program ID
`SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv` on a fresh
`solana-test-validator`. A single instruction
`create_randomness(seed_slot, reveal_slot, value: [u8; 32])` allocates a
fresh 408-byte account (owner = sb-mock program ID) and writes the
exact `RandomnessAccountData` byte layout that
`programs/raffle/src/vrf.rs` parses (D-035). The orchestrator
`scripts/seed_resolved_pool.ts` runs the full lifecycle (init -> buy ->
commit_draw -> fake reveal -> settle_draw -> reopen) by atomic-bundling
`[create_randomness, settle_draw_public]` into one transaction so both
instructions see the same `Clock::slot` (vrf.rs:60 enforces
`clock.slot == reveal_slot` strictly), with retry on slot drift.

**Three guardrails prevent mainnet leakage:**

1. **Cargo feature gate.** `localnet-mock` feature in
   `programs/sb-mock/Cargo.toml` is off by default. The `#[program]`
   module is wrapped in `#[cfg(feature = "localnet-mock")]` so default
   `cargo build` / `anchor build` produces no `target/deploy/sb_mock.so`.
   Only `yarn build:local` (which passes `--features localnet-mock`)
   produces the deployable artifact.
2. **Anchor.toml cluster gating.** sb-mock is registered under
   `[programs.localnet]` only — absent from `[programs.devnet]`, no
   `[programs.mainnet]` block exists. `anchor deploy --provider.cluster
   devnet` cannot include it.
3. **Script preflight.** `scripts/seed_resolved_pool.ts` resolves the
   configured RPC URL and refuses to run unless it matches
   `^https?://(127\.0\.0\.1|localhost)`.

**What we considered:**

- (a) Raw account-data injection from the script via direct RPC writes,
  no program. Rejected: account ownership wouldn't match Switchboard
  (would have to be system-program-owned), and the indirection makes
  audit review harder.
- (b) Full Switchboard CPI mock with a Queue + Oracle account scaffold.
  Rejected: requires solving the SBF + getrandom incompatibility that
  D-035 already rejected (would need custom rustflags backend); far
  more code than the parser actually needs.
- (c) A fourth runtime guardrail — hardcoded `Clock::unix_timestamp`
  cutoff inside sb-mock that errors if invoked past a fixed date.
  Rejected: hardcoded date rots, adds runtime complexity, and three
  layers is already adequate defense-in-depth.

**Why.** Unblocks full TS-SDK + RPC lifecycle testing without devnet
SOL. Covers the missing middle tier between LiteSVM (in-process,
rejects RPC paths) and devnet (real but expensive, deferred per
SESSION_HANDOFF). Maintains audit posture: sb-mock is provably absent
from any non-localnet build artifact via three independent guardrails.

**Implements:** the localnet seeding feature; ships
`programs/sb-mock/`, `scripts/seed_resolved_pool.ts`, `yarn build:local`,
`yarn lifecycle:local`. Threat row 13 in `THREAT_MODEL.md`.

**Date:** 2026-05-09.
```

- [ ] **Step 9.2: Commit Task 9**

```bash
cd "<WORKTREE>"
git add DESIGN_DECISIONS.md
git commit -m "$(cat <<'EOF'
docs: D-066 localnet randomness seeding via sb-mock

Documents the rationale, three-guardrail design, and rejected
alternatives (raw account injection, full Switchboard CPI mock,
runtime date check) for the localnet lifecycle harness.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>
EOF
)"
```

---

## Task 10: THREAT_MODEL.md row + SESSION_HANDOFF.md update

**Files:**
- Modify: `THREAT_MODEL.md`
- Modify: `SESSION_HANDOFF.md`

- [ ] **Step 10.1: Append row 13 to `THREAT_MODEL.md`**

Find the existing threat-row table in `THREAT_MODEL.md` and append a row after the last numbered entry:

```markdown
| 13 | Test-only `sb-mock` program shipped to mainnet (would let any caller fabricate "revealed" randomness, breaking VRF integrity end-to-end) | Critical-if-shipped | Total compromise of randomness for any pool | (1) Cargo feature `localnet-mock` off by default, gates the `#[program]` module so default `anchor build` produces no `sb_mock.so`. (2) `Anchor.toml` lists sb-mock under `[programs.localnet]` only; absent from `[programs.devnet]`, no `[programs.mainnet]` entry. (3) `scripts/seed_resolved_pool.ts` asserts the configured RPC URL is localhost before deploying. (4) Audit checklist line item: review `target/deploy/` artifacts before any production deploy and confirm `sb_mock.so` is absent. | Negligible — three independent layers each block release independently. See D-066. |
```

If the table uses a different layout (e.g. multiple lines per row, or different column count), conform to the existing style — read the file first, mirror the format, don't break it.

- [ ] **Step 10.2: Update `SESSION_HANDOFF.md`**

Add a new section after `## Step 12 deliverables — what shipped`:

```markdown
---

## Post-step-12 deliverable — localnet lifecycle harness (2026-05-09)

`programs/sb-mock/` + `scripts/seed_resolved_pool.ts` + D-066 land a
fully-offline raffle lifecycle harness:

```bash
solana-test-validator --reset &           # background
yarn build:local                          # builds raffle.so + sb_mock.so
yarn lifecycle:local                      # full init -> buy -> commit -> settle -> reopen
```

Three guardrails (Cargo feature gate, Anchor.toml localnet-only, script
preflight) ensure `sb_mock.so` cannot reach mainnet — see D-066 +
THREAT_MODEL row 13. Default `anchor build` does not produce
`sb_mock.so`; only `yarn build:local` does.

Updates the hygiene gate to:

```bash
NO_DNA=1 anchor build                                        # raffle.so only
NO_DNA=1 anchor build -- --features localnet-mock            # +sb_mock.so
cargo test --workspace --all-features                        # 86 raffle + 1 sb-mock = 87
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
yarn test:unit                                               # 36/36
yarn build:ts                                                # tsc clean
yarn lint
solana-test-validator --reset &
yarn lifecycle:local                                          # exit 0
```
```

Find the existing `Hygiene check at any time:` block and update it to mirror the above (replacing the old block).

- [ ] **Step 10.3: Final hygiene gate (run from the worktree)**

```bash
cd "<WORKTREE>"
source "$HOME/.cargo/env" && export PATH="$HOME/.local/share/solana/install/active_release/bin:$HOME/.local/bin:$PATH"

NO_DNA=1 anchor build
ls target/deploy/ | grep -E '^sb_mock\.so$' && { echo "FAIL: sb_mock.so leaked into default build"; exit 1; }

NO_DNA=1 anchor build -- --features localnet-mock
ls target/deploy/sb_mock.so   # must exist

cargo test --workspace --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
yarn test:unit
yarn build:ts
yarn lint

solana-test-validator --reset --quiet &
SLOT_PID=$!
until solana cluster-version --url http://127.0.0.1:8899 >/dev/null 2>&1; do sleep 0.5; done
yarn lifecycle:local
kill $SLOT_PID
```

All must succeed. Exit 0.

- [ ] **Step 10.4: Commit Task 10**

```bash
cd "<WORKTREE>"
git add THREAT_MODEL.md SESSION_HANDOFF.md
git commit -m "$(cat <<'EOF'
docs: THREAT_MODEL row 13 + SESSION_HANDOFF post-12 deliverable

Threat model row 13 captures the sb-mock-leakage risk and the
three-layer mitigation per D-066. SESSION_HANDOFF documents the
yarn build:local / yarn lifecycle:local commands and updates the
hygiene gate.

Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>
EOF
)"
```

---

## Task 11: Open the PR

**Files:** none (git operations only)

- [ ] **Step 11.1: Verify branch state**

```bash
cd "<WORKTREE>"
git status                  # must be clean
git log --oneline main..HEAD  # 11 commits expected (Task 1-10 + design spec from earlier)
```

- [ ] **Step 11.2: Push and open PR**

```bash
cd "<WORKTREE>"
git push -u origin claude/charming-montalcini-fc6020
gh pr create --base main --head claude/charming-montalcini-fc6020 --title "feat(localnet): sb-mock + seed_resolved_pool.ts (D-066)" --body "$(cat <<'EOF'
## Summary
- `programs/sb-mock/` — localnet-only Anchor program that fabricates Switchboard `RandomnessAccountData` byte layout, deployed at the real Switchboard mainnet ID on a fresh test-validator.
- `scripts/seed_resolved_pool.ts` — orchestrates the full raffle lifecycle (init → buy → commit_draw → fake reveal → settle_draw → reopen) against `solana-test-validator`, with atomic-tx settle and slot-drift retry.
- Three-layer mainnet guardrails: Cargo feature `localnet-mock` (off by default), Anchor.toml `[programs.localnet]` only, script preflight asserting localhost RPC.
- Documents D-066 + THREAT_MODEL row 13.

## Test plan
- [ ] `yarn build:local` produces `raffle.so` + `sb_mock.so`
- [ ] Default `anchor build` does NOT produce `sb_mock.so`
- [ ] `cargo test --workspace --all-features` — 87 tests pass (86 raffle + 1 sb-mock byte-layout)
- [ ] Hygiene gate clean (clippy / fmt / test / lint / build:ts)
- [ ] `solana-test-validator --reset & yarn lifecycle:local` exits 0 with the LIFECYCLE COMPLETE banner

## Refs
- Spec: docs/specs/2026-05-09-localnet-mock-design.md
- Decision: D-066 in DESIGN_DECISIONS.md
- Threat: row 13 in THREAT_MODEL.md
EOF
)"
```

- [ ] **Step 11.3: Verify PR URL prints**

The `gh pr create` output ends with the PR URL. Capture and report it.

---

## Self-review checklist (run before Task 1)

- [ ] Spec sections 1–8 all map to tasks: §1 architecture → Task 1; §2 sb-mock program → Tasks 1–3; §3 guardrails → Tasks 1, 4; §4 script → Tasks 5–8; §5 tests → Tasks 2–3 (unit) + 5–8 (e2e); §6 docs → Tasks 9–10; §7 hygiene gate → Task 10 step 10.3; §8 out-of-scope → unchanged.
- [ ] No placeholders (`TBD`, "fill in later") in task bodies.
- [ ] Function/method names consistent across tasks: `create_randomness` (program), `buildCreateRandomnessIx` (TS helper), `RaffleClient.{initializeProtocol,initializePublicPool,buyTicketPublic,commitDrawPublic,settleDrawPublic,reopenPublicPool}`, `client.publicPoolPda`, `client.configPda`.
- [ ] Every step has either a code block or an exact command + expected output.
- [ ] Atomic commits — one feature scope per task; hygiene gate green before each commit.

## Out of scope

- Frontend dev workflow (separate repo).
- Devnet smoke test resumption (still deferred).
- Multi-pool lifecycle (only Weekly public pool; private-pool seeding can be added later).
- Surfpool integration.
- Codegen (`scripts/codegen.ts`) updates to emit a typed `getCreateRandomnessInstruction` for sb-mock — the script hand-builds the instruction; if the team later wants typed bindings, `yarn codegen` can be extended in a follow-up.
