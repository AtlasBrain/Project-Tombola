use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{PoolState, PoolTypeCounter, PublicPool};

#[derive(Accounts)]
#[instruction(pool_type: u8)]
pub struct InitializePublicPool<'info> {
    #[account(
        init,
        payer = payer,
        space = 8 + PoolTypeCounter::INIT_SPACE,
        seeds = [COUNTER_SEED, &[pool_type]],
        bump,
    )]
    pub counter: Account<'info, PoolTypeCounter>,

    #[account(
        init,
        payer = payer,
        space = 8 + PublicPool::INIT_SPACE,
        seeds = [PUBLIC_POOL_SEED, &[pool_type], &1u64.to_le_bytes()],
        bump,
    )]
    pub pool: Account<'info, PublicPool>,

    /// Must be the program's upgrade authority (D-069 / MEDIUM-1 mitigation).
    /// Without this restriction, anyone could frontrun the deploy script with
    /// `first_close_time = now + 1`, bricking the pool_type slot for the
    /// legitimate launch (the per-pool-type counter is `init`-only). The spec
    /// § Security clause "no authority/admin keys with pool-mutation power"
    /// is about ONGOING pool mutation; one-time bootstrap is separate.
    #[account(mut)]
    pub payer: Signer<'info>,

    /// The Raffle program's own account, used to derive its programdata
    /// address and verify it matches `program_data` below.
    pub program: Program<'info, crate::program::Raffle>,

    /// The BPF-Upgradeable-Loader-owned ProgramData account. We constrain
    /// that its `upgrade_authority_address` equals `payer.key()`. Same
    /// pattern as `initialize_protocol`.
    #[account(
        constraint = program.programdata_address()? == Some(program_data.key()) @ ErrorCode::Unauthorized,
        constraint = program_data.upgrade_authority_address == Some(payer.key()) @ ErrorCode::Unauthorized,
    )]
    pub program_data: Account<'info, ProgramData>,

    pub system_program: Program<'info, System>,
}

pub fn handler(
    ctx: Context<InitializePublicPool>,
    pool_type: u8,
    first_close_time: i64,
) -> Result<()> {
    require!(pool_type <= MAX_POOL_TYPE, ErrorCode::InvalidPoolType);
    let now = Clock::get()?.unix_timestamp;
    require!(first_close_time > now, ErrorCode::InvalidCloseTime);

    let counter = &mut ctx.accounts.counter;
    counter.pool_type = pool_type;
    counter.current_round = 1;
    counter.bump = ctx.bumps.counter;

    let pool = &mut ctx.accounts.pool;
    pool.pool_type = pool_type;
    pool.round_number = 1;
    pool.open_time = now;
    pool.close_time = first_close_time;
    pool.ticket_price = TICKET_PRICE_LAMPORTS;
    pool.total_tickets = 0;
    pool.total_pot = 0;
    pool.state = PoolState::Open;
    pool.winning_ticket = None;
    pool.winner = None;
    pool.vrf_request = None;
    pool.bump = ctx.bumps.pool;

    Ok(())
}
