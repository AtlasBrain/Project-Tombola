//! Step-2 tests for `initialize_public_pool`. Covers the happy path for the
//! Weekly pool type and two negative paths (invalid pool_type, close_time in
//! the past).
//!
//! `initialize_public_pool` is permissionless and does not require the
//! protocol to have been initialized first — it only creates per-pool-type
//! state.

// `litesvm::types::TransactionResult` carries a 200+ byte Err variant that
// clippy flags via `result_large_err`. We don't control LiteSVM's type, and
// boxing it in test helpers buys nothing. Suppressed at file scope.
#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::InitializePublicPool as InitializePublicPoolAccounts, constants::*,
        instruction::InitializePublicPool as InitializePublicPoolArgs, state::PoolState,
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const ERR_INVALID_POOL_TYPE: u32 = 6001;
const ERR_INVALID_CLOSE_TIME: u32 = 6002;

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

fn counter_pda(pool_type: u8) -> Pubkey {
    Pubkey::find_program_address(&[b"counter", &[pool_type]], &PROGRAM_ID).0
}

fn pool_pda(pool_type: u8, round: u64) -> Pubkey {
    Pubkey::find_program_address(
        &[b"public_pool", &[pool_type], &round.to_le_bytes()],
        &PROGRAM_ID,
    )
    .0
}

fn build_initialize_public_pool_ix(
    payer: &Keypair,
    pool_type: u8,
    first_close_time: i64,
) -> Instruction {
    // D-069 / MEDIUM-1: pool init requires upgrade authority. The test helper
    // installs the payer as the program's upgrade authority via
    // `svm_with_upgrade_authority`, so passing the payer is correct.
    let accounts = InitializePublicPoolAccounts {
        counter: counter_pda(pool_type),
        pool: pool_pda(pool_type, 1),
        payer: payer.pubkey(),
        program: PROGRAM_ID,
        program_data: programdata_address(&PROGRAM_ID),
        system_program: solana_pubkey::pubkey!("11111111111111111111111111111111"),
    };
    Instruction {
        program_id: PROGRAM_ID,
        accounts: accounts.to_account_metas(None),
        data: InitializePublicPoolArgs {
            pool_type,
            first_close_time,
        }
        .data(),
    }
}

fn send_init_public_pool(
    svm: &mut litesvm::LiteSVM,
    payer: &Keypair,
    pool_type: u8,
    first_close_time: i64,
) -> litesvm::types::TransactionResult {
    let ix = build_initialize_public_pool_ix(payer, pool_type, first_close_time);
    let msg = Message::new_with_blockhash(&[ix], Some(&payer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[payer]).unwrap();
    svm.send_transaction(tx)
}

/// Read the on-chain Clock sysvar's unix_timestamp via LiteSVM's sysvar API.
fn current_unix_timestamp(svm: &litesvm::LiteSVM) -> i64 {
    svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>()
        .unix_timestamp
}

#[test]
fn initialize_public_pool_weekly_creates_counter_and_round_one() {
    let (mut svm, payer) = svm_with_funded_deployer();
    let close_time = current_unix_timestamp(&svm) + DURATION_WEEKLY;

    send_init_public_pool(&mut svm, &payer, POOL_TYPE_WEEKLY, close_time)
        .expect("init weekly pool succeeds");

    // Counter
    let counter_acc = svm.get_account(&counter_pda(POOL_TYPE_WEEKLY)).unwrap();
    let counter: raffle::PoolTypeCounter =
        anchor_lang::AccountDeserialize::try_deserialize(&mut counter_acc.data.as_slice()).unwrap();
    assert_eq!(counter.pool_type, POOL_TYPE_WEEKLY);
    assert_eq!(counter.current_round, 1);

    // Round 1 pool
    let pool_acc = svm.get_account(&pool_pda(POOL_TYPE_WEEKLY, 1)).unwrap();
    let pool: raffle::PublicPool =
        anchor_lang::AccountDeserialize::try_deserialize(&mut pool_acc.data.as_slice()).unwrap();
    assert_eq!(pool.pool_type, POOL_TYPE_WEEKLY);
    assert_eq!(pool.round_number, 1);
    assert_eq!(pool.close_time, close_time);
    assert!(
        pool.open_time > 0,
        "open_time must be set from Clock sysvar"
    );
    assert!(
        pool.open_time < close_time,
        "open_time must precede close_time"
    );
    assert_eq!(
        pool.ticket_price, TICKET_PRICE_LAMPORTS,
        "ticket price must lock to spec value"
    );
    assert_eq!(pool.total_tickets, 0, "fresh pool has no tickets");
    assert_eq!(pool.total_pot, 0, "fresh pool has no pot");
    assert_eq!(pool.state, PoolState::Open);
    assert_eq!(pool.winning_ticket, None);
    assert_eq!(pool.winner, None);
    assert_eq!(pool.vrf_request, None);
}

#[test]
fn initialize_public_pool_rejects_invalid_pool_type() {
    let (mut svm, payer) = svm_with_funded_deployer();
    let close_time = current_unix_timestamp(&svm) + DURATION_WEEKLY;

    // pool_type 4 is out of range (0..=3 valid).
    let result = send_init_public_pool(&mut svm, &payer, 4, close_time);
    assert!(
        fails_with_anchor_error(result, ERR_INVALID_POOL_TYPE),
        "expected InvalidPoolType (code {}) for pool_type=4",
        ERR_INVALID_POOL_TYPE,
    );
}

#[test]
fn initialize_public_pool_rejects_close_time_in_past() {
    let (mut svm, payer) = svm_with_funded_deployer();
    // close_time = now - 1 second → must reject.
    let close_time = current_unix_timestamp(&svm) - 1;

    let result = send_init_public_pool(&mut svm, &payer, POOL_TYPE_WEEKLY, close_time);
    assert!(
        fails_with_anchor_error(result, ERR_INVALID_CLOSE_TIME),
        "expected InvalidCloseTime (code {}) for past close_time",
        ERR_INVALID_CLOSE_TIME,
    );
}
