use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{PoolState, PublicPool};
use crate::vrf;

#[derive(Accounts)]
#[instruction(pool_type: u8, round: u64)]
pub struct CommitDrawPublic<'info> {
    #[account(
        mut,
        seeds = [PUBLIC_POOL_SEED, &[pool_type], &round.to_le_bytes()],
        bump = pool.bump,
    )]
    pub pool: Account<'info, PublicPool>,

    /// The Switchboard On-Demand `RandomnessAccountData` PDA. We only store
    /// its key here — Switchboard's own `commitIx` (bundled by the client in
    /// the same tx) is what initialises the account's seed_slot. Validation
    /// of the account's data happens at settle time, not commit.
    /// CHECK: untyped because we don't depend on the `switchboard-on-demand`
    /// crate at runtime (D-035). We parse via raw bytes in `crate::vrf` at
    /// settle time.
    pub randomness_account: UncheckedAccount<'info>,

    /// Permissionless. The caller pays Switchboard's commit fee out-of-pocket
    /// in the bundled tx; this handler refunds them up to `VRF_COST_LAMPORTS`
    /// from the pool's accumulated protocol fee (D-030).
    #[account(mut)]
    pub caller: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<CommitDrawPublic>, _pool_type: u8, _round: u64) -> Result<()> {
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

    // D-066 (review-2026-05-08, HIGH-1): validate the randomness account is a
    // real Switchboard `RandomnessAccountData` BEFORE binding the pool to it.
    // Without this, a griefer could lock the pool in AwaitingVrf with a
    // garbage account; settle would reject at reveal time but the pool would
    // need `retry_draw_public` to recover. For zero-ticket short-circuit
    // (below) the account is unused, so we only validate when we actually
    // bind. Single read; the borrow is released before the bind.
    if ctx.accounts.pool.total_tickets > 0 {
        vrf::validate_randomness_account(
            &ctx.accounts.randomness_account.to_account_info(),
        )?;
    }

    // Spec line 105: "If a public pool has zero tickets at close, skip VRF,
    // no payout, just open next round." We mark the round Resolved and let
    // step 5's `reopen_public_pool` advance the counter.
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

    // D-030: refund caller from pool's accumulated protocol fee, capped at
    // VRF_COST_LAMPORTS. On retry we keep accumulated `vrf_paid` and cap the
    // new refund at `protocol_fee - vrf_paid` so total reimbursement never
    // exceeds the protocol's share of the pot — settle's
    // `treasury_share = protocol_fee - vrf_paid` stays non-negative.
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
        // Direct lamport adjustment is legal: pool is owned by raffle (we can
        // deduct from it without a system_program CPI), and caller is just
        // receiving (any account can be a recipient).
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
    // Accumulate, don't replace — retry-then-recommit must add to the prior
    // refund record so settle's accounting stays balanced.
    pool.vrf_paid = pool
        .vrf_paid
        .checked_add(refund)
        .ok_or(ErrorCode::Overflow)?;

    Ok(())
}
