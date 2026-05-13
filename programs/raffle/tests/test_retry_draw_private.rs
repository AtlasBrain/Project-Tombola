//! Tests for `retry_draw_private`. Mirrors `test_retry_draw_public.rs`
//! exactly, but operates on a `PrivatePool` so the lock-out scenario for
//! one-shot private rounds (no `reopen` path) is exercised end-to-end.
//!
//! Critical motivation: without `retry_draw_private`, a Switchboard stall
//! beyond `RETRY_TIMEOUT_SECS` permanently locks the pot in the pool PDA —
//! contradicting PROTOCOL_SPEC.md:107 ("Funds remain locked in the pool
//! PDA, never lost").

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::{
            CommitDrawPrivate as CommitAccs, CreatePrivatePool as CreateAccs,
            RedeemInviteCodeOneTicket as RedeemAccs, RetryDrawPrivate as RetryAccs,
        },
        constants::{RETRY_TIMEOUT_SECS, VRF_COST_LAMPORTS},
        instruction::{
            CommitDrawPrivate as CommitArgs, CreatePrivatePool as CreateArgs,
            RedeemInviteCodeOneTicket as RedeemArgs, RetryDrawPrivate as RetryArgs,
        },
        state::{AccessMode, PoolState},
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

const SAMPLE_CODES: [&[u8]; 4] = [b"a-code", b"b-code", b"c-code", b"d-code"];

const PRIVATE_DURATION_SECS: i64 = 24 * 60 * 60;
const PRIVATE_TICKET_PRICE: u64 = 1_000_000_000; // 1 SOL — protocol_fee > VRF_COST so refund caps at VRF_COST.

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

/// Output of `setup_committed_private_pool`. Mirrors `CommittedPoolSetup` for
/// the public flow. `creator` is retained for symmetry / future tests that
/// may need to assert creator-side balance changes.
#[allow(dead_code)]
struct CommittedPrivateSetup {
    svm: litesvm::LiteSVM,
    pool: Pubkey,
    creator: Keypair,
}

/// Build a OneCodePerTicket private pool, redeem `num_tickets` codes (each
/// mints one ticket), fast-forward past close_time, then call
/// `commit_draw_private` so the pool enters `AwaitingVrf`. Returns the SVM
/// and the pool PDA — ready for retry tests.
fn setup_committed_private_pool(num_tickets: usize) -> CommittedPrivateSetup {
    assert!(num_tickets >= 1, "must have ≥1 ticket to enter AwaitingVrf");
    assert!(num_tickets <= SAMPLE_CODES.len(), "increase SAMPLE_CODES");

    let (mut svm, creator) = svm_with_funded_deployer();
    let codes_slice: Vec<&[u8]> = SAMPLE_CODES.to_vec();
    let (_, layers, root) = merkle_tree_from_codes(&codes_slice);

    let pool_id = 0u64;
    let pool = private_pool_pda(&creator.pubkey(), pool_id);

    // ---- create_private_pool ----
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
            ticket_price: PRIVATE_TICKET_PRICE,
            duration: PRIVATE_DURATION_SECS,
            creator_fee_bps: 200,
            access_mode: AccessMode::OneCodePerTicket,
            merkle_root: root,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    svm.send_transaction(tx).expect("create_private_pool");

    // ---- redeem N codes ----
    for (i, sample) in SAMPLE_CODES.iter().enumerate().take(num_tickets) {
        let buyer = fresh_funded_buyer(&mut svm, PRIVATE_TICKET_PRICE + 50_000_000);
        let code = sample.to_vec();
        let proof = proof_for(&layers, i);
        let code_hash = hash_leaf(&code);
        let ix = Instruction {
            program_id: PROGRAM_ID,
            accounts: RedeemAccs {
                pool,
                redemption_record: redemption_pda(&pool, &code_hash),
                ticket_batch: batch_pda(&pool, i as u64),
                buyer: buyer.pubkey(),
                system_program: SYSTEM_PROGRAM_ID,
            }
            .to_account_metas(None),
            data: RedeemArgs { code, proof }.data(),
        };
        let msg =
            Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
        let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&buyer]).unwrap();
        svm.send_transaction(tx)
            .unwrap_or_else(|e| panic!("redeem #{}: {:?}", i, e));
    }

    // ---- fast-forward past close_time ----
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + PRIVATE_DURATION_SECS + 1;
    svm.set_sysvar(&clock);

    // ---- commit_draw_private ----
    let randomness_pk = Pubkey::new_unique();
    let caller = fresh_funded_buyer(&mut svm, 100_000_000);
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: CommitAccs {
            pool,
            randomness_account: randomness_pk,
            caller: caller.pubkey(),
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: CommitArgs {}.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&caller.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&caller]).unwrap();
    svm.send_transaction(tx).expect("commit_draw_private");

    CommittedPrivateSetup { svm, pool, creator }
}

fn retry(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    caller: &Keypair,
) -> litesvm::types::TransactionResult {
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: RetryAccs {
            pool,
            caller: caller.pubkey(),
        }
        .to_account_metas(None),
        data: RetryArgs {}.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&caller.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[caller]).unwrap();
    svm.send_transaction(tx)
}

fn commit_private(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    randomness_pk: Pubkey,
    caller: &Keypair,
) -> litesvm::types::TransactionResult {
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: CommitAccs {
            pool,
            randomness_account: randomness_pk,
            caller: caller.pubkey(),
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: CommitArgs {}.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&caller.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[caller]).unwrap();
    svm.send_transaction(tx)
}

fn read_private_pool(svm: &litesvm::LiteSVM, addr: Pubkey) -> raffle::PrivatePool {
    let acc = svm.get_account(&addr).expect("pool exists");
    anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
}

/// Bump unix_timestamp by `extra` seconds while keeping slot frozen.
fn bump_unix(svm: &mut litesvm::LiteSVM, extra: i64) {
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp += extra;
    svm.set_sysvar(&clock);
}

#[test]
fn retry_draw_private_before_timeout_fails() {
    let mut setup = setup_committed_private_pool(2);

    // We're already 1s past close_time. Move to 30 min past close — still
    // well below RETRY_TIMEOUT_SECS (1h).
    let mut clock = setup
        .svm
        .get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + PRIVATE_DURATION_SECS + 30 * 60;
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
fn retry_draw_private_after_timeout_resets_state_to_open() {
    let mut setup = setup_committed_private_pool(2);
    bump_unix(&mut setup.svm, RETRY_TIMEOUT_SECS);

    let p_before = read_private_pool(&setup.svm, setup.pool);
    assert_eq!(p_before.state, PoolState::AwaitingVrf);
    assert!(p_before.vrf_request.is_some());
    let pre_vrf_paid = p_before.vrf_paid;
    assert_eq!(pre_vrf_paid, VRF_COST_LAMPORTS, "first commit refunded cap");

    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    retry(&mut setup.svm, setup.pool, &caller).expect("retry succeeds");

    let p_after = read_private_pool(&setup.svm, setup.pool);
    assert_eq!(p_after.state, PoolState::Open, "state reset to Open");
    assert_eq!(p_after.vrf_request, None, "vrf_request cleared");
    assert_eq!(p_after.commit_slot, 0, "commit_slot cleared");
    assert_eq!(
        p_after.vrf_paid, pre_vrf_paid,
        "vrf_paid persists across retry — already-spent fee shouldn't be re-credited"
    );
}

#[test]
fn retry_draw_private_from_open_state_fails() {
    let mut setup = setup_committed_private_pool(2);
    bump_unix(&mut setup.svm, RETRY_TIMEOUT_SECS);

    let caller_a = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    retry(&mut setup.svm, setup.pool, &caller_a).expect("first retry succeeds");

    // Distinct caller so the second retry tx has a unique signature.
    let caller_b = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    let result = retry(&mut setup.svm, setup.pool, &caller_b);
    assert!(
        fails_with_anchor_error(result, ERR_POOL_NOT_AWAITING_VRF),
        "expected PoolNotAwaitingVrf (code {}) on retry from Open",
        ERR_POOL_NOT_AWAITING_VRF,
    );
}

#[test]
fn retry_then_recommit_caps_refund_at_remaining_protocol_fee_private() {
    // 2 tickets × 1 SOL = 2 SOL pot. protocol_fee = 10_000_000 lamports
    // (50 bps). First commit refunded VRF_COST_LAMPORTS = 2_000_000.
    // After retry, second commit caps refund at min(2_000_000,
    // 10_000_000 - 2_000_000) = 2_000_000. Cumulative vrf_paid = 4_000_000.
    let mut setup = setup_committed_private_pool(2);

    let p1 = read_private_pool(&setup.svm, setup.pool);
    assert_eq!(p1.vrf_paid, VRF_COST_LAMPORTS);

    bump_unix(&mut setup.svm, RETRY_TIMEOUT_SECS);
    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    retry(&mut setup.svm, setup.pool, &caller).expect("retry");

    let new_randomness = Pubkey::new_unique();
    let caller2 = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    commit_private(&mut setup.svm, setup.pool, new_randomness, &caller2).expect("recommit");

    let p2 = read_private_pool(&setup.svm, setup.pool);
    let pot = 2u64 * PRIVATE_TICKET_PRICE;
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
