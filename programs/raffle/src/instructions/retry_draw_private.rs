use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{PoolState, PrivatePool};

/// Mirror of `retry_draw_public` for private pools (HIGH-3 / D-068). Without
/// this, a private pool stuck in `AwaitingVrf` (Switchboard outage, bad
/// commit caller, oracle slashing) would have its pot permanently locked
/// because there's no way to reset the state machine. With it, after
/// `RETRY_TIMEOUT_SECS` (1h, D-033) past `pool.close_time`, anyone can call
/// retry to flip the pool back to `Open` so a fresh `commit_draw_private`
/// can run.
#[derive(Accounts)]
pub struct RetryDrawPrivate<'info> {
    #[account(
        mut,
        seeds = [PRIVATE_POOL_SEED, pool.creator.as_ref(), &pool.pool_id.to_le_bytes()],
        bump = pool.bump,
    )]
    pub pool: Account<'info, PrivatePool>,

    /// Permissionless. Caller pays only the tx fee.
    pub caller: Signer<'info>,
}

pub fn handler(ctx: Context<RetryDrawPrivate>) -> Result<()> {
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

    // Same accounting rules as retry_draw_public: keep `vrf_paid` (the prior
    // refund must not be double-credited; the next commit's refund cap is
    // `protocol_fee - vrf_paid`).
    let pool = &mut ctx.accounts.pool;
    pool.state = PoolState::Open;
    pool.vrf_request = None;
    pool.commit_slot = 0;

    Ok(())
}
