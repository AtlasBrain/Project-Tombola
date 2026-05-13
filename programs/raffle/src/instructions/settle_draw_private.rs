use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{PoolState, PrivatePool, ProtocolConfig, TicketBatch};
use crate::vrf;

#[derive(Accounts)]
pub struct SettleDrawPrivate<'info> {
    #[account(
        mut,
        seeds = [PRIVATE_POOL_SEED, pool.creator.as_ref(), &pool.pool_id.to_le_bytes()],
        bump = pool.bump,
    )]
    pub pool: Account<'info, PrivatePool>,

    /// Claimed-winning batch. Verified to belong to `pool` and to contain
    /// the computed `winner_id`.
    pub winning_batch: Account<'info, TicketBatch>,

    /// CHECK: address-validated against `winning_batch.owner` in handler.
    #[account(mut)]
    pub winner: UncheckedAccount<'info>,

    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, ProtocolConfig>,

    /// CHECK: address-constrained to `config.treasury`.
    #[account(mut, address = config.treasury @ ErrorCode::TreasuryMismatch)]
    pub treasury: UncheckedAccount<'info>,

    /// CHECK: address-validated against `pool.creator` — receives the
    /// creator-fee share (third payout split, the new bit vs settle_draw_public).
    #[account(mut, address = pool.creator)]
    pub creator: UncheckedAccount<'info>,

    /// CHECK: address-bound to `pool.vrf_request` in handler; owner-bound to
    /// `SWITCHBOARD_PROGRAM_ID` here (D-073). See settle_draw_public for
    /// rationale.
    #[account(owner = SWITCHBOARD_PROGRAM_ID @ ErrorCode::RandomnessAccountWrongOwner)]
    pub randomness_account: UncheckedAccount<'info>,

    pub caller: Signer<'info>,
}

pub fn handler(ctx: Context<SettleDrawPrivate>) -> Result<()> {
    let clock_slot = Clock::get()?.slot;

    require!(
        ctx.accounts.pool.state == PoolState::AwaitingVrf,
        ErrorCode::PoolNotAwaitingVrf,
    );

    let bound = ctx
        .accounts
        .pool
        .vrf_request
        .ok_or(ErrorCode::RandomnessAccountMismatch)?;
    require_keys_eq!(
        ctx.accounts.randomness_account.key(),
        bound,
        ErrorCode::RandomnessAccountMismatch
    );

    // Defense-in-depth: see settle_draw_public for rationale + D-072.
    let seed_slot = vrf::read_seed_slot(&ctx.accounts.randomness_account.to_account_info())?;
    require!(
        seed_slot >= ctx.accounts.pool.commit_slot,
        ErrorCode::StaleRandomness
    );

    let value = vrf::read_revealed_value(
        &ctx.accounts.randomness_account.to_account_info(),
        clock_slot,
    )?;
    let random_u64 = u64::from_le_bytes(
        value[0..8]
            .try_into()
            .map_err(|_| ErrorCode::InvalidRandomnessAccount)?,
    );

    let total_tickets = ctx.accounts.pool.total_tickets;
    require!(total_tickets > 0, ErrorCode::PoolNotAwaitingVrf);
    let winner_id = random_u64 % total_tickets;

    let batch = &ctx.accounts.winning_batch;
    require_keys_eq!(
        batch.pool,
        ctx.accounts.pool.key(),
        ErrorCode::WrongWinningBatch
    );
    require!(
        batch.first_ticket_id <= winner_id && winner_id <= batch.last_ticket_id,
        ErrorCode::WrongWinningBatch,
    );
    require_keys_eq!(
        ctx.accounts.winner.key(),
        batch.owner,
        ErrorCode::WrongWinningBatch
    );

    // Three-way split (D-031 names this section out from spec § Payout split).
    let pot = ctx.accounts.pool.total_pot;
    let creator_fee_bps = ctx.accounts.pool.creator_fee_bps as u64;

    let protocol_fee = pot
        .checked_mul(PROTOCOL_FEE_BPS as u64)
        .ok_or(ErrorCode::Overflow)?
        .checked_div(BPS_DENOMINATOR)
        .ok_or(ErrorCode::Overflow)?;
    let creator_fee = pot
        .checked_mul(creator_fee_bps)
        .ok_or(ErrorCode::Overflow)?
        .checked_div(BPS_DENOMINATOR)
        .ok_or(ErrorCode::Overflow)?;
    let winner_share = pot
        .checked_sub(protocol_fee)
        .ok_or(ErrorCode::Overflow)?
        .checked_sub(creator_fee)
        .ok_or(ErrorCode::Overflow)?;
    let treasury_share = protocol_fee
        .checked_sub(ctx.accounts.pool.vrf_paid)
        .ok_or(ErrorCode::Overflow)?;
    let total_out = winner_share
        .checked_add(treasury_share)
        .ok_or(ErrorCode::Overflow)?
        .checked_add(creator_fee)
        .ok_or(ErrorCode::Overflow)?;

    // Move lamports — direct adjustment (D-037 — pool is raffle-owned).
    let pool_info = ctx.accounts.pool.to_account_info();
    let winner_info = ctx.accounts.winner.to_account_info();
    let treasury_info = ctx.accounts.treasury.to_account_info();
    let creator_info = ctx.accounts.creator.to_account_info();

    **pool_info.try_borrow_mut_lamports()? = pool_info
        .lamports()
        .checked_sub(total_out)
        .ok_or(ErrorCode::Overflow)?;
    **winner_info.try_borrow_mut_lamports()? = winner_info
        .lamports()
        .checked_add(winner_share)
        .ok_or(ErrorCode::Overflow)?;
    **treasury_info.try_borrow_mut_lamports()? = treasury_info
        .lamports()
        .checked_add(treasury_share)
        .ok_or(ErrorCode::Overflow)?;
    **creator_info.try_borrow_mut_lamports()? = creator_info
        .lamports()
        .checked_add(creator_fee)
        .ok_or(ErrorCode::Overflow)?;

    let pool = &mut ctx.accounts.pool;
    pool.state = PoolState::Resolved;
    pool.winning_ticket = Some(winner_id);
    pool.winner = Some(ctx.accounts.winner.key());

    Ok(())
}
