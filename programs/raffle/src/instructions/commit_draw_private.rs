use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{PoolState, PrivatePool};
use crate::vrf;

#[derive(Accounts)]
pub struct CommitDrawPrivate<'info> {
    #[account(
        mut,
        seeds = [PRIVATE_POOL_SEED, pool.creator.as_ref(), &pool.pool_id.to_le_bytes()],
        bump = pool.bump,
    )]
    pub pool: Account<'info, PrivatePool>,

    /// CHECK: Switchboard randomness account. Validated lazily at settle via
    /// the same raw-bytes parser as the public flow (D-035).
    pub randomness_account: UncheckedAccount<'info>,

    /// Permissionless. Refunded from `min(pool_fee, VRF_COST_LAMPORTS)` per
    /// D-030 / D-036. Same shortfall-absorption rules as public.
    #[account(mut)]
    pub caller: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<CommitDrawPrivate>) -> Result<()> {
    // Mirror of commit_draw_public::handler — same gates, same refund logic
    // (D-030 / D-036). The only difference is `pool` is `PrivatePool`.
    let now = Clock::get()?.unix_timestamp;
    let clock_slot = Clock::get()?.slot;

    require!(
        ctx.accounts.pool.state == PoolState::Open,
        ErrorCode::PoolNotOpen,
    );
    require!(
        now >= ctx.accounts.pool.close_time,
        ErrorCode::PoolNotClosed,
    );

    // D-066 (review-2026-05-08, HIGH-1): same check as commit_draw_public.
    // Especially important here: private pools have no retry path until
    // step-12's HIGH-3 fix lands, so a binding to a garbage randomness
    // account would lock the pot permanently. Validating up-front prevents
    // that DoS.
    if ctx.accounts.pool.total_tickets > 0 {
        vrf::validate_randomness_account(
            &ctx.accounts.randomness_account.to_account_info(),
        )?;
    }

    if ctx.accounts.pool.total_tickets == 0 {
        let pool = &mut ctx.accounts.pool;
        pool.state = PoolState::Resolved;
        pool.winner = None;
        pool.winning_ticket = None;
        pool.vrf_request = None;
        pool.commit_slot = clock_slot;
        pool.vrf_paid = 0;
        return Ok(());
    }

    let protocol_fee = ctx
        .accounts
        .pool
        .total_pot
        .checked_mul(PROTOCOL_FEE_BPS as u64)
        .ok_or(ErrorCode::Overflow)?
        .checked_div(BPS_DENOMINATOR)
        .ok_or(ErrorCode::Overflow)?;
    let remaining_fee = protocol_fee.saturating_sub(ctx.accounts.pool.vrf_paid);
    let refund = remaining_fee.min(VRF_COST_LAMPORTS);

    if refund > 0 {
        let pool_info = ctx.accounts.pool.to_account_info();
        let caller_info = ctx.accounts.caller.to_account_info();
        **pool_info.try_borrow_mut_lamports()? = pool_info
            .lamports()
            .checked_sub(refund)
            .ok_or(ErrorCode::Overflow)?;
        **caller_info.try_borrow_mut_lamports()? = caller_info
            .lamports()
            .checked_add(refund)
            .ok_or(ErrorCode::Overflow)?;
    }

    let pool = &mut ctx.accounts.pool;
    pool.state = PoolState::AwaitingVrf;
    pool.vrf_request = Some(ctx.accounts.randomness_account.key());
    pool.commit_slot = clock_slot;
    pool.vrf_paid = pool
        .vrf_paid
        .checked_add(refund)
        .ok_or(ErrorCode::Overflow)?;

    Ok(())
}
