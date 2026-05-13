//! Permissionless private-pool retry. Mirrors `retry_draw_public` exactly
//! (same gates, same state transition, same `vrf_paid` preservation, same
//! `RETRY_TIMEOUT_SECS` of 1 hour).
//!
//! Motivation: without this instruction, a Switchboard stall beyond
//! `RETRY_TIMEOUT_SECS` permanently locks the pot in a `PrivatePool` PDA.
//! Private pools are one-shot (no `reopen` path), so the lock-out has no
//! out-of-band recovery. PROTOCOL_SPEC.md line 107 states "Funds remain
//! locked in the pool PDA, never lost" — leaving private pools without a
//! retry instruction violates that invariant.
//!
//! Permissionless on purpose: the creator may disappear; anyone with the tx
//! fee can unstick the pool after the timeout. The pot stays in the pool
//! PDA either way — the call only resets `state` to `Open` so a fresh
//! `commit_draw_private` can run.

use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{PoolState, PrivatePool};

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

    // Mirror of retry_draw_public: deliberately preserve `vrf_paid`. Any
    // refund already paid out from the prior commit was taken from the
    // pool's protocol-fee accrual; `commit_draw_private` caps the next
    // refund at `protocol_fee - vrf_paid` so accounting stays balanced.
    let pool = &mut ctx.accounts.pool;
    pool.state = PoolState::Open;
    pool.vrf_request = None;
    pool.commit_slot = 0;

    Ok(())
}
