// Suppresses a clippy false-positive emitted by Anchor's `#[program]` macro
// expansion (an `Err`-returning generated dispatch wrapper that clippy can't
// statically prove returns). Crate-scoped because the warning fires on the
// macro line itself; narrower `#[allow]` annotations on the `#[program]` mod
// don't reach into the expansion.
#![allow(clippy::diverging_sub_expression)]

pub mod constants;
pub mod error;
pub mod instructions;
pub mod merkle;
pub mod state;
pub mod vrf;

use anchor_lang::prelude::*;

// Make the Account-context structs publicly available at crate root so
// clients (and the `#[program]` macro's generated code) can reference them.
// The `__client_accounts_*` helper modules are pub(crate)-only — we bring
// them into scope with a private `use` so the macro can find them at
// `crate::__client_accounts_*` without re-exporting them externally.
pub use instructions::buy_ticket_private::BuyTicketPrivate;
pub use instructions::buy_ticket_public::BuyTicketPublic;
pub use instructions::buy_ticket_public_mode::BuyTicketPublicMode;
pub use instructions::close_empty_private_pool::CloseEmptyPrivatePool;
pub use instructions::commit_draw_private::CommitDrawPrivate;
pub use instructions::commit_draw_public::CommitDrawPublic;
pub use instructions::create_private_pool::CreatePrivatePool;
pub use instructions::initialize_protocol::InitializeProtocol;
pub use instructions::initialize_public_pool::InitializePublicPool;
pub use instructions::redeem_invite_code::{RedeemInviteCodeOneTicket, RedeemInviteCodeWhitelist};
pub use instructions::reopen_public_pool::ReopenPublicPool;
pub use instructions::retry_draw_public::RetryDrawPublic;
pub use instructions::settle_draw_private::SettleDrawPrivate;
pub use instructions::settle_draw_public::SettleDrawPublic;
pub use instructions::void_invite_code::VoidInviteCode;

#[allow(unused_imports)]
use instructions::buy_ticket_private::__client_accounts_buy_ticket_private;
#[allow(unused_imports)]
use instructions::buy_ticket_public::__client_accounts_buy_ticket_public;
#[allow(unused_imports)]
use instructions::buy_ticket_public_mode::__client_accounts_buy_ticket_public_mode;
#[allow(unused_imports)]
use instructions::close_empty_private_pool::__client_accounts_close_empty_private_pool;
#[allow(unused_imports)]
use instructions::commit_draw_private::__client_accounts_commit_draw_private;
#[allow(unused_imports)]
use instructions::commit_draw_public::__client_accounts_commit_draw_public;
#[allow(unused_imports)]
use instructions::create_private_pool::__client_accounts_create_private_pool;
#[allow(unused_imports)]
use instructions::initialize_protocol::__client_accounts_initialize_protocol;
#[allow(unused_imports)]
use instructions::initialize_public_pool::__client_accounts_initialize_public_pool;
#[allow(unused_imports)]
use instructions::redeem_invite_code::{
    __client_accounts_redeem_invite_code_one_ticket, __client_accounts_redeem_invite_code_whitelist,
};
#[allow(unused_imports)]
use instructions::reopen_public_pool::__client_accounts_reopen_public_pool;
#[allow(unused_imports)]
use instructions::retry_draw_public::__client_accounts_retry_draw_public;
#[allow(unused_imports)]
use instructions::settle_draw_private::__client_accounts_settle_draw_private;
#[allow(unused_imports)]
use instructions::settle_draw_public::__client_accounts_settle_draw_public;
#[allow(unused_imports)]
use instructions::void_invite_code::__client_accounts_void_invite_code;

pub use constants::*;
pub use state::*;

declare_id!("AVbducCFnioqM8j8S6DVe6xK3DS79Bf7ciVVv8d37XLQ");

#[program]
pub mod raffle_v2 {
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

    /// Commits a public-pool round to a Switchboard randomness draw. Must be
    /// bundled by the client with `Switchboard.commitIx(queue)` in the same
    /// transaction. Permissionless. Spec calls this `request_draw_public`
    /// (line 207) — renamed per D-031.
    pub fn commit_draw_public(
        ctx: Context<CommitDrawPublic>,
        pool_type: u8,
        round: u64,
    ) -> Result<()> {
        super::instructions::commit_draw_public::handler(ctx, pool_type, round)
    }

    /// Reveals the random value, picks the winner, transfers the winner's
    /// 99.5% share + the treasury's `protocol_fee - vrf_paid` share, and
    /// transitions the pool to Resolved. Permissionless. Spec calls this
    /// `fulfill_draw_public` (line 207) — renamed per D-031.
    pub fn settle_draw_public(
        ctx: Context<SettleDrawPublic>,
        pool_type: u8,
        round: u64,
    ) -> Result<()> {
        super::instructions::settle_draw_public::handler(ctx, pool_type, round)
    }

    /// Resets a pool stuck in `AwaitingVrf` back to `Open` so a new
    /// `commit_draw_public` can run. Callable only after
    /// `RETRY_TIMEOUT_SECS` (1 hour, D-033) has elapsed past `close_time`.
    /// Permissionless.
    pub fn retry_draw_public(
        ctx: Context<RetryDrawPublic>,
        pool_type: u8,
        round: u64,
    ) -> Result<()> {
        super::instructions::retry_draw_public::handler(ctx, pool_type, round)
    }

    /// After a round is `Resolved`, opens the next round (round N+1) for the
    /// same pool type with `close_time = previous.close_time + duration`.
    /// Increments the per-pool-type round counter. Permissionless.
    pub fn reopen_public_pool(ctx: Context<ReopenPublicPool>, pool_type: u8) -> Result<()> {
        super::instructions::reopen_public_pool::handler(ctx, pool_type)
    }

    /// Permissionless creation of a private (invite-coded) pool. Single-round
    /// only — does not auto-reopen. Validates duration ∈ [1h, 90d] and
    /// creator_fee_bps ≤ 500.
    pub fn create_private_pool(
        ctx: Context<CreatePrivatePool>,
        pool_id: u64,
        ticket_price: u64,
        duration: i64,
        creator_fee_bps: u16,
        access_mode: crate::state::AccessMode,
        merkle_root: [u8; 32],
    ) -> Result<()> {
        super::instructions::create_private_pool::handler(
            ctx,
            pool_id,
            ticket_price,
            duration,
            creator_fee_bps,
            access_mode,
            merkle_root,
        )
    }

    /// Redeems an invite code on a `WhitelistMode` private pool. Creates the
    /// `RedeemedCode` (replay guard) and `Whitelisted` PDAs. Buyer pays only
    /// rent; tickets are bought separately via `buy_ticket_private`.
    pub fn redeem_invite_code_whitelist(
        ctx: Context<RedeemInviteCodeWhitelist>,
        code: Vec<u8>,
        proof: Vec<[u8; 32]>,
    ) -> Result<()> {
        super::instructions::redeem_invite_code::handler_whitelist(ctx, code, proof)
    }

    /// Redeems an invite code on a `OneCodePerTicket` private pool. Creates
    /// the `RedeemedCode` PDA AND mints exactly one ticket atomically: a
    /// fresh `TicketBatch` is created and `ticket_price` lamports flow from
    /// buyer to pool.
    pub fn redeem_invite_code_one_ticket(
        ctx: Context<RedeemInviteCodeOneTicket>,
        code: Vec<u8>,
        proof: Vec<[u8; 32]>,
    ) -> Result<()> {
        super::instructions::redeem_invite_code::handler_one_ticket(ctx, code, proof)
    }

    /// Buys `quantity` tickets in a `WhitelistMode` private pool. Requires
    /// the buyer to have a `Whitelisted` PDA from a prior
    /// `redeem_invite_code_whitelist` call. Same per-purchase TicketBatch
    /// model as the public flow (D-025).
    pub fn buy_ticket_private(ctx: Context<BuyTicketPrivate>, quantity: u64) -> Result<()> {
        super::instructions::buy_ticket_private::handler(ctx, quantity)
    }

    /// v2.1 addition: permissionless buy in a PublicMode private pool. No
    /// Whitelisted PDA required. Same fee math + TicketBatch model as
    /// buy_ticket_private.
    pub fn buy_ticket_public_mode(ctx: Context<BuyTicketPublicMode>, quantity: u64) -> Result<()> {
        super::instructions::buy_ticket_public_mode::handler(ctx, quantity)
    }

    /// Commits a private-pool round to a Switchboard randomness draw. Same
    /// commit/reveal mechanics as `commit_draw_public`. Permissionless.
    pub fn commit_draw_private(ctx: Context<CommitDrawPrivate>) -> Result<()> {
        super::instructions::commit_draw_private::handler(ctx)
    }

    /// Reveals + pays out a private-pool draw with the three-way split:
    /// winner share = pot − protocol_fee − creator_fee, treasury share =
    /// protocol_fee − vrf_paid, creator share = pot * creator_fee_bps /
    /// 10000. Permissionless.
    pub fn settle_draw_private(ctx: Context<SettleDrawPrivate>) -> Result<()> {
        super::instructions::settle_draw_private::handler(ctx)
    }

    /// Creator-only. Closes a zero-ticket private pool PDA and refunds the
    /// rent to the creator (spec line 105).
    pub fn close_empty_private_pool(ctx: Context<CloseEmptyPrivatePool>) -> Result<()> {
        super::instructions::close_empty_private_pool::handler(ctx)
    }

    /// v2 addition: creator-only burn of an unredeemed invite code. Creates the
    /// RedeemedCode PDA with a sentinel `Pubkey::default()` redeemer so the code
    /// can never be redeemed by a real wallet. Pool must be in `Open` state.
    pub fn void_invite_code(
        ctx: Context<VoidInviteCode>,
        code: Vec<u8>,
        proof: Vec<[u8; 32]>,
    ) -> Result<()> {
        super::instructions::void_invite_code::handler(ctx, code, proof)
    }
}
