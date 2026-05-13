//! Step-8 tests for `create_private_pool`. Cover:
//!   - happy path: all creator-supplied fields written to the PDA, state =
//!     Open, close_time = now + duration
//!   - duration < MIN_PRIVATE_DURATION_SECS (1h) → DurationTooShort
//!   - duration > MAX_PRIVATE_DURATION_SECS (90d) → DurationTooLong
//!   - creator_fee_bps > 3000 → CreatorFeeTooHigh
//!   - ticket_price = 0 → InvalidTicketPrice
//!   - duplicate (creator, pool_id) → Anchor `init` constraint catches it

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle_v2::{
        accounts::CreatePrivatePool as CreateAccs,
        constants::{MAX_PRIVATE_DURATION_SECS, MIN_PRIVATE_DURATION_SECS},
        instruction::CreatePrivatePool as CreateArgs,
        state::{AccessMode, PoolState},
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const ERR_DURATION_TOO_SHORT: u32 = 6016;
const ERR_DURATION_TOO_LONG: u32 = 6017;
const ERR_CREATOR_FEE_TOO_HIGH: u32 = 6018;
const ERR_INVALID_TICKET_PRICE: u32 = 6019;

const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");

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

fn private_pool_pda(creator: &Pubkey, pool_id: u64) -> Pubkey {
    Pubkey::find_program_address(
        &[b"private_pool", creator.as_ref(), &pool_id.to_le_bytes()],
        &PROGRAM_ID,
    )
    .0
}

#[allow(clippy::too_many_arguments)]
fn create(
    svm: &mut litesvm::LiteSVM,
    creator: &Keypair,
    pool_id: u64,
    ticket_price: u64,
    duration: i64,
    creator_fee_bps: u16,
    access_mode: AccessMode,
    merkle_root: [u8; 32],
) -> litesvm::types::TransactionResult {
    let accs = CreateAccs {
        pool: private_pool_pda(&creator.pubkey(), pool_id),
        creator: creator.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accs.to_account_metas(None),
        data: CreateArgs {
            pool_id,
            ticket_price,
            duration,
            creator_fee_bps,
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

const SAMPLE_ROOT: [u8; 32] = [42u8; 32];

#[test]
fn create_private_pool_writes_all_creator_supplied_fields() {
    let (mut svm, creator) = svm_with_funded_deployer();

    let ticket_price = 50_000_000u64; // 0.05 SOL — different from public pools
    let duration = 24 * 60 * 60; // 1 day
    let fee = 250u16; // 2.5%
    create(
        &mut svm,
        &creator,
        0,
        ticket_price,
        duration,
        fee,
        AccessMode::WhitelistMode,
        SAMPLE_ROOT,
    )
    .expect("create succeeds");

    let p = read_private_pool(&svm, private_pool_pda(&creator.pubkey(), 0));
    assert_eq!(p.creator, creator.pubkey());
    assert_eq!(p.pool_id, 0);
    assert_eq!(p.ticket_price, ticket_price);
    assert_eq!(p.creator_fee_bps, fee);
    assert_eq!(p.access_mode, AccessMode::WhitelistMode);
    assert_eq!(p.merkle_root, SAMPLE_ROOT);
    assert_eq!(p.state, PoolState::Open);
    assert_eq!(p.total_tickets, 0);
    assert_eq!(p.total_pot, 0);
    assert_eq!(p.winning_ticket, None);
    assert_eq!(p.winner, None);
    assert_eq!(p.vrf_request, None);
    assert_eq!(p.vrf_paid, 0);
    assert_eq!(p.commit_slot, 0);
    assert!(p.open_time > 0, "open_time set from clock");
    assert_eq!(
        p.close_time,
        p.open_time + duration,
        "close_time = open_time + duration"
    );
}

#[test]
fn create_private_pool_with_one_code_per_ticket_mode_round_trips() {
    let (mut svm, creator) = svm_with_funded_deployer();
    create(
        &mut svm,
        &creator,
        7,
        10_000_000,
        2 * 60 * 60, // 2h
        100,
        AccessMode::OneCodePerTicket,
        SAMPLE_ROOT,
    )
    .expect("create succeeds");
    let p = read_private_pool(&svm, private_pool_pda(&creator.pubkey(), 7));
    assert_eq!(p.access_mode, AccessMode::OneCodePerTicket);
    assert_eq!(p.pool_id, 7, "creator-supplied pool_id is honored");
}

#[test]
fn create_private_pool_with_duration_below_one_hour_fails() {
    let (mut svm, creator) = svm_with_funded_deployer();
    let result = create(
        &mut svm,
        &creator,
        0,
        10_000_000,
        MIN_PRIVATE_DURATION_SECS - 1, // 1 second below minimum
        100,
        AccessMode::WhitelistMode,
        SAMPLE_ROOT,
    );
    assert!(
        fails_with_anchor_error(result, ERR_DURATION_TOO_SHORT),
        "expected DurationTooShort (code {}) for duration just below 1h",
        ERR_DURATION_TOO_SHORT,
    );
}

#[test]
fn create_private_pool_with_duration_above_ninety_days_fails() {
    let (mut svm, creator) = svm_with_funded_deployer();
    let result = create(
        &mut svm,
        &creator,
        0,
        10_000_000,
        MAX_PRIVATE_DURATION_SECS + 1, // 1 second over 90d
        100,
        AccessMode::WhitelistMode,
        SAMPLE_ROOT,
    );
    assert!(
        fails_with_anchor_error(result, ERR_DURATION_TOO_LONG),
        "expected DurationTooLong (code {}) for duration over 90d",
        ERR_DURATION_TOO_LONG,
    );
}

#[test]
fn create_private_pool_with_creator_fee_above_cap_fails() {
    let (mut svm, creator) = svm_with_funded_deployer();
    let result = create(
        &mut svm,
        &creator,
        0,
        10_000_000,
        24 * 60 * 60,
        3001, // one bp above the 3000 cap
        AccessMode::WhitelistMode,
        SAMPLE_ROOT,
    );
    assert!(
        fails_with_anchor_error(result, ERR_CREATOR_FEE_TOO_HIGH),
        "expected CreatorFeeTooHigh (code {}) for fee = 3001",
        ERR_CREATOR_FEE_TOO_HIGH,
    );
}

#[test]
fn create_private_pool_with_zero_ticket_price_fails() {
    let (mut svm, creator) = svm_with_funded_deployer();
    let result = create(
        &mut svm,
        &creator,
        0,
        0, // zero price
        24 * 60 * 60,
        100,
        AccessMode::WhitelistMode,
        SAMPLE_ROOT,
    );
    assert!(
        fails_with_anchor_error(result, ERR_INVALID_TICKET_PRICE),
        "expected InvalidTicketPrice (code {}) for ticket_price = 0",
        ERR_INVALID_TICKET_PRICE,
    );
}

#[test]
fn create_private_pool_duplicate_creator_pool_id_fails() {
    let (mut svm, creator) = svm_with_funded_deployer();
    create(
        &mut svm,
        &creator,
        0,
        10_000_000,
        24 * 60 * 60,
        100,
        AccessMode::WhitelistMode,
        SAMPLE_ROOT,
    )
    .expect("first create");

    // Same (creator, pool_id) — Anchor's `init` constraint must reject as
    // "account already in use".
    let result = create(
        &mut svm,
        &creator,
        0,
        20_000_000, // different params, same id
        48 * 60 * 60,
        200,
        AccessMode::OneCodePerTicket,
        [7u8; 32],
    );
    assert!(
        result.is_err(),
        "duplicate (creator, pool_id) must fail at the init constraint"
    );
}
