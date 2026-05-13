use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{PoolState, ProtocolConfig, PublicPool, TicketBatch};
use crate::vrf;

#[derive(Accounts)]
#[instruction(pool_type: u8, round: u64)]
pub struct SettleDrawPublic<'info> {
    #[account(
        mut,
        seeds = [PUBLIC_POOL_SEED, &[pool_type], &round.to_le_bytes()],
        bump = pool.bump,
    )]
    pub pool: Account<'info, PublicPool>,

    /// The TicketBatch claimed to contain the winning ticket. Must satisfy:
    /// `batch.pool == pool.key()` and
    /// `batch.first_ticket_id <= winner_id <= batch.last_ticket_id`.
    /// Anchor's macro doesn't pre-derive the batch's PDA seed (we don't know
    /// `first_ticket_id` here) — we validate the link manually in the
    /// handler.
    pub winning_batch: Account<'info, TicketBatch>,

    /// The winner's wallet — must equal `winning_batch.owner`. mut to receive
    /// 99.5% of the pot.
    /// CHECK: validated against `winning_batch.owner` in the handler.
    #[account(mut)]
    pub winner: UncheckedAccount<'info>,

    #[account(seeds = [CONFIG_SEED], bump = config.bump)]
    pub config: Account<'info, ProtocolConfig>,

    /// The treasury account from `ProtocolConfig.treasury`. mut to receive
    /// `protocol_fee - vrf_paid`.
    /// CHECK: address-constrained to config.treasury.
    #[account(mut, address = config.treasury @ ErrorCode::TreasuryMismatch)]
    pub treasury: UncheckedAccount<'info>,

    /// The Switchboard On-Demand `RandomnessAccountData` PDA, must match the
    /// one stored at commit time (`pool.vrf_request`).
    /// CHECK: address-bound to `pool.vrf_request` in handler; owner-bound to
    /// `SWITCHBOARD_PROGRAM_ID` here (D-073 — defense-in-depth on top of the
    /// 8-byte discriminator check in `crate::vrf::read_revealed_value`).
    #[account(owner = SWITCHBOARD_PROGRAM_ID @ ErrorCode::RandomnessAccountWrongOwner)]
    pub randomness_account: UncheckedAccount<'info>,

    /// Permissionless. Caller pays only the tx fee.
    pub caller: Signer<'info>,
}

pub fn handler(ctx: Context<SettleDrawPublic>, _pool_type: u8, _round: u64) -> Result<()> {
    let clock_slot = Clock::get()?.slot;

    // ---- Gate: must be in AwaitingVrf ----
    require!(
        ctx.accounts.pool.state == PoolState::AwaitingVrf,
        ErrorCode::PoolNotAwaitingVrf,
    );

    // ---- Gate: randomness account must match the one bound at commit ----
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

    // ---- Defense-in-depth: randomness account's seed_slot must be ≥ the
    //      raffle's commit_slot. Without this check, an attacker who had a
    //      pre-existing Switchboard randomness account from BEFORE this
    //      round's commit_draw could (a) somehow get it pointed at by
    //      pool.vrf_request — only possible via a pubkey collision or a
    //      bug in commit_draw — and (b) replay it here. Equality is the
    //      expected real-world case: client bundles raffle commit_draw and
    //      Switchboard commit_ix in the same tx, so both write the same
    //      slot. See D-072 and THREAT_MODEL.md row 3.
    let seed_slot = vrf::read_seed_slot(&ctx.accounts.randomness_account.to_account_info())?;
    require!(
        seed_slot >= ctx.accounts.pool.commit_slot,
        ErrorCode::StaleRandomness
    );

    // ---- Read random value (fails RandomnessNotReady if clock != reveal_slot) ----
    let value = vrf::read_revealed_value(
        &ctx.accounts.randomness_account.to_account_info(),
        clock_slot,
    )?;
    let random_u64 = u64::from_le_bytes(
        value[0..8]
            .try_into()
            .map_err(|_| ErrorCode::InvalidRandomnessAccount)?,
    );

    // ---- Compute winner ----
    let total_tickets = ctx.accounts.pool.total_tickets;
    require!(total_tickets > 0, ErrorCode::PoolNotAwaitingVrf); // defense-in-depth
    let winner_id = random_u64 % total_tickets;

    // ---- Validate winning_batch contains winner_id and belongs to pool ----
    let batch = &ctx.accounts.winning_batch;
    require_keys_eq!(
        batch.pool,
        ctx.accounts.pool.key(),
        ErrorCode::WrongWinningBatch
    );
    require!(
        batch.first_ticket_id <= winner_id && winner_id <= batch.last_ticket_id,
        ErrorCode::WrongWinningBatch
    );
    require_keys_eq!(
        ctx.accounts.winner.key(),
        batch.owner,
        ErrorCode::WrongWinningBatch
    );

    // ---- Compute payouts (checked_* per spec § Security line 232) ----
    let pot = ctx.accounts.pool.total_pot;
    let protocol_fee = pot
        .checked_mul(PROTOCOL_FEE_BPS as u64)
        .ok_or(ErrorCode::Overflow)?
        .checked_div(BPS_DENOMINATOR)
        .ok_or(ErrorCode::Overflow)?;
    let winner_share = pot.checked_sub(protocol_fee).ok_or(ErrorCode::Overflow)?;
    let treasury_share = protocol_fee
        .checked_sub(ctx.accounts.pool.vrf_paid)
        .ok_or(ErrorCode::Overflow)?;
    let total_out = winner_share
        .checked_add(treasury_share)
        .ok_or(ErrorCode::Overflow)?;

    // ---- Move lamports: pool → (winner + treasury) ----
    let pool_info = ctx.accounts.pool.to_account_info();
    let winner_info = ctx.accounts.winner.to_account_info();
    let treasury_info = ctx.accounts.treasury.to_account_info();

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

    // ---- Mark resolved ----
    let pool = &mut ctx.accounts.pool;
    pool.state = PoolState::Resolved;
    pool.winning_ticket = Some(winner_id);
    pool.winner = Some(ctx.accounts.winner.key());

    Ok(())
}
