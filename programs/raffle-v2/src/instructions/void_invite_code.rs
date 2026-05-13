//! Creator-only invite-code voiding for private pools.
//!
//! Mechanics (same single-use guarantee as redeem_invite_code):
//!   - Init the `RedeemedCode` PDA at the same seed `[REDEEM_SEED, pool, code_hash]`.
//!   - Set `redeemer = Pubkey::default()` as a sentinel meaning "voided, not claimed".
//!   - Anchor's `init` constraint rejects double-init; if the code was already
//!     redeemed (real wallet recorded) or already voided, this call fails on
//!     account-already-in-use.
//!
//! Permission model: only the pool creator may void. The pool's state must be
//! `Open` — voiding after a draw is started or settled is rejected because it
//! would no longer have any operational meaning.

use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::merkle;
use crate::state::{PoolState, PrivatePool, RedeemedCode};

#[derive(Accounts)]
#[instruction(code: Vec<u8>, _proof: Vec<[u8; 32]>)]
pub struct VoidInviteCode<'info> {
    #[account(
        seeds = [
            PRIVATE_POOL_SEED,
            pool.creator.as_ref(),
            &pool.pool_id.to_le_bytes(),
        ],
        bump = pool.bump,
    )]
    pub pool: Account<'info, PrivatePool>,

    /// Must be the pool creator (asserted in handler).
    #[account(mut)]
    pub creator: Signer<'info>,

    /// Same PDA seed as the redeem path. Anchor's `init` rejects collisions,
    /// which is our single-use guarantee.
    #[account(
        init,
        payer = creator,
        space = 8 + RedeemedCode::INIT_SPACE,
        seeds = [REDEEM_SEED, pool.key().as_ref(), &merkle::hash_leaf(&code)],
        bump,
    )]
    pub redemption_record: Account<'info, RedeemedCode>,

    pub system_program: Program<'info, System>,
}

pub fn handler(
    ctx: Context<VoidInviteCode>,
    code: Vec<u8>,
    proof: Vec<[u8; 32]>,
) -> Result<()> {
    // Caller must be the pool's creator.
    require_keys_eq!(
        ctx.accounts.creator.key(),
        ctx.accounts.pool.creator,
        ErrorCode::NotPoolCreator,
    );

    // Voiding is only meaningful while the pool is still Open.
    require!(
        ctx.accounts.pool.state == PoolState::Open,
        ErrorCode::PoolNotActiveForVoid,
    );

    // Merkle proof must reconstruct the pool's root — prevents voiding random
    // hashes that aren't actually part of the issued code set.
    let leaf = merkle::hash_leaf(&code);
    require!(
        merkle::verify_proof(leaf, &proof, ctx.accounts.pool.merkle_root),
        ErrorCode::InvalidMerkleProof,
    );

    // Init the RedeemedCode marker with the sentinel redeemer.
    let rec = &mut ctx.accounts.redemption_record;
    rec.pool = ctx.accounts.pool.key();
    rec.code_hash = leaf;
    rec.redeemer = Pubkey::default();
    rec.bump = ctx.bumps.redemption_record;

    Ok(())
}
