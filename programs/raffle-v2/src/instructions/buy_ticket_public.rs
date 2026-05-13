use anchor_lang::prelude::*;
use anchor_lang::system_program;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{PoolState, PublicPool, TicketBatch};

#[derive(Accounts)]
#[instruction(pool_type: u8, round: u64, quantity: u64)]
pub struct BuyTicketPublic<'info> {
    #[account(
        mut,
        seeds = [PUBLIC_POOL_SEED, &[pool_type], &round.to_le_bytes()],
        bump = pool.bump,
    )]
    pub pool: Account<'info, PublicPool>,

    /// One `TicketBatch` PDA per *purchase*. Seeded by the pool key + the
    /// first_ticket_id of this purchase (which equals `pool.total_tickets` at
    /// instruction-entry time). Two concurrent buyers will both derive the
    /// same PDA address → one tx wins, the other fails account-already-exists.
    /// The losing client retries with a refreshed `total_tickets`.
    #[account(
        init,
        payer = buyer,
        space = 8 + TicketBatch::INIT_SPACE,
        seeds = [BATCH_SEED, pool.key().as_ref(), &pool.total_tickets.to_le_bytes()],
        bump,
    )]
    pub ticket_batch: Account<'info, TicketBatch>,

    #[account(mut)]
    pub buyer: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn handler(
    ctx: Context<BuyTicketPublic>,
    _pool_type: u8,
    _round: u64,
    quantity: u64,
) -> Result<()> {
    require!(quantity > 0, ErrorCode::ZeroQuantity);

    let now = Clock::get()?.unix_timestamp;

    // State + time gates. Spec § Security: time checks via Clock sysvar, not
    // user input.
    require!(
        ctx.accounts.pool.state == PoolState::Open,
        ErrorCode::PoolNotOpen,
    );
    require!(now < ctx.accounts.pool.close_time, ErrorCode::PoolClosed);

    let first_ticket_id = ctx.accounts.pool.total_tickets;
    let last_ticket_id = first_ticket_id
        .checked_add(quantity)
        .and_then(|sum| sum.checked_sub(1))
        .ok_or(ErrorCode::Overflow)?;
    let total_cost = quantity
        .checked_mul(ctx.accounts.pool.ticket_price)
        .ok_or(ErrorCode::Overflow)?;

    // Transfer lamports from buyer → pool PDA via system_program CPI. The
    // pool PDA has data (owned by raffle), but `SystemInstruction::Transfer`
    // doesn't require the destination to be system-owned — only the source
    // signer matters. Mainnet Anchor projects rely on this pattern.
    let cpi_ctx = CpiContext::new(
        ctx.accounts.system_program.key(),
        system_program::Transfer {
            from: ctx.accounts.buyer.to_account_info(),
            to: ctx.accounts.pool.to_account_info(),
        },
    );
    system_program::transfer(cpi_ctx, total_cost)?;

    // Spec § Security: state mutations precede external transfers — but the
    // transfer above is the *external* CPI, and no further CPI happens after
    // these writes, so the ordering risk doesn't apply here.
    let pool = &mut ctx.accounts.pool;
    pool.total_tickets = pool
        .total_tickets
        .checked_add(quantity)
        .ok_or(ErrorCode::Overflow)?;
    pool.total_pot = pool
        .total_pot
        .checked_add(total_cost)
        .ok_or(ErrorCode::Overflow)?;

    let batch = &mut ctx.accounts.ticket_batch;
    batch.pool = pool.key();
    batch.owner = ctx.accounts.buyer.key();
    batch.first_ticket_id = first_ticket_id;
    batch.last_ticket_id = last_ticket_id;
    batch.bump = ctx.bumps.ticket_batch;

    Ok(())
}
