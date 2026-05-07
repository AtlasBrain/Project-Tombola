use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::PrivatePool;

#[derive(Accounts)]
pub struct CloseEmptyPrivatePool<'info> {
    /// Anchor's `close = creator` constraint zeroes the account and refunds
    /// rent to the creator. Constraint also enforces `total_tickets == 0`.
    #[account(
        mut,
        close = creator,
        seeds = [PRIVATE_POOL_SEED, creator.key().as_ref(), &pool.pool_id.to_le_bytes()],
        bump = pool.bump,
        has_one = creator,
        constraint = pool.total_tickets == 0 @ ErrorCode::NonEmptyPool,
    )]
    pub pool: Account<'info, PrivatePool>,

    /// Only the original creator can claim the rent. `mut` so the system
    /// program can credit lamports back.
    #[account(mut)]
    pub creator: Signer<'info>,
}

pub fn handler(_ctx: Context<CloseEmptyPrivatePool>) -> Result<()> {
    // Stub — RED phase. Anchor's `close = creator` does the actual rent
    // refund + zero-out automatically; the handler body has no work.
    let _ = ErrorCode::NonEmptyPool;
    Ok(())
}
