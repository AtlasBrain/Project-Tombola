//! Step-4 tests for `commit_draw_public`. Cover:
//!   - happy path: state Open → AwaitingVrf, vrf_request set, vrf_paid > 0,
//!     caller refunded from pool
//!   - close_time hasn't passed → PoolNotClosed
//!   - state isn't Open (e.g., already AwaitingVrf) → PoolNotOpen
//!   - zero-ticket pool: short-circuits to Resolved, no VRF, no refund
//!   - refund cap is min(pool_fee, VRF_COST_LAMPORTS); caller's net wallet
//!     change after a paid commit reflects the refund

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::{BuyTicketPublic as BuyAccounts, CommitDrawPublic as CommitAccounts},
        constants::{TICKET_PRICE_LAMPORTS, VRF_COST_LAMPORTS},
        instruction::{BuyTicketPublic as BuyArgs, CommitDrawPublic as CommitArgs},
        state::PoolState,
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const ERR_POOL_NOT_OPEN: u32 = 6003;
const ERR_POOL_NOT_CLOSED: u32 = 6007;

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

fn buy(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    first_ticket_id: u64,
    buyer: &Keypair,
    quantity: u64,
) -> litesvm::types::TransactionResult {
    let accounts = BuyAccounts {
        pool,
        ticket_batch: batch_pda(&pool, first_ticket_id),
        buyer: buyer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accounts.to_account_metas(None),
        data: BuyArgs {
            pool_type: 0,
            round: 1,
            quantity,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[buyer]).unwrap();
    svm.send_transaction(tx)
}

fn commit(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    randomness_pk: Pubkey,
    caller: &Keypair,
) -> litesvm::types::TransactionResult {
    let accounts = CommitAccounts {
        pool,
        randomness_account: randomness_pk,
        caller: caller.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accounts.to_account_metas(None),
        data: CommitArgs {
            pool_type: 0,
            round: 1,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&caller.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[caller]).unwrap();
    svm.send_transaction(tx)
}

fn read_pool(svm: &litesvm::LiteSVM, pool: Pubkey) -> raffle::PublicPool {
    let acc = svm.get_account(&pool).expect("pool exists");
    anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
}

/// Advance the LiteSVM clock past `close_time`. The pool was created with
/// close_time = TEST_CLOCK_UNIX + DURATION_WEEKLY (7 days); jump 8 days.
fn fast_forward_past_close(svm: &mut litesvm::LiteSVM) {
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + 8 * 86_400;
    svm.set_sysvar(&clock);
}

#[test]
fn commit_draw_transitions_open_to_awaiting_vrf_and_records_randomness_account() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let buyer = fresh_funded_buyer(&mut svm, 2_000_000_000);
    // Pot of 100 tickets = 1 SOL = 1e9 lamports. Protocol fee at 50bps = 5e6
    // lamports = 0.005 SOL. Comfortably above VRF_COST_LAMPORTS (2e6) so the
    // caller refund will be the full cap.
    buy(&mut svm, pool, 0, &buyer, 100).expect("buy 100");

    fast_forward_past_close(&mut svm);

    let caller = fresh_funded_buyer(&mut svm, 1_000_000_000);
    let randomness_pk = Pubkey::new_unique();
    mock_switchboard_randomness(&mut svm, randomness_pk, 0, 0, 0);

    commit(&mut svm, pool, randomness_pk, &caller).expect("commit succeeds");

    let p = read_pool(&svm, pool);
    assert_eq!(
        p.state,
        PoolState::AwaitingVrf,
        "state moves to AwaitingVrf"
    );
    assert_eq!(
        p.vrf_request,
        Some(randomness_pk),
        "randomness account pubkey stored"
    );
    assert!(p.commit_slot > 0, "commit_slot must be set from clock");
    assert_eq!(
        p.vrf_paid, VRF_COST_LAMPORTS,
        "vrf_paid = VRF_COST_LAMPORTS when pool fee covers it"
    );
}

#[test]
fn commit_draw_before_close_time_fails_with_pool_not_closed() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let buyer = fresh_funded_buyer(&mut svm, 1_000_000_000);
    buy(&mut svm, pool, 0, &buyer, 5).expect("buy 5");

    // No fast-forward — close_time is still in the future.
    let caller = fresh_funded_buyer(&mut svm, 1_000_000_000);
    let randomness_pk = Pubkey::new_unique();
    let result = commit(&mut svm, pool, randomness_pk, &caller);

    assert!(
        fails_with_anchor_error(result, ERR_POOL_NOT_CLOSED),
        "expected PoolNotClosed (code {}) before close_time",
        ERR_POOL_NOT_CLOSED,
    );
}

#[test]
fn commit_draw_zero_ticket_pool_skips_vrf_and_resolves_directly() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    fast_forward_past_close(&mut svm);

    let caller = fresh_funded_buyer(&mut svm, 1_000_000_000);
    let caller_before = svm.get_balance(&caller.pubkey()).unwrap();
    let randomness_pk = Pubkey::new_unique();

    commit(&mut svm, pool, randomness_pk, &caller).expect("commit on empty pool succeeds");

    let p = read_pool(&svm, pool);
    assert_eq!(
        p.state,
        PoolState::Resolved,
        "zero-ticket pool short-circuits to Resolved"
    );
    assert_eq!(p.winner, None);
    assert_eq!(p.winning_ticket, None);
    assert_eq!(p.vrf_paid, 0, "no fee paid for VRF on empty pool");
    assert_eq!(p.vrf_request, None, "randomness account not bound");

    // Caller paid only the tx fee — no refund (because no fee accrued) and no
    // out-of-pocket cost (no VRF cost since no Switchboard call).
    let caller_after = svm.get_balance(&caller.pubkey()).unwrap();
    let net = caller_before - caller_after;
    assert!(
        net < 100_000,
        "caller paid only the tx fee (~5_000 lamports), not VRF cost; got {}",
        net
    );
}

#[test]
fn commit_draw_second_call_fails_state_already_awaiting_vrf() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let buyer = fresh_funded_buyer(&mut svm, 2_000_000_000);
    buy(&mut svm, pool, 0, &buyer, 100).expect("buy 100");
    fast_forward_past_close(&mut svm);

    let caller_a = fresh_funded_buyer(&mut svm, 1_000_000_000);
    let randomness_pk = Pubkey::new_unique();
    mock_switchboard_randomness(&mut svm, randomness_pk, 0, 0, 0);
    commit(&mut svm, pool, randomness_pk, &caller_a).expect("first commit succeeds");

    // Pool now in AwaitingVrf. A second commit must fail.
    let caller_b = fresh_funded_buyer(&mut svm, 1_000_000_000);
    let result = commit(&mut svm, pool, Pubkey::new_unique(), &caller_b);
    assert!(
        fails_with_anchor_error(result, ERR_POOL_NOT_OPEN),
        "expected PoolNotOpen (code {}) on second commit",
        ERR_POOL_NOT_OPEN,
    );
}

#[test]
fn commit_draw_refunds_caller_from_pool_when_fee_covers_cost() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let buyer = fresh_funded_buyer(&mut svm, 2_000_000_000);
    buy(&mut svm, pool, 0, &buyer, 100).expect("buy 100");
    fast_forward_past_close(&mut svm);

    let caller = fresh_funded_buyer(&mut svm, 1_000_000_000);
    let caller_before = svm.get_balance(&caller.pubkey()).unwrap();
    let pool_before = svm.get_balance(&pool).unwrap();
    let randomness_pk = Pubkey::new_unique();
    mock_switchboard_randomness(&mut svm, randomness_pk, 0, 0, 0);

    commit(&mut svm, pool, randomness_pk, &caller).expect("commit");

    let caller_after = svm.get_balance(&caller.pubkey()).unwrap();
    let pool_after = svm.get_balance(&pool).unwrap();

    // Pool's lamports drop by exactly VRF_COST_LAMPORTS (the refund out).
    assert_eq!(
        pool_before - pool_after,
        VRF_COST_LAMPORTS,
        "pool lamports drop by VRF_COST_LAMPORTS (refund to caller)"
    );
    // Caller's net change: gains VRF_COST_LAMPORTS minus the tx fee. So
    // the delta is positive (or near zero); the gain should be > 0 by far
    // more than the tx fee.
    let caller_net = caller_after as i128 - caller_before as i128;
    assert!(
        caller_net > 1_000_000,
        "caller gains nearly VRF_COST_LAMPORTS net (got delta {})",
        caller_net,
    );
}

#[test]
fn commit_draw_caller_pays_shortfall_when_pool_fee_is_below_cost() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let buyer = fresh_funded_buyer(&mut svm, 1_000_000_000);
    // Buy only 10 tickets → pot = 0.1 SOL = 1e8 lamports → fee = 5e5 lamports
    // = 0.0005 SOL. VRF_COST_LAMPORTS = 2e6 = 0.002 SOL → shortfall = 1.5e6.
    // Caller is refunded only 5e5 from the pool; their net wallet change
    // (vs a no-refund baseline) reflects this partial coverage.
    buy(&mut svm, pool, 0, &buyer, 10).expect("buy 10");
    fast_forward_past_close(&mut svm);

    let caller = fresh_funded_buyer(&mut svm, 1_000_000_000);
    let pool_before = svm.get_balance(&pool).unwrap();
    let randomness_pk = Pubkey::new_unique();
    mock_switchboard_randomness(&mut svm, randomness_pk, 0, 0, 0);

    commit(&mut svm, pool, randomness_pk, &caller).expect("commit");

    let pool_after = svm.get_balance(&pool).unwrap();
    let expected_refund: u64 = 10 * TICKET_PRICE_LAMPORTS * 50 / 10_000; // 500_000
    assert_eq!(
        pool_before - pool_after,
        expected_refund,
        "pool drops by exactly its accumulated fee (under VRF_COST cap)"
    );

    let p = read_pool(&svm, pool);
    assert_eq!(
        p.vrf_paid, expected_refund,
        "vrf_paid records partial coverage"
    );
}

const ERR_INVALID_RANDOMNESS_ACCOUNT: u32 = 6010;

/// D-066 / HIGH-1 mitigation: a non-Switchboard randomness account is
/// rejected at commit time so a griefer can't lock the pool in `AwaitingVrf`
/// bound to a garbage account.
#[test]
fn commit_draw_with_uninitialized_randomness_account_fails() {
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let buyer = fresh_funded_buyer(&mut svm, 2_000_000_000);
    buy(&mut svm, pool, 0, &buyer, 100).expect("buy 100");
    fast_forward_past_close(&mut svm);

    let caller = fresh_funded_buyer(&mut svm, 1_000_000_000);
    // No mock — randomness_pk is a fresh pubkey with no account behind it.
    let randomness_pk = Pubkey::new_unique();

    let result = commit(&mut svm, pool, randomness_pk, &caller);
    assert!(
        fails_with_anchor_error(result, ERR_INVALID_RANDOMNESS_ACCOUNT),
        "expected InvalidRandomnessAccount (code {}) for an uninitialized account",
        ERR_INVALID_RANDOMNESS_ACCOUNT,
    );

    // Pool must NOT have transitioned — griefer attack is mitigated.
    let p = read_pool(&svm, pool);
    assert_eq!(
        p.state,
        PoolState::Open,
        "pool stayed Open after rejected commit"
    );
    assert_eq!(p.vrf_request, None, "no randomness account bound");
}

/// D-066 / HIGH-1: an account with the right discriminator but wrong length
/// (e.g. someone pre-allocated a small account at the same address) also
/// rejected.
#[test]
fn commit_draw_with_short_randomness_account_fails() {
    use solana_account::Account;
    let (mut svm, _, pool) = svm_with_weekly_pool_open();
    let buyer = fresh_funded_buyer(&mut svm, 2_000_000_000);
    buy(&mut svm, pool, 0, &buyer, 100).expect("buy 100");
    fast_forward_past_close(&mut svm);

    let caller = fresh_funded_buyer(&mut svm, 1_000_000_000);
    let randomness_pk = Pubkey::new_unique();
    // Plant an account with the right discriminator but only 16 bytes (≪ 408).
    let mut data = vec![0u8; 16];
    data[..8].copy_from_slice(&[10, 66, 229, 135, 220, 239, 217, 114]);
    svm.set_account(
        randomness_pk,
        Account {
            lamports: 1_000_000,
            data,
            owner: Pubkey::new_unique(),
            executable: false,
            rent_epoch: 0,
        },
    )
    .unwrap();

    let result = commit(&mut svm, pool, randomness_pk, &caller);
    assert!(
        fails_with_anchor_error(result, ERR_INVALID_RANDOMNESS_ACCOUNT),
        "expected InvalidRandomnessAccount (code {}) for a too-short account",
        ERR_INVALID_RANDOMNESS_ACCOUNT,
    );
}
