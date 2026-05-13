use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{AccessMode, PoolState, PrivatePool};

#[derive(Accounts)]
#[instruction(pool_id: u64)]
pub struct CreatePrivatePool<'info> {
    /// One pool per (creator, pool_id) tuple. Creator-supplied pool_id
    /// (D-050); Anchor's `init` constraint catches collisions on the same
    /// (creator, pool_id) combination.
    #[account(
        init,
        payer = creator,
        space = 8 + PrivatePool::INIT_SPACE,
        seeds = [PRIVATE_POOL_SEED, creator.key().as_ref(), &pool_id.to_le_bytes()],
        bump,
    )]
    pub pool: Account<'info, PrivatePool>,

    /// Pays rent for the new pool PDA. Permissionless — any wallet can be a
    /// creator (spec line 49).
    #[account(mut)]
    pub creator: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn handler(
    ctx: Context<CreatePrivatePool>,
    pool_id: u64,
    ticket_price: u64,
    duration: i64,
    creator_fee_bps: u16,
    access_mode: AccessMode,
    merkle_root: [u8; 32],
) -> Result<()> {
    require!(ticket_price > 0, ErrorCode::InvalidTicketPrice);
    require!(
        duration >= MIN_PRIVATE_DURATION_SECS,
        ErrorCode::DurationTooShort,
    );
    require!(
        duration <= MAX_PRIVATE_DURATION_SECS,
        ErrorCode::DurationTooLong,
    );
    require!(
        creator_fee_bps <= MAX_CREATOR_FEE_BPS,
        ErrorCode::CreatorFeeTooHigh,
    );
    if access_mode == AccessMode::PublicMode {
        require!(
            merkle_root == [0u8; 32],
            ErrorCode::MerkleRootMustBeZeroForPublic,
        );
    }

    let now = Clock::get()?.unix_timestamp;
    let close = now.checked_add(duration).ok_or(ErrorCode::Overflow)?;

    let pool = &mut ctx.accounts.pool;
    pool.creator = ctx.accounts.creator.key();
    pool.pool_id = pool_id;
    pool.open_time = now;
    pool.close_time = close;
    pool.ticket_price = ticket_price;
    pool.creator_fee_bps = creator_fee_bps;
    pool.access_mode = access_mode;
    pool.merkle_root = merkle_root;
    pool.total_tickets = 0;
    pool.total_pot = 0;
    pool.state = PoolState::Open;
    pool.winning_ticket = None;
    pool.winner = None;
    pool.vrf_request = None;
    pool.commit_slot = 0;
    pool.vrf_paid = 0;
    pool.bump = ctx.bumps.pool;

    Ok(())
}
