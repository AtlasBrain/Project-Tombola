use anchor_lang::prelude::*;

use crate::constants::*;
use crate::error::ErrorCode;
use crate::state::ProtocolConfig;

#[derive(Accounts)]
pub struct InitializeProtocol<'info> {
    #[account(
        init,
        payer = deployer,
        space = 8 + ProtocolConfig::INIT_SPACE,
        seeds = [CONFIG_SEED],
        bump,
    )]
    pub config: Account<'info, ProtocolConfig>,

    /// Must be the program's upgrade authority. Spec § Security requirements
    /// — "no authority/admin keys with pool-mutation power". The deploy
    /// authority's only on-chain power is calling this single instruction
    /// once at deploy time; the `init` constraint prevents replay.
    #[account(mut)]
    pub deployer: Signer<'info>,

    /// The Raffle program's own account, used to derive its programdata
    /// address and verify it matches `program_data` below.
    pub program: Program<'info, crate::program::RaffleV2>,

    /// The BPF-Upgradeable-Loader-owned ProgramData account. Anchor checks
    /// the discriminator + ownership; we further constrain that its
    /// `upgrade_authority_address` equals `deployer.key()`.
    #[account(
        constraint = program.programdata_address()? == Some(program_data.key()) @ ErrorCode::Unauthorized,
        constraint = program_data.upgrade_authority_address == Some(deployer.key()) @ ErrorCode::Unauthorized,
    )]
    pub program_data: Account<'info, ProgramData>,

    pub system_program: Program<'info, System>,
}

pub fn handler(
    ctx: Context<InitializeProtocol>,
    treasury: Pubkey,
    vrf_oracle: Pubkey,
) -> Result<()> {
    let config = &mut ctx.accounts.config;
    config.treasury = treasury;
    config.protocol_fee_bps = PROTOCOL_FEE_BPS;
    config.max_creator_fee_bps = MAX_CREATOR_FEE_BPS;
    config.vrf_oracle = vrf_oracle;
    config.bump = ctx.bumps.config;
    Ok(())
}
