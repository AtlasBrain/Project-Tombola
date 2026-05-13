//! Tests for Plan 1.5 Phase A: PublicMode variant + create_private_pool validation.
//!
//! Task 1: AccessMode::PublicMode variant exists and round-trips.
//! Task 3: create_private_pool enforces merkle_root == [0u8;32] for PublicMode.

#![allow(clippy::result_large_err)]

mod common;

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

const ERR_MERKLE_ROOT_MUST_BE_ZERO_FOR_PUBLIC: u32 = 6025;

// ──────────────────────────────────────────────────────────────────────────────
// Helpers
// ──────────────────────────────────────────────────────────────────────────────

fn fails_with_anchor_error(result: litesvm::types::TransactionResult, expected_code: u32) -> bool {
    match result {
        Ok(_) => false,
        Err(meta) => meta
            .meta
            .logs
            .iter()
            .any(|l| l.contains(&format!("Error Number: {}", expected_code))),
    }
}

#[allow(clippy::too_many_arguments)]
fn create(
    svm: &mut litesvm::LiteSVM,
    creator: &Keypair,
    pool_id: u64,
    access_mode: AccessMode,
    merkle_root: [u8; 32],
) -> litesvm::types::TransactionResult {
    let pool_pda = private_pool_pda(&creator.pubkey(), pool_id);
    let accs = CreateAccs {
        pool: pool_pda,
        creator: creator.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accs.to_account_metas(None),
        data: CreateArgs {
            pool_id,
            ticket_price: 10_000_000,
            duration: 2 * 60 * 60, // 2 hours
            creator_fee_bps: 100,
            access_mode,
            merkle_root,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[creator]).unwrap();
    svm.send_transaction(tx)
}

fn read_private_pool(svm: &litesvm::LiteSVM, addr: Pubkey) -> raffle_v2::PrivatePool {
    let acc = svm.get_account(&addr).expect("pool exists");
    anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
}

// ──────────────────────────────────────────────────────────────────────────────
// Task 1: PublicMode variant exists
// ──────────────────────────────────────────────────────────────────────────────

/// Confirm the AccessMode::PublicMode variant exists and discriminates
/// correctly from the other two variants.
#[test]
fn access_mode_public_mode_variant_exists() {
    assert_ne!(AccessMode::PublicMode, AccessMode::WhitelistMode);
    assert_ne!(AccessMode::PublicMode, AccessMode::OneCodePerTicket);
    // Verify Clone + Copy: bind to a variable and use twice.
    let mode = AccessMode::PublicMode;
    let _ = mode;
    let _ = mode;
}

// ──────────────────────────────────────────────────────────────────────────────
// Task 3: create_private_pool merkle_root validation for PublicMode
// ──────────────────────────────────────────────────────────────────────────────

/// Creating a PublicMode pool with all-zero merkle_root must succeed.
#[test]
fn create_public_mode_pool_with_zero_root_succeeds() {
    let (mut svm, creator) = svm_with_funded_deployer();
    create(&mut svm, &creator, 1, AccessMode::PublicMode, [0u8; 32])
        .expect("PublicMode + zero root must succeed");

    let p = read_private_pool(&svm, private_pool_pda(&creator.pubkey(), 1));
    assert_eq!(p.access_mode, AccessMode::PublicMode);
    assert_eq!(p.merkle_root, [0u8; 32]);
}

/// Creating a PublicMode pool with a non-zero merkle_root must be rejected
/// with MerkleRootMustBeZeroForPublic (6025).
#[test]
fn create_public_mode_pool_with_nonzero_root_rejects() {
    let (mut svm, creator) = svm_with_funded_deployer();
    let result = create(&mut svm, &creator, 2, AccessMode::PublicMode, [1u8; 32]);
    assert!(
        fails_with_anchor_error(result, ERR_MERKLE_ROOT_MUST_BE_ZERO_FOR_PUBLIC),
        "expected MerkleRootMustBeZeroForPublic (6025) for PublicMode + non-zero root",
    );
}

/// WhitelistMode with a non-zero merkle_root must continue to work (regression).
#[test]
fn create_whitelist_mode_with_nonzero_root_still_works() {
    let (mut svm, creator) = svm_with_funded_deployer();
    create(&mut svm, &creator, 3, AccessMode::WhitelistMode, [42u8; 32])
        .expect("WhitelistMode + non-zero root must succeed");

    let p = read_private_pool(&svm, private_pool_pda(&creator.pubkey(), 3));
    assert_eq!(p.access_mode, AccessMode::WhitelistMode);
    assert_eq!(p.merkle_root, [42u8; 32]);
}
