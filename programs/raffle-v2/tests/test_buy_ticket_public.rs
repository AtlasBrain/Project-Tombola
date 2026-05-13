//! Step-3 tests for `buy_ticket_public`. Cover:
//!   - single-buyer happy path: batch fields + pot accounting
//!   - multiple interleaved buyers: ticket IDs are sequential and per-batch
//!     contiguous (D-025)
//!   - buying after `close_time` rejects with PoolClosed
//!   - quantity = 0 rejects with ZeroQuantity
//!   - lamports actually move (buyer down, pool up by qty * price)

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle_v2::{
        accounts::BuyTicketPublic as BuyAccounts, constants::TICKET_PRICE_LAMPORTS,
        instruction::BuyTicketPublic as BuyArgs,
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const ERR_POOL_CLOSED: u32 = 6004;
const ERR_ZERO_QUANTITY: u32 = 6005;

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

const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");

fn build_buy_ix(
    pool: Pubkey,
    first_ticket_id: u64,
    buyer: &Keypair,
    pool_type: u8,
    round: u64,
    quantity: u64,
) -> Instruction {
    let accounts = BuyAccounts {
        pool,
        ticket_batch: batch_pda(&pool, first_ticket_id),
        buyer: buyer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    Instruction {
        program_id: PROGRAM_ID,
        accounts: accounts.to_account_metas(None),
        data: BuyArgs {
            pool_type,
            round,
            quantity,
        }
        .data(),
    }
}

fn send_buy(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    first_ticket_id: u64,
    buyer: &Keypair,
    pool_type: u8,
    round: u64,
    quantity: u64,
) -> litesvm::types::TransactionResult {
    let ix = build_buy_ix(pool, first_ticket_id, buyer, pool_type, round, quantity);
    let msg = Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[buyer]).unwrap();
    svm.send_transaction(tx)
}

fn read_pool(svm: &litesvm::LiteSVM, pool: Pubkey) -> raffle_v2::PublicPool {
    let acc = svm.get_account(&pool).expect("pool exists");
    anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
}

fn read_batch(
    svm: &litesvm::LiteSVM,
    pool: Pubkey,
    first_ticket_id: u64,
) -> raffle_v2::TicketBatch {
    let acc = svm
        .get_account(&batch_pda(&pool, first_ticket_id))
        .expect("batch exists");
    anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
}

#[test]
fn buy_ticket_public_single_buyer_creates_batch_and_grows_pot() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let buyer = fresh_funded_buyer(&mut svm, 1_000_000_000);

    let qty: u64 = 5;
    send_buy(&mut svm, pool, 0, &buyer, 0, 1, qty).expect("buy 5 succeeds");

    let pool_state = read_pool(&svm, pool);
    assert_eq!(pool_state.total_tickets, qty, "pool tickets count = qty");
    assert_eq!(
        pool_state.total_pot,
        qty * TICKET_PRICE_LAMPORTS,
        "pot grows by qty * price"
    );

    let batch = read_batch(&svm, pool, 0);
    assert_eq!(batch.pool, pool, "batch.pool matches");
    assert_eq!(batch.owner, buyer.pubkey(), "batch.owner = buyer");
    assert_eq!(batch.first_ticket_id, 0, "first ticket id is 0");
    assert_eq!(batch.last_ticket_id, qty - 1, "last ticket id = qty - 1");
}

#[test]
fn buy_ticket_public_interleaved_buyers_get_sequential_per_batch_contiguous_ids() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let alice = fresh_funded_buyer(&mut svm, 1_000_000_000);
    let bob = fresh_funded_buyer(&mut svm, 1_000_000_000);

    // Alice 3 → batch [0..=2]
    send_buy(&mut svm, pool, 0, &alice, 0, 1, 3).expect("alice 3");
    // Bob 2 → batch [3..=4]
    send_buy(&mut svm, pool, 3, &bob, 0, 1, 2).expect("bob 2");
    // Alice 1 → batch [5..=5]
    send_buy(&mut svm, pool, 5, &alice, 0, 1, 1).expect("alice 1 more");

    let pool_state = read_pool(&svm, pool);
    assert_eq!(pool_state.total_tickets, 6);
    assert_eq!(pool_state.total_pot, 6 * TICKET_PRICE_LAMPORTS);

    let alice_b1 = read_batch(&svm, pool, 0);
    assert_eq!((alice_b1.first_ticket_id, alice_b1.last_ticket_id), (0, 2));
    assert_eq!(alice_b1.owner, alice.pubkey());

    let bob_b = read_batch(&svm, pool, 3);
    assert_eq!((bob_b.first_ticket_id, bob_b.last_ticket_id), (3, 4));
    assert_eq!(bob_b.owner, bob.pubkey());

    let alice_b2 = read_batch(&svm, pool, 5);
    assert_eq!((alice_b2.first_ticket_id, alice_b2.last_ticket_id), (5, 5));
    assert_eq!(alice_b2.owner, alice.pubkey());
}

#[test]
fn buy_ticket_public_after_close_time_rejects_with_pool_closed() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let buyer = fresh_funded_buyer(&mut svm, 1_000_000_000);

    // Fast-forward the clock past close_time. close_time = TEST_CLOCK_UNIX +
    // DURATION_WEEKLY; bumping by 8 days places us strictly after.
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + 8 * 86_400;
    svm.set_sysvar(&clock);

    let result = send_buy(&mut svm, pool, 0, &buyer, 0, 1, 1);
    assert!(
        fails_with_anchor_error(result, ERR_POOL_CLOSED),
        "expected PoolClosed (code {}) after close_time",
        ERR_POOL_CLOSED,
    );
}

#[test]
fn buy_ticket_public_zero_quantity_rejects() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let buyer = fresh_funded_buyer(&mut svm, 1_000_000_000);

    let result = send_buy(&mut svm, pool, 0, &buyer, 0, 1, 0);
    assert!(
        fails_with_anchor_error(result, ERR_ZERO_QUANTITY),
        "expected ZeroQuantity (code {}) for qty=0",
        ERR_ZERO_QUANTITY,
    );
}

#[test]
fn buy_ticket_public_moves_lamports_from_buyer_to_pool() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let buyer = fresh_funded_buyer(&mut svm, 1_000_000_000);

    let buyer_before = svm.get_balance(&buyer.pubkey()).unwrap();
    let pool_before = svm.get_balance(&pool).unwrap();

    let qty: u64 = 7;
    send_buy(&mut svm, pool, 0, &buyer, 0, 1, qty).expect("buy 7");

    let buyer_after = svm.get_balance(&buyer.pubkey()).unwrap();
    let pool_after = svm.get_balance(&pool).unwrap();

    let ticket_cost = qty * TICKET_PRICE_LAMPORTS;
    assert_eq!(
        pool_after - pool_before,
        ticket_cost,
        "pool gained exactly qty * price lamports"
    );
    // buyer also pays rent for the new TicketBatch PDA + tx fee, so the drop
    // is *at least* ticket_cost.
    assert!(
        buyer_before - buyer_after >= ticket_cost,
        "buyer paid at least the ticket cost (plus rent + fees)"
    );
}
