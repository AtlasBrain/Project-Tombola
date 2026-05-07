use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{PoolState, PublicPool};

#[derive(Accounts)]
#[instruction(pool_type: u8, round: u64)]
pub struct RetryDrawPublic<'info> {
    #[account(
        mut,
        seeds = [PUBLIC_POOL_SEED, &[pool_type], &round.to_le_bytes()],
        bump = pool.bump,
    )]
    pub pool: Account<'info, PublicPool>,

    /// Permissionless. Caller pays only the tx fee.
    pub caller: Signer<'info>,
}

pub fn handler(ctx: Context<RetryDrawPublic>, _pool_type: u8, _round: u64) -> Result<()> {
    let now = Clock::get()?.unix_timestamp;
    require!(
        ctx.accounts.pool.state == PoolState::AwaitingVrf,
        ErrorCode::PoolNotAwaitingVrf,
    );

    let timeout_at = ctx
        .accounts
        .pool
        .close_time
        .checked_add(RETRY_TIMEOUT_SECS)
        .ok_or(ErrorCode::Overflow)?;
    require!(now >= timeout_at, ErrorCode::RetryNotElapsed);

    // Reset bookkeeping for a fresh commit. We deliberately do NOT clear
    // `vrf_paid`: any refund already paid out from the prior commit was
    // taken from the pool's protocol-fee accrual and shouldn't be re-credited
    // — `commit_draw_public` accounts for this by capping the next refund
    // at `protocol_fee - vrf_paid`.
    let pool = &mut ctx.accounts.pool;
    pool.state = PoolState::Open;
    pool.vrf_request = None;
    pool.commit_slot = 0;

    Ok(())
}
