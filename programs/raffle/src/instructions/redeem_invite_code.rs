//! Redemption of invite codes against private pools.
//!
//! Two flows, per spec § Invite code system (lines 75–90):
//!   - **WhitelistMode:** redeeming creates a `Whitelisted` PDA so the wallet
//!     can call `buy_ticket_private` any number of times. No tickets minted
//!     by the redeem itself.
//!   - **OneCodePerTicket:** redeeming mints exactly one ticket atomically:
//!     creates a `TicketBatch` PDA, increments `total_tickets`/`total_pot`,
//!     transfers `ticket_price` lamports from buyer to pool. The code is
//!     "burned" by the existence of the `RedeemedCode` PDA.
//!
//! Why two instructions instead of one (D-052):
//! Anchor `init` constraints execute unconditionally before the handler, so a
//! single instruction can't choose between initialising `Whitelisted` vs
//! `TicketBatch` based on `pool.access_mode`. Splitting keeps each handler's
//! account context clean and matches Anchor's strengths.
//!
//! Both flows share the merkle-verify + RedeemedCode-init plumbing via
//! account constraints; they diverge only in the secondary effect.

use anchor_lang::prelude::*;
use anchor_lang::system_program;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::merkle;
use crate::state::{AccessMode, PoolState, PrivatePool, RedeemedCode, TicketBatch, Whitelisted};

// ============================ WhitelistMode ============================

#[derive(Accounts)]
#[instruction(code: Vec<u8>, _proof: Vec<[u8; 32]>)]
pub struct RedeemInviteCodeWhitelist<'info> {
    #[account(
        seeds = [
            PRIVATE_POOL_SEED,
            pool.creator.as_ref(),
            &pool.pool_id.to_le_bytes(),
        ],
        bump = pool.bump,
    )]
    pub pool: Account<'info, PrivatePool>,

    /// Marker PDA proving the code is consumed. `init` here is the replay
    /// guard: a second redemption with the same code hash collides on this
    /// PDA's address and Anchor rejects.
    #[account(
        init,
        payer = buyer,
        space = 8 + RedeemedCode::INIT_SPACE,
        seeds = [REDEEM_SEED, pool.key().as_ref(), &merkle::hash_leaf(&code)],
        bump,
    )]
    pub redemption_record: Account<'info, RedeemedCode>,

    /// Whitelist marker — eligibility for `buy_ticket_private`. Per (pool,
    /// wallet); a wallet can have at most one whitelist entry per pool.
    #[account(
        init,
        payer = buyer,
        space = 8 + Whitelisted::INIT_SPACE,
        seeds = [WHITELISTED_SEED, pool.key().as_ref(), buyer.key().as_ref()],
        bump,
    )]
    pub whitelisted: Account<'info, Whitelisted>,

    #[account(mut)]
    pub buyer: Signer<'info>,

    pub system_program: Program<'info, System>,
}

pub fn handler_whitelist(
    ctx: Context<RedeemInviteCodeWhitelist>,
    code: Vec<u8>,
    proof: Vec<[u8; 32]>,
) -> Result<()> {
    redeem_common_gates(&ctx.accounts.pool, AccessMode::WhitelistMode, &code, &proof)?;

    let code_hash = merkle::hash_leaf(&code);

    let rec = &mut ctx.accounts.redemption_record;
    rec.pool = ctx.accounts.pool.key();
    rec.code_hash = code_hash;
    rec.redeemer = ctx.accounts.buyer.key();
    rec.bump = ctx.bumps.redemption_record;

    let wl = &mut ctx.accounts.whitelisted;
    wl.pool = ctx.accounts.pool.key();
    wl.wallet = ctx.accounts.buyer.key();
    wl.bump = ctx.bumps.whitelisted;

    Ok(())
}

// ========================== OneCodePerTicket ==========================

#[derive(Accounts)]
#[instruction(code: Vec<u8>, _proof: Vec<[u8; 32]>)]
pub struct RedeemInviteCodeOneTicket<'info> {
    #[account(
        mut,
        seeds = [
            PRIVATE_POOL_SEED,
            pool.creator.as_ref(),
            &pool.pool_id.to_le_bytes(),
        ],
        bump = pool.bump,
    )]
    pub pool: Account<'info, PrivatePool>,

    #[account(
        init,
        payer = buyer,
        space = 8 + RedeemedCode::INIT_SPACE,
        seeds = [REDEEM_SEED, pool.key().as_ref(), &merkle::hash_leaf(&code)],
        bump,
    )]
    pub redemption_record: Account<'info, RedeemedCode>,

    /// One ticket per redeem; batch's first_ticket_id == pool.total_tickets
    /// at instruction-entry, matching the public-pool batch convention.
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

pub fn handler_one_ticket(
    ctx: Context<RedeemInviteCodeOneTicket>,
    code: Vec<u8>,
    proof: Vec<[u8; 32]>,
) -> Result<()> {
    redeem_common_gates(
        &ctx.accounts.pool,
        AccessMode::OneCodePerTicket,
        &code,
        &proof,
    )?;

    let code_hash = merkle::hash_leaf(&code);
    let first_ticket_id = ctx.accounts.pool.total_tickets;
    let ticket_price = ctx.accounts.pool.ticket_price;

    // Lamports: buyer → pool (1 × ticket_price). Same system_program CPI
    // pattern as buy_ticket_public (D-026 / D-037 — CPI for system-owned
    // source).
    let cpi_ctx = CpiContext::new(
        ctx.accounts.system_program.key(),
        system_program::Transfer {
            from: ctx.accounts.buyer.to_account_info(),
            to: ctx.accounts.pool.to_account_info(),
        },
    );
    system_program::transfer(cpi_ctx, ticket_price)?;

    // Pool state: +1 ticket, +ticket_price pot.
    let pool = &mut ctx.accounts.pool;
    pool.total_tickets = pool
        .total_tickets
        .checked_add(1)
        .ok_or(ErrorCode::Overflow)?;
    pool.total_pot = pool
        .total_pot
        .checked_add(ticket_price)
        .ok_or(ErrorCode::Overflow)?;

    let rec = &mut ctx.accounts.redemption_record;
    rec.pool = pool.key();
    rec.code_hash = code_hash;
    rec.redeemer = ctx.accounts.buyer.key();
    rec.bump = ctx.bumps.redemption_record;

    let batch = &mut ctx.accounts.ticket_batch;
    batch.pool = pool.key();
    batch.owner = ctx.accounts.buyer.key();
    batch.first_ticket_id = first_ticket_id;
    batch.last_ticket_id = first_ticket_id;
    batch.bump = ctx.bumps.ticket_batch;

    Ok(())
}

// ============================== Shared gates ==============================

/// Validates: pool is in `expected_mode`, state is `Open`, `now < close_time`,
/// raw `code` hashes to a leaf whose Merkle proof reconstructs `pool.merkle_root`.
fn redeem_common_gates(
    pool: &Account<PrivatePool>,
    expected_mode: AccessMode,
    code: &[u8],
    proof: &[[u8; 32]],
) -> Result<()> {
    require!(
        pool.access_mode == expected_mode,
        ErrorCode::WrongAccessMode,
    );
    require!(pool.state == PoolState::Open, ErrorCode::PoolNotOpen);
    let now = Clock::get()?.unix_timestamp;
    require!(now < pool.close_time, ErrorCode::PoolClosed);

    // D-073: explicit upper bound on proof length. The keccak chain runs in
    // ~85 CU per step, so the practical CU cap already limits depth to
    // ~2300, but auditors prefer a hard explicit bound. 32 supports trees
    // up to 2^32 leaves — vastly larger than any realistic invite-code set.
    require!(proof.len() <= MAX_PROOF_LEN, ErrorCode::ProofTooLong);

    let leaf = merkle::hash_leaf(code);
    require!(
        merkle::verify_proof(leaf, proof, pool.merkle_root),
        ErrorCode::InvalidMerkleProof,
    );
    Ok(())
}
