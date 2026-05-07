use anchor_lang::prelude::*;

#[error_code]
pub enum ErrorCode {
    #[msg("Caller is not the program upgrade authority")]
    Unauthorized,
    #[msg("Invalid pool type — must be 0..=3 (Weekly/Biweekly/Triweekly/Monthly)")]
    InvalidPoolType,
    #[msg("Close time must be strictly in the future")]
    InvalidCloseTime,
}
