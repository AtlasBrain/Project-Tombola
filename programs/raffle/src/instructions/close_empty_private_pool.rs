use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::{PoolState, PrivatePool};

#[derive(Accounts)]
pub struct CloseEmptyPrivatePool<'info> {
    /// Anchor's `close = creator` constraint zeroes the account and refunds
    /// rent to the creator. Account-context constraints enforce
    /// `total_tickets == 0` and creator-binding. The state-machine gate
    /// (`Resolved` OR `Open` past `close_time`) lives in the handler because
    /// `Clock` access requires sysvar resolution.
    #[account(
        mut,
        close = creator,
        seeds = [PRIVATE_POOL_SEED, creator.key().as_ref(), &pool.pool_id.to_le_bytes()],
        bump = pool.bump,
        has_one = creator,
        constraint = pool.total_tickets == 0 @ ErrorCode::NonEmptyPool,
    )]
    pub pool: Account<'info, PrivatePool>,

    /// Only the original creator can claim the rent. `mut` so the system
    /// program can credit lamports back.
    #[account(mut)]
    pub creator: Signer<'info>,
}

pub fn handler(ctx: Context<CloseEmptyPrivatePool>) -> Result<()> {
    // D-073: enforce a state-machine gate. Without this, the creator could
    // close an `Open` pool BEFORE its `close_time` and abandon ticket buyers
    // mid-window (here mid-window is "before any ticket was redeemed," but
    // the principle holds — close_empty is for *post-window-empty* cleanup
    // or for *post-resolve-empty* cleanup, not for pre-window withdrawal).
    //
    // Allowed states for close:
    //   - `Resolved`           — terminal; pool is done, rent reclaimable.
    //   - `Open` past close    — the window passed with zero tickets; cleanup.
    //
    // Disallowed:
    //   - `Open` before close  — pool may still receive tickets.
    //   - `AwaitingVrf`        — a 0-ticket pool can't reach this state
    //                            (commit fast-paths to Resolved), but reject
    //                            defensively in case any future code path
    //                            allows it.
    let pool = &ctx.accounts.pool;
    let now = Clock::get()?.unix_timestamp;
    let allowed = matches!(pool.state, PoolState::Resolved)
        || (matches!(pool.state, PoolState::Open) && now >= pool.close_time);
    require!(allowed, ErrorCode::InvalidCloseState);
    Ok(())
}
