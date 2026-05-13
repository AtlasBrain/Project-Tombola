//! Tests for Plan 1.5 Phase A: PublicMode variant + create_private_pool validation.
//!
//! Task 1: AccessMode::PublicMode variant exists and round-trips.
//! Task 3: create_private_pool enforces merkle_root == [0u8;32] for PublicMode.
//! Task 4: buy_ticket_public_mode happy path.
//! Task 5: buy_ticket_public_mode negative tests.

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle_v2::{
        accounts::BuyTicketPublicMode as BuyPublicAccs,
        accounts::CreatePrivatePool as CreateAccs,
        instruction::BuyTicketPublicMode as BuyPublicArgs,
        instruction::CreatePrivatePool as CreateArgs,
        state::{AccessMode, TicketBatch},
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
const ERR_POOL_NOT_IN_PUBLIC_MODE: u32 = 6026;
const ERR_ZERO_QUANTITY: u32 = 6005;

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

// ──────────────────────────────────────────────────────────────────────────────
// Helpers for buy_ticket_public_mode tests
// ──────────────────────────────────────────────────────────────────────────────

/// Sets up a funded SVM + a created pool with the given access_mode and
/// merkle_root. Returns (svm, creator, pool_pda).
fn setup_pool(
    access_mode: AccessMode,
    merkle_root: [u8; 32],
) -> (litesvm::LiteSVM, Keypair, Pubkey) {
    let (mut svm, creator) = svm_with_funded_deployer();
    create(&mut svm, &creator, 42, access_mode, merkle_root)
        .expect("setup_pool: create must succeed");
    let pool = private_pool_pda(&creator.pubkey(), 42);
    (svm, creator, pool)
}

fn buy_public_mode_ix(
    pool: Pubkey,
    buyer: &Keypair,
    first_ticket_id: u64,
    quantity: u64,
) -> Instruction {
    let ticket_batch = batch_pda(&pool, first_ticket_id);
    Instruction {
        program_id: PROGRAM_ID,
        accounts: BuyPublicAccs {
            pool,
            ticket_batch,
            buyer: buyer.pubkey(),
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: BuyPublicArgs { quantity }.data(),
    }
}

// ──────────────────────────────────────────────────────────────────────────────
// Task 4: buy_ticket_public_mode happy path
// ──────────────────────────────────────────────────────────────────────────────

#[test]
fn anyone_can_buy_in_public_mode() {
    let (mut svm, _creator, pool) = setup_pool(AccessMode::PublicMode, [0u8; 32]);
    let buyer = fresh_funded_buyer(&mut svm, 1_000_000_000);

    let ix = buy_public_mode_ix(pool, &buyer, 0, 3);
    let msg = Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&buyer]).unwrap();
    svm.send_transaction(tx).expect("buy_ticket_public_mode");

    let ticket_batch = batch_pda(&pool, 0);
    let acc = svm.get_account(&ticket_batch).expect("batch exists");
    let batch: TicketBatch =
        anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice())
            .expect("decode TicketBatch");
    assert_eq!(batch.pool, pool);
    assert_eq!(batch.owner, buyer.pubkey());
    assert_eq!(batch.first_ticket_id, 0);
    assert_eq!(batch.last_ticket_id, 2);
}

// ──────────────────────────────────────────────────────────────────────────────
// Task 5: buy_ticket_public_mode negative tests
// ──────────────────────────────────────────────────────────────────────────────

/// buy_ticket_public_mode on a WhitelistMode pool must fail with
/// PoolNotInPublicMode (6026).
#[test]
fn buy_public_fails_on_whitelist_mode_pool() {
    let (mut svm, _creator, pool) = setup_pool(AccessMode::WhitelistMode, [42u8; 32]);
    let buyer = fresh_funded_buyer(&mut svm, 1_000_000_000);

    let ix = buy_public_mode_ix(pool, &buyer, 0, 1);
    let msg = Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&buyer]).unwrap();
    let result = svm.send_transaction(tx);
    assert!(
        fails_with_anchor_error(result, ERR_POOL_NOT_IN_PUBLIC_MODE),
        "expected PoolNotInPublicMode (6026) when buying on WhitelistMode pool",
    );
}

/// quantity == 0 must fail with ZeroQuantity (6005).
#[test]
fn buy_public_fails_with_zero_quantity() {
    let (mut svm, _creator, pool) = setup_pool(AccessMode::PublicMode, [0u8; 32]);
    let buyer = fresh_funded_buyer(&mut svm, 1_000_000_000);

    let ix = buy_public_mode_ix(pool, &buyer, 0, 0);
    let msg = Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&buyer]).unwrap();
    let result = svm.send_transaction(tx);
    assert!(
        fails_with_anchor_error(result, ERR_ZERO_QUANTITY),
        "expected ZeroQuantity (6005) for quantity=0",
    );
}

/// Two independent buyers in the same PublicMode pool each get their own
/// TicketBatch with contiguous, non-overlapping ticket IDs.
#[test]
fn buy_public_succeeds_for_multiple_buyers_independently() {
    let (mut svm, _creator, pool) = setup_pool(AccessMode::PublicMode, [0u8; 32]);

    let buyer_a = fresh_funded_buyer(&mut svm, 1_000_000_000);
    let buyer_b = fresh_funded_buyer(&mut svm, 1_000_000_000);

    // buyer_a buys 2 tickets (IDs 0..=1)
    let ix_a = buy_public_mode_ix(pool, &buyer_a, 0, 2);
    let msg =
        Message::new_with_blockhash(&[ix_a], Some(&buyer_a.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&buyer_a]).unwrap();
    svm.send_transaction(tx).expect("buyer_a buy");

    // buyer_b buys 3 tickets (IDs 2..=4)
    let ix_b = buy_public_mode_ix(pool, &buyer_b, 2, 3);
    let msg =
        Message::new_with_blockhash(&[ix_b], Some(&buyer_b.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&buyer_b]).unwrap();
    svm.send_transaction(tx).expect("buyer_b buy");

    let batch_a_addr = batch_pda(&pool, 0);
    let batch_b_addr = batch_pda(&pool, 2);

    let acc_a = svm.get_account(&batch_a_addr).expect("batch_a exists");
    let batch_a: TicketBatch =
        anchor_lang::AccountDeserialize::try_deserialize(&mut acc_a.data.as_slice())
            .expect("decode TicketBatch a");

    let acc_b = svm.get_account(&batch_b_addr).expect("batch_b exists");
    let batch_b: TicketBatch =
        anchor_lang::AccountDeserialize::try_deserialize(&mut acc_b.data.as_slice())
            .expect("decode TicketBatch b");

    assert_eq!(batch_a.owner, buyer_a.pubkey());
    assert_eq!(batch_a.first_ticket_id, 0);
    assert_eq!(batch_a.last_ticket_id, 1);

    assert_eq!(batch_b.owner, buyer_b.pubkey());
    assert_eq!(batch_b.first_ticket_id, 2);
    assert_eq!(batch_b.last_ticket_id, 4);
}
