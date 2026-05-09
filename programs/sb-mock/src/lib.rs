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
// Anchor's #[program] macro expansion triggers this lint; suppress globally
// as raffle does (programs/raffle/src/lib.rs).
#![allow(clippy::diverging_sub_expression)]

use anchor_lang::prelude::*;

declare_id!("SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv");

/// Discriminator emitted at offset 0..8 of every Switchboard On-Demand
/// `RandomnessAccountData` account. Mirrors `programs/raffle/src/vrf.rs:32`.
pub const SB_RANDOMNESS_DISCRIMINATOR: [u8; 8] = [10, 66, 229, 135, 220, 239, 217, 114];

/// 408-byte total `RandomnessAccountData` size that `programs/raffle/src/vrf.rs`
/// parses. See vrf.rs:17-26 for the field layout. Mirrors vrf.rs:33.
pub const SB_RANDOMNESS_DATA_LEN: usize = 408;

#[cfg(feature = "localnet-mock")]
#[program]
pub mod sb_mock {
    use super::*;

    /// Allocates a fresh 408-byte account at `ctx.accounts.randomness` and
    /// writes the post-reveal `RandomnessAccountData` layout. Stub body for
    /// Task 1 — the real byte-layout write lands in Task 3.
    pub fn create_randomness(
        _ctx: Context<CreateRandomness>,
        seed_slot: u64,
        reveal_slot: u64,
        value: [u8; 32],
    ) -> Result<()> {
        // Stub body for Task 1/2 — Task 3 fills in the byte-layout write.
        // Suppress unused-variable warnings without changing the parameter
        // names (Anchor's #[program] macro mirrors the names into the
        // generated `instruction::CreateRandomness` struct fields).
        let _ = (seed_slot, reveal_slot, value);
        Ok(())
    }
}

#[cfg(feature = "localnet-mock")]
#[derive(Accounts)]
pub struct CreateRandomness<'info> {
    /// Fresh keypair-signed account; allocated within the handler via a
    /// `system_program::create_account` CPI (Anchor's `init` macro can't
    /// set a custom owner on non-PDA accounts). Must be a signer because
    /// system_program::create_account requires the new account to sign.
    /// CHECK: created and validated within the handler.
    #[account(mut, signer)]
    pub randomness: UncheckedAccount<'info>,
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
