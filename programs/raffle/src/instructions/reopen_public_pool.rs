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
    /// instruction-entry time.
    #[account(
        init,
        payer = payer,
        space = 8 + PublicPool::INIT_SPACE,
        seeds = [
            PUBLIC_POOL_SEED,
            &[pool_type],
            &counter.current_round.checked_add(1).expect("round overflow").to_le_bytes()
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
    let naive_new_close = ctx
        .accounts
        .previous_pool
        .close_time
        .checked_add(duration)
        .ok_or(ErrorCode::Overflow)?;
    // D-073 / I-2: under long operator lag the spec's `previous.close_time +
    // duration` can produce a `new_close` that is already in the past. The
    // resulting round opens with `close_time < now`, immediately commits with
    // zero tickets (no buys possible), and reopens — cascading multiple
    // zero-ticket Resolved rounds in quick succession. Snap forward so the
    // new round always gets a full `duration` of trading window:
    //
    //   if naive < now → new_close = now + duration
    //   else            → new_close = naive (steady-state behaviour)
    //
    // Spec deviation documented in DESIGN_DECISIONS.md D-073.
    let new_close = if naive_new_close <= now {
        now.checked_add(duration).ok_or(ErrorCode::Overflow)?
    } else {
        naive_new_close
    };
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
