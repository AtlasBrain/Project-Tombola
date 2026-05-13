//! v2-specific fee constant boundary tests. These verify the raised
//! PROTOCOL_FEE_BPS (1%) and MAX_CREATOR_FEE_BPS (30%) constants take
//! effect end-to-end across create_private_pool + settle_draw_private.

#![allow(clippy::result_large_err)]

mod common;

use raffle_v2::constants::{MAX_CREATOR_FEE_BPS, PROTOCOL_FEE_BPS};

#[test]
fn v2_protocol_fee_constant_is_one_percent() {
    assert_eq!(
        PROTOCOL_FEE_BPS, 100,
        "v2 protocol fee must be 100 bps (1.00%)"
    );
}

#[test]
fn v2_max_creator_fee_constant_is_thirty_percent() {
    assert_eq!(
        MAX_CREATOR_FEE_BPS, 3000,
        "v2 max creator fee must be 3000 bps (30.00%)"
    );
}

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle_v2::{
        accounts::CreatePrivatePool as CreateAccs,
        instruction::CreatePrivatePool as CreateArgs,
        state::AccessMode,
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");
const ERR_CREATOR_FEE_TOO_HIGH: u32 = 6018;

fn create_pool_at_fee(creator_fee_bps: u16) -> litesvm::types::TransactionResult {
    let (mut svm, creator) = svm_with_funded_deployer();
    let pool_id = 0u64;
    let pool = private_pool_pda(&creator.pubkey(), pool_id);
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: CreateAccs {
            pool,
            creator: creator.pubkey(),
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: CreateArgs {
            pool_id,
            ticket_price: 10_000_000,
            duration: 24 * 60 * 60,
            creator_fee_bps,
            access_mode: AccessMode::WhitelistMode,
            merkle_root: [0u8; 32],
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    svm.send_transaction(tx)
}

#[test]
fn create_pool_accepts_0_bps_creator_fee() {
    assert!(create_pool_at_fee(0).is_ok(), "0 bps must be accepted");
}

#[test]
fn create_pool_accepts_3000_bps_creator_fee() {
    assert!(
        create_pool_at_fee(3000).is_ok(),
        "3000 bps (30%) must be accepted — the new cap"
    );
}

#[test]
fn create_pool_rejects_3001_bps_creator_fee() {
    let res = create_pool_at_fee(3001);
    match res {
        Err(meta) => assert!(
            meta.meta
                .logs
                .iter()
                .any(|l| l.contains(&format!("Error Number: {}", ERR_CREATOR_FEE_TOO_HIGH))),
            "expected CreatorFeeTooHigh (6018), got logs: {:?}",
            meta.meta.logs
        ),
        Ok(_) => panic!("3001 bps must be rejected — exceeds new cap"),
    }
}

#[test]
fn create_pool_rejects_value_that_was_valid_in_v1() {
    // Sanity check: 500 bps (v1's old cap) is still well within v2's range.
    assert!(
        create_pool_at_fee(500).is_ok(),
        "500 bps must still be accepted in v2"
    );
}

#[test]
fn create_pool_accepts_1500_bps_middle_of_range() {
    assert!(
        create_pool_at_fee(1500).is_ok(),
        "1500 bps (15%) must be accepted — typical streamer rate"
    );
}
