use anchor_lang::prelude::*;

/// Global protocol parameters. Singleton; written exactly once via
/// `initialize_protocol` and never mutated afterward.
///
/// PDA seeds: `[CONFIG_SEED]`.
#[account]
#[derive(InitSpace)]
pub struct ProtocolConfig {
    /// Squads multisig 2-of-3 pubkey. Receives the 0.5% protocol fee on every
    /// fulfilled draw. The program never treats this as a signer — only a
    /// transfer destination.
    pub treasury: Pubkey,
    /// Hard-coded at 50 bps (0.5%). Stored on-chain so a future migration could
    /// in principle change it via a new instruction; v1 has no such instruction.
    pub protocol_fee_bps: u16,
    /// Hard cap for private-pool creator fee (500 bps = 5%). Used by
    /// `create_private_pool` validation in step 8.
    pub max_creator_fee_bps: u16,
    /// Switchboard On-Demand oracle account; consumed by `request_draw_*` from
    /// step 4 onward.
    pub vrf_oracle: Pubkey,
    pub bump: u8,
}

/// One per public pool type. Tracks the current round number so each draw's
/// PublicPool PDA seed has a deterministic value.
///
/// PDA seeds: `[COUNTER_SEED, &[pool_type]]`.
#[account]
#[derive(InitSpace)]
pub struct PoolTypeCounter {
    pub pool_type: u8,
    /// 1-indexed. `initialize_public_pool` sets this to 1; `reopen_public_pool`
    /// increments it after each draw resolves.
    pub current_round: u64,
    pub bump: u8,
}

/// Per-round state for a public pool.
///
/// PDA seeds: `[PUBLIC_POOL_SEED, &[pool_type], &round_number.to_le_bytes()]`.
#[account]
#[derive(InitSpace)]
pub struct PublicPool {
    pub pool_type: u8,
    pub round_number: u64,
    /// Set to `Clock::get()?.unix_timestamp` at the moment of init/reopen.
    pub open_time: i64,
    /// Enforced by the Solana clock sysvar at draw time, not by user input.
    pub close_time: i64,
    /// Locked at init for the lifetime of this round; equals
    /// `TICKET_PRICE_LAMPORTS` for v1 public pools but stored to allow private
    /// pools to vary in step 8.
    pub ticket_price: u64,
    pub total_tickets: u64,
    /// Sum of all ticket purchases, in lamports. Excludes any rent on PDAs.
    pub total_pot: u64,
    pub state: PoolState,
    pub winning_ticket: Option<u64>,
    pub winner: Option<Pubkey>,
    /// The Switchboard On-Demand `RandomnessAccountData` PDA bound to this
    /// round's draw. Set when `commit_draw_public` runs; read at settle time
    /// to verify the same account flows through both halves of the commit-
    /// reveal handshake. Spec calls this `vrf_request` (line 134) — kept the
    /// name for spec-fidelity even though "randomness account" is the
    /// On-Demand term.
    pub vrf_request: Option<Pubkey>,
    /// Slot at which `commit_draw_public` ran. Settle requires the randomness
    /// account's `seed_slot` and current `clock.slot` to satisfy Switchboard's
    /// freshness check; storing this lets us reason about retries.
    pub commit_slot: u64,
    /// Lamports actually refunded from the pool to the commit caller (capped
    /// at `VRF_COST_LAMPORTS`). Subtracted from the protocol fee at settle so
    /// the treasury share is `protocol_fee - vrf_paid`.
    pub vrf_paid: u64,
    pub bump: u8,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum PoolState {
    Open,
    AwaitingVrf,
    Resolved,
}

/// Records a contiguous range of ticket IDs minted in a *single* call to
/// `buy_ticket_public` (or `buy_ticket_private`). One `TicketBatch` PDA per
/// purchase — see DESIGN_DECISIONS.md D-025 for why "one per (buyer, pool)"
/// from the spec was reinterpreted as "one per purchase."
///
/// PDA seeds: `[BATCH_SEED, pool.key().as_ref(), &first_ticket_id.to_le_bytes()]`.
/// Pool + first_ticket_id together is unique per batch within a pool.
///
/// At fulfill time, the program iterates pool's batches looking for the one
/// satisfying `first_ticket_id <= winning_ticket_id <= last_ticket_id`.
#[account]
#[derive(InitSpace)]
pub struct TicketBatch {
    pub pool: Pubkey,
    pub owner: Pubkey,
    pub first_ticket_id: u64,
    /// Inclusive upper bound. `quantity = last_ticket_id - first_ticket_id + 1`.
    pub last_ticket_id: u64,
    pub bump: u8,
}
