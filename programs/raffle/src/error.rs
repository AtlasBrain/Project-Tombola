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
}
