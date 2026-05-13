use anchor_lang::prelude::*;

#[error_code]
pub enum ErrorCode {
    // ----- step 2 -----
    #[msg("Caller is not the program upgrade authority")]
    Unauthorized, // 6000
    #[msg("Invalid pool type — must be 0..=3 (Weekly/Biweekly/Triweekly/Monthly)")]
    InvalidPoolType, // 6001
    #[msg("Close time must be strictly in the future")]
    InvalidCloseTime, // 6002

    // ----- step 3 -----
    #[msg("Pool is not in the Open state")]
    PoolNotOpen, // 6003
    #[msg("Pool's close time has passed; ticket sales are over")]
    PoolClosed, // 6004
    #[msg("Ticket purchase quantity must be at least 1")]
    ZeroQuantity, // 6005
    #[msg("Arithmetic overflow")]
    Overflow, // 6006

    // ----- step 4 -----
    #[msg("Pool's close_time has not yet passed")]
    PoolNotClosed, // 6007
    #[msg("Pool is not in AwaitingVrf state")]
    PoolNotAwaitingVrf, // 6008
    #[msg("Provided randomness account does not match the one stored at commit time")]
    RandomnessAccountMismatch, // 6009
    #[msg("Switchboard randomness account is malformed or has wrong discriminator")]
    InvalidRandomnessAccount, // 6010
    #[msg("Randomness is not yet revealed for this slot")]
    RandomnessNotReady, // 6011
    #[msg("Provided winning batch does not contain the winning ticket id")]
    WrongWinningBatch, // 6012
    #[msg("Retry timeout has not elapsed since close_time")]
    RetryNotElapsed, // 6013
    #[msg("Treasury account does not match ProtocolConfig.treasury")]
    TreasuryMismatch, // 6014

    // ----- step 5 -----
    #[msg("Previous round must be in Resolved state before reopen")]
    PreviousRoundNotResolved, // 6015

    // ----- step 8 -----
    #[msg("Private pool duration is below the minimum (1 hour)")]
    DurationTooShort, // 6016
    #[msg("Private pool duration exceeds the maximum (90 days)")]
    DurationTooLong, // 6017
    #[msg("Creator fee exceeds the protocol cap (500 bps = 5%)")]
    CreatorFeeTooHigh, // 6018
    #[msg("Ticket price must be greater than zero")]
    InvalidTicketPrice, // 6019

    // ----- step 9 -----
    #[msg("Merkle proof did not reconstruct the pool's stored root")]
    InvalidMerkleProof, // 6020
    #[msg("Instruction does not match the pool's access mode")]
    WrongAccessMode, // 6021

    // ----- step 10 -----
    #[msg("close_empty_private_pool requires total_tickets == 0")]
    NonEmptyPool, // 6022

    // ----- post-audit C-2 (D-072) -----
    #[msg("Randomness account's seed_slot is older than the pool's commit_slot")]
    StaleRandomness, // 6023

    // ----- post-audit important findings (D-073) -----
    #[msg("Merkle proof length exceeds MAX_PROOF_LEN (32)")]
    ProofTooLong, // 6024
    #[msg("close_empty_private_pool requires Open+past-close OR Resolved state")]
    InvalidCloseState, // 6025
    #[msg("Randomness account owner is not the Switchboard On-Demand program")]
    RandomnessAccountWrongOwner, // 6026
}
