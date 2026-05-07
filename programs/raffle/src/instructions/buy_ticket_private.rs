use anchor_lang::prelude::*;
use anchor_lang::system_program;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{AccessMode, PoolState, PrivatePool, TicketBatch, Whitelisted};

#[derive(Accounts)]
#[instruction(quantity: u64)]
pub struct BuyTicketPrivate<'info> {
    #[account(
        mut,
        seeds = [PRIVATE_POOL_SEED, pool.creator.as_ref(), &pool.pool_id.to_le_bytes()],
        bump = pool.bump,
    )]
    pub pool: Account<'info, PrivatePool>,

    /// Eligibility proof from `redeem_invite_code_whitelist`. Existence of
    /// this PDA is the gate; the address derivation alone enforces that
    /// `buyer` was the redeemer.
    #[account(
        seeds = [WHITELISTED_SEED, pool.key().as_ref(), buyer.key().as_ref()],
        bump = whitelisted.bump,
    )]
    pub whitelisted: Account<'info, Whitelisted>,

    /// One TicketBatch per purchase, same convention as buy_ticket_public
    /// (D-025). Seeded by `pool.total_tickets` at instruction-entry.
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

pub fn handler(ctx: Context<BuyTicketPrivate>, quantity: u64) -> Result<()> {
    require!(quantity > 0, ErrorCode::ZeroQuantity);

    // Defensive: only WhitelistMode pools should reach this path. The
    // Whitelisted PDA seeds-constraint already implies this (it's only
    // created in the WhitelistMode redeem flow), but the explicit check
    // surfaces a clearer error if state ever drifts.
    require!(
        ctx.accounts.pool.access_mode == AccessMode::WhitelistMode,
        ErrorCode::WrongAccessMode,
    );
    require!(
        ctx.accounts.pool.state == PoolState::Open,
        ErrorCode::PoolNotOpen,
    );
    let now = Clock::get()?.unix_timestamp;
    require!(now < ctx.accounts.pool.close_time, ErrorCode::PoolClosed);

    let first_ticket_id = ctx.accounts.pool.total_tickets;
    let last_ticket_id = first_ticket_id
        .checked_add(quantity)
        .and_then(|sum| sum.checked_sub(1))
        .ok_or(ErrorCode::Overflow)?;
    let total_cost = quantity
        .checked_mul(ctx.accounts.pool.ticket_price)
        .ok_or(ErrorCode::Overflow)?;

    let cpi_ctx = CpiContext::new(
        ctx.accounts.system_program.key(),
        system_program::Transfer {
            from: ctx.accounts.buyer.to_account_info(),
            to: ctx.accounts.pool.to_account_info(),
        },
    );
    system_program::transfer(cpi_ctx, total_cost)?;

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
