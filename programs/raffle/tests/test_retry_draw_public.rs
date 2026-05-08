//! Step-4 tests for `retry_draw_public`. Cover:
//!   - retry before `close_time + RETRY_TIMEOUT_SECS` fails with
//!     `RetryNotElapsed`
//!   - retry after timeout: state transitions AwaitingVrf → Open;
//!     vrf_request cleared
//!   - retry from non-AwaitingVrf state fails with `PoolNotAwaitingVrf`
//!   - after retry, a fresh `commit_draw_public` can run; the second commit's
//!     refund is capped at `protocol_fee - prior vrf_paid` so accounting
//!     stays balanced

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::{CommitDrawPublic as CommitAccs, RetryDrawPublic as RetryAccs},
        constants::{RETRY_TIMEOUT_SECS, TICKET_PRICE_LAMPORTS, VRF_COST_LAMPORTS},
        instruction::{CommitDrawPublic as CommitArgs, RetryDrawPublic as RetryArgs},
        state::PoolState,
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const ERR_POOL_NOT_AWAITING_VRF: u32 = 6008;
const ERR_RETRY_NOT_ELAPSED: u32 = 6013;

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

fn retry(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    caller: &Keypair,
) -> litesvm::types::TransactionResult {
    let accs = RetryAccs {
        pool,
        caller: caller.pubkey(),
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accs.to_account_metas(None),
        data: RetryArgs {
            pool_type: 0,
            round: 1,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&caller.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[caller]).unwrap();
    svm.send_transaction(tx)
}

fn commit(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    randomness_pk: Pubkey,
    caller: &Keypair,
) -> litesvm::types::TransactionResult {
    let accs = CommitAccs {
        pool,
        randomness_account: randomness_pk,
        caller: caller.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accs.to_account_metas(None),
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

/// Bump unix_timestamp by `extra` seconds while keeping slot frozen. Used to
/// simulate the wall-clock waiting period for `retry_draw`.
fn bump_unix(svm: &mut litesvm::LiteSVM, extra: i64) {
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp += extra;
    svm.set_sysvar(&clock);
}

#[test]
fn retry_draw_before_timeout_fails() {
    let mut setup = setup_committed_pool(&[50, 50]);
    // Pool is in AwaitingVrf; close_time was at TEST_CLOCK_UNIX + 7 days,
    // and the helper fast-forwarded to TEST_CLOCK_UNIX + 8 days. So we're
    // 1 day past close — RETRY_TIMEOUT_SECS is 1 hour, so this should
    // already qualify for retry. Wind back to 30 minutes past close to test
    // the negative case.
    let mut clock = setup
        .svm
        .get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + 7 * 86_400 + 30 * 60; // close + 30 min
    setup.svm.set_sysvar(&clock);

    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    let result = retry(&mut setup.svm, setup.pool, &caller);

    assert!(
        fails_with_anchor_error(result, ERR_RETRY_NOT_ELAPSED),
        "expected RetryNotElapsed (code {}) before timeout",
        ERR_RETRY_NOT_ELAPSED,
    );
}

#[test]
fn retry_draw_after_timeout_resets_state_to_open() {
    let mut setup = setup_committed_pool(&[50, 50]);
    // setup_committed_pool already fast-forwarded to close + 1 day, which
    // is well past close + 1 hour. The retry should succeed.
    bump_unix(&mut setup.svm, RETRY_TIMEOUT_SECS); // extra hour for safety margin

    let p_before = read_pool(&setup.svm, setup.pool);
    assert_eq!(p_before.state, PoolState::AwaitingVrf);
    assert!(p_before.vrf_request.is_some());
    let pre_vrf_paid = p_before.vrf_paid;

    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    retry(&mut setup.svm, setup.pool, &caller).expect("retry succeeds");

    let p_after = read_pool(&setup.svm, setup.pool);
    assert_eq!(p_after.state, PoolState::Open, "state reset to Open");
    assert_eq!(p_after.vrf_request, None, "vrf_request cleared");
    assert_eq!(
        p_after.vrf_paid, pre_vrf_paid,
        "vrf_paid persists across retry — already-spent fee shouldn't be re-credited"
    );
}

#[test]
fn retry_draw_from_open_state_fails() {
    // setup_committed_pool puts the pool in AwaitingVrf. Run retry once to
    // get back to Open; a second retry should fail because state is no
    // longer AwaitingVrf.
    let mut setup = setup_committed_pool(&[50, 50]);
    bump_unix(&mut setup.svm, RETRY_TIMEOUT_SECS);

    let caller_a = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    retry(&mut setup.svm, setup.pool, &caller_a).expect("first retry succeeds");

    // Distinct caller so the second retry's tx signature is unique (same
    // blockhash + same caller produces a duplicate-tx error from LiteSVM
    // that masks our intended PoolNotAwaitingVrf check).
    let caller_b = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    let result = retry(&mut setup.svm, setup.pool, &caller_b);
    assert!(
        fails_with_anchor_error(result, ERR_POOL_NOT_AWAITING_VRF),
        "expected PoolNotAwaitingVrf (code {}) on retry from Open",
        ERR_POOL_NOT_AWAITING_VRF,
    );
}

#[test]
fn retry_then_recommit_caps_refund_at_remaining_protocol_fee() {
    // 100 tickets pot = 1 SOL. Protocol fee = 5_000_000. First commit
    // refunded 2_000_000 (VRF_COST_LAMPORTS). Remaining fee budget after
    // first commit = 3_000_000.
    //
    // Retry, then second commit. Second refund must be min(VRF_COST,
    // remaining) = min(2_000_000, 3_000_000) = 2_000_000.
    // Cumulative vrf_paid = 4_000_000. settle's treasury_share would be
    // protocol_fee - vrf_paid = 1_000_000.
    let mut setup = setup_committed_pool(&[50, 50]);

    let p1 = read_pool(&setup.svm, setup.pool);
    assert_eq!(
        p1.vrf_paid, VRF_COST_LAMPORTS,
        "first commit refunded full cap"
    );

    bump_unix(&mut setup.svm, RETRY_TIMEOUT_SECS);
    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    retry(&mut setup.svm, setup.pool, &caller).expect("retry");

    let new_randomness = Pubkey::new_unique();
    // D-066: pre-mock the new randomness account so re-commit's discriminator
    // validation passes. Different account than the first-commit's.
    mock_switchboard_randomness(&mut setup.svm, new_randomness, 0, 0, 0);
    let caller2 = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    commit(&mut setup.svm, setup.pool, new_randomness, &caller2).expect("recommit");

    let p2 = read_pool(&setup.svm, setup.pool);
    let pot = 100u64 * TICKET_PRICE_LAMPORTS;
    let protocol_fee = pot * 50 / 10_000;
    assert_eq!(p2.state, PoolState::AwaitingVrf);
    assert_eq!(p2.vrf_request, Some(new_randomness));
    assert_eq!(
        p2.vrf_paid,
        2 * VRF_COST_LAMPORTS,
        "two commits each refunded VRF_COST_LAMPORTS; cumulative vrf_paid"
    );
    assert!(
        p2.vrf_paid <= protocol_fee,
        "vrf_paid never exceeds protocol_fee"
    );
}
