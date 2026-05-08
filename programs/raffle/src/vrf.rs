//! Inline raw-bytes parsing of Switchboard On-Demand `RandomnessAccountData`.
//!
//! We intentionally do NOT depend on the `switchboard-on-demand` crate at
//! runtime — its `solana-v3` feature transitively pulls `getrandom 0.3` which
//! does not compile on the Solana SBF target without `--cfg
//! getrandom_backend="custom"` rustflags and a custom backend implementation
//! (see DESIGN_DECISIONS.md D-035).
//!
//! Instead, we hardcode the public protocol layout. Drift risk is mitigated
//! by:
//!   - the layout is stable across Switchboard On-Demand 0.10.x and the
//!     account is owned by Switchboard's mainnet/devnet program (8-byte
//!     discriminator validates the type),
//!   - the step-11 devnet smoke test runs against real Switchboard.
//!
//! Layout (`RandomnessAccountData`, total 400 bytes data + 8-byte discriminator):
//!     0..8     : discriminator [10, 66, 229, 135, 220, 239, 217, 114]
//!     8..40    : authority Pubkey
//!     40..72   : queue Pubkey
//!     72..104  : seed_slothash [u8; 32]
//!     104..112 : seed_slot u64 LE
//!     112..144 : oracle Pubkey
//!     144..152 : reveal_slot u64 LE
//!     152..184 : value [u8; 32]
//!     184..280 : _ebuf2 [u8; 96]
//!     280..408 : _ebuf1 [u8; 128]

use anchor_lang::prelude::*;

use crate::error::ErrorCode;

pub const SB_RANDOMNESS_DISCRIMINATOR: [u8; 8] = [10, 66, 229, 135, 220, 239, 217, 114];
pub const SB_RANDOMNESS_DATA_LEN: usize = 408;
const SEED_SLOT_OFFSET: usize = 104;
const REVEAL_SLOT_OFFSET: usize = 144;
const VALUE_OFFSET: usize = 152;
const VALUE_LEN: usize = 32;

/// Validates that an account is a Switchboard `RandomnessAccountData` of the
/// expected length and discriminator. Called from `commit_draw_*` BEFORE
/// binding the pool to it (D-066) so a griefer can't lock a pool in
/// `AwaitingVrf` by passing a garbage account. Without this check, settle
/// would reject the same account at reveal time but the pool's state would
/// already be `AwaitingVrf`, requiring `retry_draw_*` to recover (and for
/// private pools, where retry doesn't exist, the pot would be permanently
/// locked).
pub fn validate_randomness_account(randomness_account: &AccountInfo) -> Result<()> {
    let data = randomness_account.try_borrow_data()?;
    require!(
        data.len() >= SB_RANDOMNESS_DATA_LEN,
        ErrorCode::InvalidRandomnessAccount
    );
    require!(
        data[..8] == SB_RANDOMNESS_DISCRIMINATOR,
        ErrorCode::InvalidRandomnessAccount
    );
    Ok(())
}

/// Returns the 32-byte random `value` from the account if and only if it has
/// been revealed at the current slot. Mirrors
/// `switchboard_on_demand::RandomnessAccountData::get_value(clock.slot)`'s
/// strict equality semantics — the value is fresh only in the slot it was
/// written, after that the call must fail.
pub fn read_revealed_value(randomness_account: &AccountInfo, clock_slot: u64) -> Result<[u8; 32]> {
    let data = randomness_account.try_borrow_data()?;
    require!(
        data.len() >= SB_RANDOMNESS_DATA_LEN,
        ErrorCode::InvalidRandomnessAccount
    );
    require!(
        data[..8] == SB_RANDOMNESS_DISCRIMINATOR,
        ErrorCode::InvalidRandomnessAccount
    );

    let reveal_slot = u64::from_le_bytes(
        data[REVEAL_SLOT_OFFSET..REVEAL_SLOT_OFFSET + 8]
            .try_into()
            .map_err(|_| ErrorCode::InvalidRandomnessAccount)?,
    );
    require!(clock_slot == reveal_slot, ErrorCode::RandomnessNotReady);

    let mut value = [0u8; VALUE_LEN];
    value.copy_from_slice(&data[VALUE_OFFSET..VALUE_OFFSET + VALUE_LEN]);
    Ok(value)
}

/// Returns the `seed_slot` field. Used to assert commit-side slot bookkeeping
/// matches the on-chain randomness account.
pub fn read_seed_slot(randomness_account: &AccountInfo) -> Result<u64> {
    let data = randomness_account.try_borrow_data()?;
    require!(
        data.len() >= SB_RANDOMNESS_DATA_LEN,
        ErrorCode::InvalidRandomnessAccount
    );
    require!(
        data[..8] == SB_RANDOMNESS_DISCRIMINATOR,
        ErrorCode::InvalidRandomnessAccount
    );
    Ok(u64::from_le_bytes(
        data[SEED_SLOT_OFFSET..SEED_SLOT_OFFSET + 8]
            .try_into()
            .map_err(|_| ErrorCode::InvalidRandomnessAccount)?,
    ))
}
