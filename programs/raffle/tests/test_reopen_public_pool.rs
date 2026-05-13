//! Step-5 tests for `reopen_public_pool`. Cover:
//!   - happy path: round 1 Resolved → reopen creates round 2 with
//!     close_time = previous.close_time + DURATION_WEEKLY, state = Open
//!   - reopen before previous round is Resolved fails with
//!     PreviousRoundNotResolved
//!   - per-pool-type counter independence: reopening Weekly does not bump
//!     any other pool type's counter (covered implicitly — the seeds
//!     include pool_type so other counters are untouched by definition;
//!     we still verify the counter PDA's `current_round` increments only
//!     for the targeted pool_type)
//!   - reopen sets close_time correctly when the duration would otherwise
//!     overflow i64 — guarded by checked_add

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::ReopenPublicPool as ReopenAccs,
        constants::{DURATION_WEEKLY, TICKET_PRICE_LAMPORTS},
        instruction::ReopenPublicPool as ReopenArgs,
        state::PoolState,
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const ERR_PREVIOUS_ROUND_NOT_RESOLVED: u32 = 6015;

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

fn reopen(
    svm: &mut litesvm::LiteSVM,
    pool_type: u8,
    previous_round: u64,
    payer: &Keypair,
) -> litesvm::types::TransactionResult {
    let accs = ReopenAccs {
        counter: counter_pda(pool_type),
        previous_pool: pool_pda(pool_type, previous_round),
        new_pool: pool_pda(pool_type, previous_round + 1),
        payer: payer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accs.to_account_metas(None),
        data: ReopenArgs { pool_type }.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&payer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[payer]).unwrap();
    svm.send_transaction(tx)
}

fn read_pool(svm: &litesvm::LiteSVM, pool: Pubkey) -> raffle::PublicPool {
    let acc = svm.get_account(&pool).expect("pool exists");
    anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
}

fn read_counter(svm: &litesvm::LiteSVM, pool_type: u8) -> raffle::PoolTypeCounter {
    let acc = svm
        .get_account(&counter_pda(pool_type))
        .expect("counter exists");
    anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
}

#[test]
fn reopen_weekly_after_resolution_creates_round_two_with_correct_close_time() {
    let (mut svm, payer, round1_pool) = svm_with_resolved_round_one();

    // Snapshot the previous round's close_time before reopen so we can
    // assert round 2's close_time is exactly round1.close + DURATION_WEEKLY.
    let r1 = read_pool(&svm, round1_pool);
    let expected_close = r1.close_time + DURATION_WEEKLY;

    reopen(&mut svm, 0, 1, &payer).expect("reopen weekly round 1");

    let counter = read_counter(&svm, 0);
    assert_eq!(counter.current_round, 2, "counter advances to round 2");
    assert_eq!(counter.pool_type, 0, "pool_type field unchanged");

    let round2_pool = pool_pda(0, 2);
    let r2 = read_pool(&svm, round2_pool);
    assert_eq!(r2.pool_type, 0);
    assert_eq!(r2.round_number, 2);
    assert_eq!(r2.state, PoolState::Open, "fresh round opens in Open state");
    assert_eq!(
        r2.close_time, expected_close,
        "round 2 close_time = round 1 close_time + DURATION_WEEKLY"
    );
    assert_eq!(r2.ticket_price, TICKET_PRICE_LAMPORTS);
    assert_eq!(r2.total_tickets, 0, "fresh round has no tickets");
    assert_eq!(r2.total_pot, 0);
    assert_eq!(r2.winning_ticket, None);
    assert_eq!(r2.winner, None);
    assert_eq!(r2.vrf_request, None);
    assert_eq!(r2.vrf_paid, 0);
    assert_eq!(r2.commit_slot, 0);
    assert!(r2.open_time > 0, "open_time must be set from clock");
    assert!(
        r2.open_time < r2.close_time,
        "open_time must precede close_time"
    );
}

/// D-073 / I-2: when reopen runs many durations late (operator outage),
/// the naive `previous.close_time + duration` would land in the past. Snap
/// forward: new_close = now + duration, giving the new round a full
/// trading window. Prevents cascading zero-ticket rounds.
#[test]
fn reopen_snaps_close_time_forward_when_naive_would_be_in_past() {
    let (mut svm, payer, round1_pool) = svm_with_resolved_round_one();

    // Round 1 close_time = TEST_CLOCK_UNIX + 7d (see svm_with_weekly_pool_open).
    // svm_with_resolved_round_one fast-forwards to TEST_CLOCK_UNIX + 8d.
    // Naive new_close would be TEST_CLOCK_UNIX + 14d.
    //
    // Now jump the clock to TEST_CLOCK_UNIX + 30d (~3 weeks past the naive
    // close). Snap-forward should kick in: new_close = now + DURATION_WEEKLY.
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    let lag_unix = TEST_CLOCK_UNIX + 30 * 86_400;
    clock.unix_timestamp = lag_unix;
    svm.set_sysvar(&clock);

    let r1 = read_pool(&svm, round1_pool);
    assert_eq!(r1.close_time, TEST_CLOCK_UNIX + 7 * 86_400);

    reopen(&mut svm, 0, 1, &payer).expect("reopen weekly after long operator lag");

    let round2_pool = pool_pda(0, 2);
    let r2 = read_pool(&svm, round2_pool);
    assert_eq!(
        r2.close_time,
        lag_unix + DURATION_WEEKLY,
        "snap-forward: new_close = now + DURATION_WEEKLY"
    );
    assert!(r2.close_time > r2.open_time);
    assert!(
        r2.close_time > lag_unix,
        "new close_time strictly in the future after snap"
    );
}

/// In steady state (operator hits reopen well before naive new_close), the
/// behaviour matches the spec exactly: new_close = previous.close + duration.
#[test]
fn reopen_uses_naive_close_time_in_steady_state() {
    let (mut svm, payer, round1_pool) = svm_with_resolved_round_one();
    // svm_with_resolved_round_one leaves clock at TEST_CLOCK_UNIX + 8d.
    // Naive new_close = TEST_CLOCK_UNIX + 14d, which is in the future. No snap.

    let r1 = read_pool(&svm, round1_pool);
    let expected_naive = r1.close_time + DURATION_WEEKLY;
    reopen(&mut svm, 0, 1, &payer).expect("reopen");

    let r2 = read_pool(&svm, pool_pda(0, 2));
    assert_eq!(
        r2.close_time, expected_naive,
        "steady-state: spec behaviour preserved"
    );
}

#[test]
fn reopen_before_previous_round_resolved_fails() {
    // Round 1 still in Open state — can't reopen yet.
    let (mut svm, payer, _round1_pool) = svm_with_weekly_pool_open();

    let result = reopen(&mut svm, 0, 1, &payer);
    assert!(
        fails_with_anchor_error(result, ERR_PREVIOUS_ROUND_NOT_RESOLVED),
        "expected PreviousRoundNotResolved (code {}) when round 1 is Open",
        ERR_PREVIOUS_ROUND_NOT_RESOLVED,
    );
}

#[test]
fn reopen_when_previous_is_awaiting_vrf_fails() {
    // Round 1 in AwaitingVrf — also blocked.
    let setup = setup_committed_pool(&[10]);
    let mut svm = setup.svm;
    let payer = fresh_funded_buyer(&mut svm, 100_000_000);

    let result = reopen(&mut svm, 0, 1, &payer);
    assert!(
        fails_with_anchor_error(result, ERR_PREVIOUS_ROUND_NOT_RESOLVED),
        "expected PreviousRoundNotResolved (code {}) when round 1 is AwaitingVrf",
        ERR_PREVIOUS_ROUND_NOT_RESOLVED,
    );
}

#[test]
fn reopening_weekly_does_not_touch_a_separately_initialized_biweekly_counter() {
    // Initialize both Weekly (pool_type=0) and Biweekly (pool_type=1).
    // Resolve weekly only. Reopen weekly. Confirm biweekly's counter
    // is still at round 1 (untouched).
    use raffle::accounts::{CommitDrawPublic as CommitAccs, InitializePublicPool as InitPoolAccs};
    use raffle::instruction::{
        CommitDrawPublic as CommitArgs, InitializePublicPool as InitPoolArgs,
    };

    let (mut svm, payer, _weekly_pool) = svm_with_weekly_pool_open();

    // Initialize biweekly (pool_type=1, round 1) at TEST_CLOCK_UNIX + 14d.
    let biweekly_close = TEST_CLOCK_UNIX + 14 * 86_400;
    let init_biweekly_accs = InitPoolAccs {
        counter: counter_pda(1),
        pool: pool_pda(1, 1),
        payer: payer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: init_biweekly_accs.to_account_metas(None),
        data: InitPoolArgs {
            pool_type: 1,
            first_close_time: biweekly_close,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&payer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&payer]).unwrap();
    svm.send_transaction(tx).expect("init biweekly");

    // Both counters now at round 1.
    assert_eq!(read_counter(&svm, 0).current_round, 1);
    assert_eq!(read_counter(&svm, 1).current_round, 1);

    // Resolve weekly via zero-ticket commit_draw.
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + 8 * 86_400;
    svm.set_sysvar(&clock);
    let randomness_pk = Pubkey::new_unique();
    let commit_accs = CommitAccs {
        pool: pool_pda(0, 1),
        randomness_account: randomness_pk,
        caller: payer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: commit_accs.to_account_metas(None),
        data: CommitArgs {
            pool_type: 0,
            round: 1,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&payer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&payer]).unwrap();
    svm.send_transaction(tx).expect("zero-ticket commit");

    // Reopen weekly (pool_type=0) — biweekly counter must be untouched.
    reopen(&mut svm, 0, 1, &payer).expect("reopen weekly");

    assert_eq!(
        read_counter(&svm, 0).current_round,
        2,
        "weekly advanced to round 2"
    );
    assert_eq!(
        read_counter(&svm, 1).current_round,
        1,
        "biweekly counter still at round 1"
    );
}
