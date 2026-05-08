use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{PoolState, PoolTypeCounter, PublicPool};

#[derive(Accounts)]
#[instruction(pool_type: u8)]
pub struct ReopenPublicPool<'info> {
    #[account(
        mut,
        seeds = [COUNTER_SEED, &[pool_type]],
        bump = counter.bump,
    )]
    pub counter: Account<'info, PoolTypeCounter>,

    /// The just-resolved round whose close_time + duration becomes the new
    /// round's close_time.
    #[account(
        seeds = [PUBLIC_POOL_SEED, &[pool_type], &counter.current_round.to_le_bytes()],
        bump = previous_pool.bump,
    )]
    pub previous_pool: Account<'info, PublicPool>,

    /// The new round's PDA. Round number = counter.current_round + 1 at
    /// instruction-entry time. We use `saturating_add` here (D-070 / MEDIUM-3)
    /// instead of `checked_add(...).expect("...")`: at u64::MAX, saturating
    /// keeps the same value which derives the SAME PDA as round N, so
    /// Anchor's `init` constraint correctly rejects with
    /// "account already in use" rather than the prior `expect` panicking
    /// with a generic program failure. The handler-body `checked_add(1)?`
    /// at line 68-73 still propagates `Overflow` as a typed error.
    #[account(
        init,
        payer = payer,
        space = 8 + PublicPool::INIT_SPACE,
        seeds = [
            PUBLIC_POOL_SEED,
            &[pool_type],
            &counter.current_round.saturating_add(1).to_le_bytes()
        ],
        bump,
    )]
    pub new_pool: Account<'info, PublicPool>,

    /// Permissionless. Pays rent for the new round PDA.
    #[account(mut)]
    pub payer: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<ReopenPublicPool>, pool_type: u8) -> Result<()> {
    require!(
        ctx.accounts.previous_pool.state == PoolState::Resolved,
        ErrorCode::PreviousRoundNotResolved,
    );

    let duration = match pool_type {
        POOL_TYPE_WEEKLY => DURATION_WEEKLY,
        POOL_TYPE_BIWEEKLY => DURATION_BIWEEKLY,
        POOL_TYPE_TRIWEEKLY => DURATION_TRIWEEKLY,
        POOL_TYPE_MONTHLY => DURATION_MONTHLY,
        _ => return Err(ErrorCode::InvalidPoolType.into()),
    };

    let now = Clock::get()?.unix_timestamp;
    // D-071 / MEDIUM-4: catch-up reopen. If the previous round closed long
    // ago (operator delay, paused frontend, etc.), `previous.close_time +
    // duration` could be in the past — the new round would auto-resolve
    // empty, requiring an immediate commit-then-reopen by hand. Snap forward
    // to `now + duration` when caught up, preserving the cadence going
    // forward.
    let cadence_close = ctx
        .accounts
        .previous_pool
        .close_time
        .checked_add(duration)
        .ok_or(ErrorCode::Overflow)?;
    let safety_close = now.checked_add(duration).ok_or(ErrorCode::Overflow)?;
    let new_close = cadence_close.max(safety_close);
    let new_round = ctx
        .accounts
        .counter
        .current_round
        .checked_add(1)
        .ok_or(ErrorCode::Overflow)?;

    let new_pool = &mut ctx.accounts.new_pool;
    new_pool.pool_type = pool_type;
    new_pool.round_number = new_round;
    new_pool.open_time = now;
    new_pool.close_time = new_close;
    new_pool.ticket_price = TICKET_PRICE_LAMPORTS;
    new_pool.total_tickets = 0;
    new_pool.total_pot = 0;
    new_pool.state = PoolState::Open;
    new_pool.winning_ticket = None;
    new_pool.winner = None;
    new_pool.vrf_request = None;
    new_pool.commit_slot = 0;
    new_pool.vrf_paid = 0;
    new_pool.bump = ctx.bumps.new_pool;

    let counter = &mut ctx.accounts.counter;
    counter.current_round = new_round;

    Ok(())
}
