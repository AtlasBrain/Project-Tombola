use anchor_lang::prelude::*;

/// Global protocol parameters. Singleton; written exactly once via
/// `initialize_protocol` and never mutated afterward.
///
/// PDA seeds: `[CONFIG_SEED]`.
#[account]
#[derive(InitSpace)]
pub struct ProtocolConfig {
    /// Squads multisig 2-of-3 pubkey. Receives the 1% protocol fee on every
    /// fulfilled draw. The program never treats this as a signer — only a
    /// transfer destination.
    pub treasury: Pubkey,
    /// Hard-coded at 100 bps (1.0%) for v2. Stored on-chain so a future
    /// migration could in principle change it via a new instruction; v2 has
    /// no such instruction.
    pub protocol_fee_bps: u16,
    /// Hard cap for private-pool creator fee (3000 bps = 30%) for v2. Used by
    /// `create_private_pool` validation.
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

/// Three access modes for private pools (spec lines 54, 87–89; Plan 1.5):
///   - `WhitelistMode`: redeeming a code marks the buyer's wallet as
///     whitelisted; they can then buy unlimited tickets in this pool.
///   - `OneCodePerTicket`: each code redemption mints exactly one ticket; the
///     code is burned. The buyer never has a separate "whitelisted" PDA.
///   - `PublicMode`: no access codes required; any wallet may buy tickets
///     directly via `buy_ticket_public_mode`. `merkle_root` MUST be all-zero
///     at create time (enforced by `create_private_pool`).
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum AccessMode {
    WhitelistMode,
    OneCodePerTicket,
    /// Open to all buyers; no invite codes. merkle_root must be [0u8; 32].
    PublicMode,
}

/// Per-private-round state. One per (creator, pool_id) tuple. Ends after
/// one draw — does NOT auto-reopen (spec line 57).
///
/// PDA seeds: `[PRIVATE_POOL_SEED, creator.as_ref(), &pool_id.to_le_bytes()]`.
#[account]
#[derive(InitSpace)]
pub struct PrivatePool {
    pub creator: Pubkey,
    pub pool_id: u64,
    pub open_time: i64,
    pub close_time: i64,
    pub ticket_price: u64,
    /// 0–3000 bps. Hard-capped at `MAX_CREATOR_FEE_BPS` at create time.
    pub creator_fee_bps: u16,
    pub access_mode: AccessMode,
    /// Merkle root of the keccak256-double-hashed code set (D-046, D-047).
    pub merkle_root: [u8; 32],
    pub total_tickets: u64,
    pub total_pot: u64,
    pub state: PoolState,
    pub winning_ticket: Option<u64>,
    pub winner: Option<Pubkey>,
    pub vrf_request: Option<Pubkey>,
    pub commit_slot: u64,
    pub vrf_paid: u64,
    pub bump: u8,
}

/// Marker PDA proving an invite code has been redeemed against a private
/// pool. Existence of this account = the code is consumed; reuse is
/// rejected by Anchor's `init` constraint when a buyer tries the same code
/// hash twice (spec line 90).
///
/// PDA seeds: `[REDEEM_SEED, pool.as_ref(), &code_hash]`.
#[account]
#[derive(InitSpace)]
pub struct RedeemedCode {
    pub pool: Pubkey,
    pub code_hash: [u8; 32],
    pub redeemer: Pubkey,
    pub bump: u8,
}

/// Whitelist marker for `WhitelistMode` private pools — its existence
/// authorises the wallet to call `buy_ticket_private` on the pool any
/// number of times (spec lines 88, 178–181).
///
/// PDA seeds: `[WHITELISTED_SEED, pool.as_ref(), wallet.as_ref()]`.
#[account]
#[derive(InitSpace)]
pub struct Whitelisted {
    pub pool: Pubkey,
    pub wallet: Pubkey,
    pub bump: u8,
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
