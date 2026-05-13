use anchor_lang::prelude::*;

// Pool type identifiers (encoded as u8 in PDA seeds).
pub const POOL_TYPE_WEEKLY: u8 = 0;
pub const POOL_TYPE_BIWEEKLY: u8 = 1;
pub const POOL_TYPE_TRIWEEKLY: u8 = 2;
pub const POOL_TYPE_MONTHLY: u8 = 3;

// Largest valid pool type — used by `require!(pool_type <= MAX_POOL_TYPE)`.
pub const MAX_POOL_TYPE: u8 = POOL_TYPE_MONTHLY;

// Uniform ticket price for every public pool: 0.01 SOL = 10_000_000 lamports.
// Spec § Public pools, line 37.
#[constant]
pub const TICKET_PRICE_LAMPORTS: u64 = 10_000_000;

// Fee schedule, in basis points. 10_000 bps = 100%.
#[constant]
pub const PROTOCOL_FEE_BPS: u16 = 50; // 0.50%
#[constant]
pub const MAX_CREATOR_FEE_BPS: u16 = 500; // 5.00%
pub const BPS_DENOMINATOR: u64 = 10_000;

// Round durations (seconds). Spec § Public pools, lines 30–34.
pub const SECONDS_PER_DAY: i64 = 86_400;
pub const DURATION_WEEKLY: i64 = 7 * SECONDS_PER_DAY;
pub const DURATION_BIWEEKLY: i64 = 14 * SECONDS_PER_DAY;
pub const DURATION_TRIWEEKLY: i64 = 21 * SECONDS_PER_DAY;
pub const DURATION_MONTHLY: i64 = 28 * SECONDS_PER_DAY;

// Private pool duration bounds (D-049). 1 hour ≤ duration ≤ 90 days.
pub const MIN_PRIVATE_DURATION_SECS: i64 = 3_600;
pub const MAX_PRIVATE_DURATION_SECS: i64 = 90 * SECONDS_PER_DAY;

// PDA seed prefixes. Each seed is referenced by exactly one account type so
// renaming here is the canonical way to bump the PDA layout.
pub const CONFIG_SEED: &[u8] = b"config";
pub const COUNTER_SEED: &[u8] = b"counter";
pub const PUBLIC_POOL_SEED: &[u8] = b"public_pool";
pub const PRIVATE_POOL_SEED: &[u8] = b"private_pool";
pub const BATCH_SEED: &[u8] = b"batch";
pub const REDEEM_SEED: &[u8] = b"redeem";
pub const WHITELISTED_SEED: &[u8] = b"whitelisted";

// VRF constants (D-030, D-033).
//
// VRF_COST_LAMPORTS is the *cap* the protocol will refund a caller from the
// pool's protocol fee. Real Switchboard On-Demand cost is paid by the caller
// in the same transaction (via the bundled commit_ix), and we then refund up
// to this amount from the pool's fee accrual. Set to 0.002 SOL — matches the
// Switchboard V2 published number (the V3/On-Demand model is reportedly
// cheaper, so this cap is conservative; protocol will under-refund slightly
// if real cost is lower, never over-refund).
pub const VRF_COST_LAMPORTS: u64 = 2_000_000;

// Permissionless `retry_draw_public` is unlocked this many seconds after
// `close_time` if the pool is still in `AwaitingVrf`. Switchboard SLA is
// typically <30s, so 1h is comfortable margin.
pub const RETRY_TIMEOUT_SECS: i64 = 3600;

// Hard upper bound on Merkle proof length passed to `redeem_invite_code_*`
// (D-073). 32 supports trees up to 2^32 leaves — vastly more than any
// realistic invite-code set. Gives auditors a single line to reason about
// for the redeem-handler CU budget. Trees deeper than this are rejected
// with `ErrorCode::ProofTooLong` before any keccak work happens.
pub const MAX_PROOF_LEN: usize = 32;

// Switchboard On-Demand mainnet/devnet program ID. Single canonical address
// across clusters per Switchboard convention (D-073). Used by
// `settle_draw_*::handler` to assert that the `randomness_account` is owned
// by Switchboard before the raw-bytes parser runs — defense-in-depth on top
// of the 8-byte discriminator check (D-035).
pub const SWITCHBOARD_PROGRAM_ID: Pubkey =
    anchor_lang::pubkey!("SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv");
