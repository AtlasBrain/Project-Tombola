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

// PDA seed prefixes. Each seed is referenced by exactly one account type so
// renaming here is the canonical way to bump the PDA layout.
pub const CONFIG_SEED: &[u8] = b"config";
pub const COUNTER_SEED: &[u8] = b"counter";
pub const PUBLIC_POOL_SEED: &[u8] = b"public_pool";
pub const BATCH_SEED: &[u8] = b"batch";
