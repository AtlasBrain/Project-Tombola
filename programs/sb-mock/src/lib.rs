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
    /// writes the post-reveal `RandomnessAccountData` layout.
    pub fn create_randomness(
        ctx: Context<CreateRandomness>,
        seed_slot: u64,
        reveal_slot: u64,
        value: [u8; 32],
    ) -> Result<()> {
        use anchor_lang::system_program;

        // 1. Allocate the 408-byte account, assigning ownership to this program.
        let lamports = Rent::get()?.minimum_balance(SB_RANDOMNESS_DATA_LEN);
        let cpi_ctx = CpiContext::new(
            ctx.accounts.system_program.key(),
            system_program::CreateAccount {
                from: ctx.accounts.payer.to_account_info(),
                to: ctx.accounts.randomness.to_account_info(),
            },
        );
        system_program::create_account(
            cpi_ctx,
            lamports,
            SB_RANDOMNESS_DATA_LEN as u64,
            ctx.program_id,
        )?;

        // 2. Write the 408-byte RandomnessAccountData layout (matches
        //    programs/raffle/tests/common/mod.rs:224 and vrf.rs:17-26).
        let mut data = ctx.accounts.randomness.try_borrow_mut_data()?;
        require_eq!(
            data.len(),
            SB_RANDOMNESS_DATA_LEN,
            SbMockError::WrongAccountSize
        );
        data[0..8].copy_from_slice(&SB_RANDOMNESS_DISCRIMINATOR);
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
