//! HIGH-3 / D-068 tests for `retry_draw_private`. Mirror of `test_retry_draw_public`
//! adapted for private pools. Covers:
//!   - retry before `close_time + RETRY_TIMEOUT_SECS` fails with `RetryNotElapsed`
//!   - retry after timeout: AwaitingVrf → Open, vrf_request cleared, vrf_paid retained
//!   - retry from non-AwaitingVrf state fails with `PoolNotAwaitingVrf`
//!
//! Without `retry_draw_private`, a private pool stuck in AwaitingVrf
//! (Switchboard outage, attacker-bound garbage account, oracle slashing)
//! would have its pot permanently locked — this is the HIGH-3 fund-lock
//! mitigation from the 2026-05-08 ultrareview.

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
        constants::{RETRY_TIMEOUT_SECS, TICKET_PRICE_LAMPORTS, VRF_COST_LAMPORTS},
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

fn retry_private(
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
        data: RetryArgs {}.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&caller.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[caller]).unwrap();
    svm.send_transaction(tx)
}

fn read_private_pool(svm: &litesvm::LiteSVM, addr: Pubkey) -> raffle::PrivatePool {
    let acc = svm.get_account(&addr).expect("pool exists");
    anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
}

/// Build a 4-ticket OneCodePerTicket private pool with 1-SOL ticket price,
/// fast-forwarded past close_time, then commit_draw'd into AwaitingVrf with
/// a valid Switchboard mock. Returns (svm, pool, randomness_pk).
fn setup_committed_private_pool() -> (litesvm::LiteSVM, Pubkey, Pubkey) {
    let (mut svm, creator) = svm_with_funded_deployer();
    let codes_slice: Vec<&[u8]> = SAMPLE_CODES.to_vec();
    let (_, layers, root) = merkle_tree_from_codes(&codes_slice);

    let pool_id = 0u64;
    let pool = private_pool_pda(&creator.pubkey(), pool_id);
    let ticket_price = 1_000_000_000u64;
    svm.send_transaction(
        VersionedTransaction::try_new(
            VersionedMessage::Legacy(Message::new_with_blockhash(
                &[Instruction {
                    program_id: PROGRAM_ID,
                    accounts: CreateAccs {
                        pool,
                        creator: creator.pubkey(),
                        system_program: SYSTEM_PROGRAM_ID,
                    }
                    .to_account_metas(None),
                    data: CreateArgs {
                        pool_id,
                        ticket_price,
                        duration: 24 * 60 * 60,
                        creator_fee_bps: 200,
                        access_mode: AccessMode::OneCodePerTicket,
                        merkle_root: root,
                    }
                    .data(),
                }],
                Some(&creator.pubkey()),
                &svm.latest_blockhash(),
            )),
            &[&creator],
        )
        .unwrap(),
    )
    .expect("create pool");

    for (i, sample) in SAMPLE_CODES.iter().enumerate() {
        let buyer = fresh_funded_buyer(&mut svm, ticket_price + 50_000_000);
        let code = sample.to_vec();
        let proof = proof_for(&layers, i);
        let code_hash = hash_leaf(&code);
        svm.send_transaction(
            VersionedTransaction::try_new(
                VersionedMessage::Legacy(Message::new_with_blockhash(
                    &[Instruction {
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
                    }],
                    Some(&buyer.pubkey()),
                    &svm.latest_blockhash(),
                )),
                &[&buyer],
            )
            .unwrap(),
        )
        .unwrap_or_else(|e| panic!("redeem #{}: {:?}", i, e));
    }

    // Fast-forward past close_time.
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + 25 * 60 * 60;
    svm.set_sysvar(&clock);

    // Commit with a valid Switchboard mock.
    let randomness_pk = Pubkey::new_unique();
    mock_switchboard_randomness(&mut svm, randomness_pk, 0, 0, 0);
    let caller = fresh_funded_buyer(&mut svm, 100_000_000);
    svm.send_transaction(
        VersionedTransaction::try_new(
            VersionedMessage::Legacy(Message::new_with_blockhash(
                &[Instruction {
                    program_id: PROGRAM_ID,
                    accounts: CommitAccs {
                        pool,
                        randomness_account: randomness_pk,
                        caller: caller.pubkey(),
                        system_program: SYSTEM_PROGRAM_ID,
                    }
                    .to_account_metas(None),
                    data: CommitArgs {}.data(),
                }],
                Some(&caller.pubkey()),
                &svm.latest_blockhash(),
            )),
            &[&caller],
        )
        .unwrap(),
    )
    .expect("commit");

    (svm, pool, randomness_pk)
}

fn set_unix(svm: &mut litesvm::LiteSVM, ts: i64) {
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = ts;
    svm.set_sysvar(&clock);
}

// Pool was created with close_time = TEST_CLOCK_UNIX + 24h. The setup
// fast-forwarded clock to TEST_CLOCK_UNIX + 25h then committed. Retry is
// allowed when now >= close_time + RETRY_TIMEOUT_SECS = TEST_CLOCK_UNIX +
// 25h (1h timeout after close).
const POOL_CLOSE_AT: i64 = TEST_CLOCK_UNIX + 24 * 3600;

#[test]
fn retry_draw_private_before_timeout_fails() {
    let (mut svm, pool, _) = setup_committed_private_pool();
    // close + 30min — within the 1h timeout window, retry must reject.
    set_unix(&mut svm, POOL_CLOSE_AT + 30 * 60);
    let caller = fresh_funded_buyer(&mut svm, 100_000_000);
    let result = retry_private(&mut svm, pool, &caller);
    assert!(
        fails_with_anchor_error(result, ERR_RETRY_NOT_ELAPSED),
        "expected RetryNotElapsed (code {}) before timeout",
        ERR_RETRY_NOT_ELAPSED,
    );
}

#[test]
fn retry_draw_private_after_timeout_resets_to_open() {
    let (mut svm, pool, _) = setup_committed_private_pool();
    let p_before = read_private_pool(&svm, pool);
    assert_eq!(p_before.state, PoolState::AwaitingVrf);
    assert_eq!(p_before.vrf_paid, VRF_COST_LAMPORTS, "first commit refund");

    // close + RETRY_TIMEOUT + 1min — well past the 1h timeout.
    set_unix(&mut svm, POOL_CLOSE_AT + RETRY_TIMEOUT_SECS + 60);
    let caller = fresh_funded_buyer(&mut svm, 100_000_000);
    retry_private(&mut svm, pool, &caller).expect("retry");

    let p_after = read_private_pool(&svm, pool);
    assert_eq!(p_after.state, PoolState::Open);
    assert_eq!(p_after.vrf_request, None);
    assert_eq!(p_after.commit_slot, 0);
    // vrf_paid retained — next commit's refund cap is protocol_fee - vrf_paid.
    assert_eq!(p_after.vrf_paid, VRF_COST_LAMPORTS);
    // Pot stays — funds aren't lost.
    assert_eq!(p_after.total_tickets, p_before.total_tickets);
    assert_eq!(p_after.total_pot, p_before.total_pot);
}

#[test]
fn retry_draw_private_from_open_state_fails() {
    // Build an Open pool without committing.
    let (mut svm, creator) = svm_with_funded_deployer();
    let codes_slice: Vec<&[u8]> = SAMPLE_CODES.to_vec();
    let (_, _, root) = merkle_tree_from_codes(&codes_slice);
    let pool_id = 0u64;
    let pool = private_pool_pda(&creator.pubkey(), pool_id);
    svm.send_transaction(
        VersionedTransaction::try_new(
            VersionedMessage::Legacy(Message::new_with_blockhash(
                &[Instruction {
                    program_id: PROGRAM_ID,
                    accounts: CreateAccs {
                        pool,
                        creator: creator.pubkey(),
                        system_program: SYSTEM_PROGRAM_ID,
                    }
                    .to_account_metas(None),
                    data: CreateArgs {
                        pool_id,
                        ticket_price: TICKET_PRICE_LAMPORTS,
                        duration: 24 * 60 * 60,
                        creator_fee_bps: 0,
                        access_mode: AccessMode::OneCodePerTicket,
                        merkle_root: root,
                    }
                    .data(),
                }],
                Some(&creator.pubkey()),
                &svm.latest_blockhash(),
            )),
            &[&creator],
        )
        .unwrap(),
    )
    .expect("create pool");

    // Pool is Open. Retry must reject regardless of clock.
    set_unix(&mut svm, TEST_CLOCK_UNIX + 30 * 3600); // way past anything
    let caller = fresh_funded_buyer(&mut svm, 100_000_000);
    let result = retry_private(&mut svm, pool, &caller);
    assert!(
        fails_with_anchor_error(result, ERR_POOL_NOT_AWAITING_VRF),
        "expected PoolNotAwaitingVrf (code {}) when state is Open",
        ERR_POOL_NOT_AWAITING_VRF,
    );
}
