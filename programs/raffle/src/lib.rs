// Suppresses a clippy false-positive emitted by Anchor's `#[program]` macro
// expansion (an `Err`-returning generated dispatch wrapper that clippy can't
// statically prove returns). Crate-scoped because the warning fires on the
// macro line itself; narrower `#[allow]` annotations on the `#[program]` mod
// don't reach into the expansion.
#![allow(clippy::diverging_sub_expression)]

pub mod constants;
pub mod error;
pub mod instructions;
pub mod state;

use anchor_lang::prelude::*;

// Make the Account-context structs publicly available at crate root so
// clients (and the `#[program]` macro's generated code) can reference them.
// The `__client_accounts_*` helper modules are pub(crate)-only — we bring
// them into scope with a private `use` so the macro can find them at
// `crate::__client_accounts_*` without re-exporting them externally.
pub use instructions::buy_ticket_public::BuyTicketPublic;
pub use instructions::initialize_protocol::InitializeProtocol;
pub use instructions::initialize_public_pool::InitializePublicPool;

#[allow(unused_imports)]
use instructions::buy_ticket_public::__client_accounts_buy_ticket_public;
#[allow(unused_imports)]
use instructions::initialize_protocol::__client_accounts_initialize_protocol;
#[allow(unused_imports)]
use instructions::initialize_public_pool::__client_accounts_initialize_public_pool;

pub use constants::*;
pub use state::*;

declare_id!("qWyk54XHmEaRhYCuuhoEPKSWRnucyiUiVJGZJFvZB1M");

#[program]
pub mod raffle {
    use super::*;

    /// One-time setup. Writes the global ProtocolConfig PDA. Caller must be
    /// the program's upgrade authority (verified by Anchor account constraints
    /// against the BPF Upgradeable Loader's ProgramData account).
    pub fn initialize_protocol(
        ctx: Context<InitializeProtocol>,
        treasury: Pubkey,
        vrf_oracle: Pubkey,
    ) -> Result<()> {
        super::instructions::initialize_protocol::handler(ctx, treasury, vrf_oracle)
    }

    /// Bootstraps round 1 for a public pool type, creating both its
    /// PoolTypeCounter (round=1) and the round 1 PublicPool PDA. Permissionless.
    pub fn initialize_public_pool(
        ctx: Context<InitializePublicPool>,
        pool_type: u8,
        first_close_time: i64,
    ) -> Result<()> {
        super::instructions::initialize_public_pool::handler(ctx, pool_type, first_close_time)
    }

    /// Buys `quantity` tickets in the given public pool round. Mints a fresh
    /// `TicketBatch` PDA holding the contiguous ID range, increments the
    /// pool's running totals, and transfers `quantity * ticket_price` lamports
    /// from buyer to pool. Permissionless aside from buyer being the signer.
    pub fn buy_ticket_public(
        ctx: Context<BuyTicketPublic>,
        pool_type: u8,
        round: u64,
        quantity: u64,
    ) -> Result<()> {
        super::instructions::buy_ticket_public::handler(ctx, pool_type, round, quantity)
    }
}
