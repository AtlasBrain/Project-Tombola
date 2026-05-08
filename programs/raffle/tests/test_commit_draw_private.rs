//! Step-10 tests for `commit_draw_private`. Closely mirrors the public-pool
//! commit tests but uses a private (OneCodePerTicket) pool as the source of
//! tickets to keep the setup compact.

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::{
            CommitDrawPrivate as CommitAccs, CreatePrivatePool as CreateAccs,
            RedeemInviteCodeOneTicket as RedeemAccs,
        },
        constants::{TICKET_PRICE_LAMPORTS, VRF_COST_LAMPORTS},
        instruction::{
            CommitDrawPrivate as CommitArgs, CreatePrivatePool as CreateArgs,
            RedeemInviteCodeOneTicket as RedeemArgs,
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

const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");

const SAMPLE_CODES: [&[u8]; 4] = [b"a-code", b"b-code", b"c-code", b"d-code"];

/// Build a OneCodePerTicket private pool with `num_tickets` redeemed (each
/// redeem mints exactly one ticket). Fast-forwards past close_time. Returns
/// (svm, pool).
fn setup_one_code_pool_with_tickets(
    num_tickets: usize,
    ticket_price: u64,
) -> (litesvm::LiteSVM, Pubkey) {
    assert!(num_tickets <= SAMPLE_CODES.len(), "increase SAMPLE_CODES");
    let (mut svm, creator) = svm_with_funded_deployer();
    let codes_slice: Vec<&[u8]> = SAMPLE_CODES.to_vec();
    let (_, layers, root) = merkle_tree_from_codes(&codes_slice);

    let pool_id = 0u64;
    let pool = private_pool_pda(&creator.pubkey(), pool_id);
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
            ticket_price,
            duration: 24 * 60 * 60,
            creator_fee_bps: 200,
            access_mode: AccessMode::OneCodePerTicket,
            merkle_root: root,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    svm.send_transaction(tx).expect("create pool");

    for (i, sample) in SAMPLE_CODES.iter().enumerate().take(num_tickets) {
        let buyer = fresh_funded_buyer(&mut svm, ticket_price + 50_000_000);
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

    // Fast-forward past close_time (created with 24h duration).
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + 25 * 60 * 60;
    svm.set_sysvar(&clock);

    (svm, pool)
}

fn commit_private(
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

#[test]
fn commit_draw_private_transitions_to_awaiting_vrf_and_records_randomness() {
    // 4 tickets at 1 SOL each = 4 SOL pot. protocol_fee = 20M lamports
    // > VRF_COST_LAMPORTS, so refund = full VRF_COST_LAMPORTS.
    let (mut svm, pool) = setup_one_code_pool_with_tickets(4, 1_000_000_000);
    let caller = fresh_funded_buyer(&mut svm, 100_000_000);
    let randomness_pk = Pubkey::new_unique();
    mock_switchboard_randomness(&mut svm, randomness_pk, 0, 0, 0);

    commit_private(&mut svm, pool, randomness_pk, &caller).expect("commit");

    let p = read_private_pool(&svm, pool);
    assert_eq!(p.state, PoolState::AwaitingVrf);
    assert_eq!(p.vrf_request, Some(randomness_pk));
    assert!(p.commit_slot > 0);
    assert_eq!(p.vrf_paid, VRF_COST_LAMPORTS);
}

/// D-066 / HIGH-1: same garbage-account guard for private pools, where the
/// failure mode (no retry path) makes the DoS strictly worse than for public.
#[test]
fn commit_draw_private_with_uninitialized_randomness_account_fails() {
    const ERR_INVALID_RANDOMNESS_ACCOUNT: u32 = 6010;
    let (mut svm, pool) = setup_one_code_pool_with_tickets(4, 1_000_000_000);
    let caller = fresh_funded_buyer(&mut svm, 100_000_000);
    let randomness_pk = Pubkey::new_unique();
    // No mock.

    let result = commit_private(&mut svm, pool, randomness_pk, &caller);
    let failed_with_expected_code = match result {
        Ok(_) => false,
        Err(meta) => meta.meta.logs.iter().any(|l| {
            l.contains(&format!(
                "Error Number: {}",
                ERR_INVALID_RANDOMNESS_ACCOUNT
            ))
        }),
    };
    assert!(
        failed_with_expected_code,
        "expected InvalidRandomnessAccount (code {}) for uninitialized account",
        ERR_INVALID_RANDOMNESS_ACCOUNT,
    );

    let p = read_private_pool(&svm, pool);
    assert_eq!(p.state, PoolState::Open, "pool stayed Open");
    assert_eq!(p.vrf_request, None);
}

#[test]
fn commit_draw_private_zero_ticket_pool_short_circuits_to_resolved() {
    let (mut svm, pool) = setup_one_code_pool_with_tickets(0, TICKET_PRICE_LAMPORTS);
    let caller = fresh_funded_buyer(&mut svm, 100_000_000);

    commit_private(&mut svm, pool, Pubkey::new_unique(), &caller)
        .expect("commit on empty private pool");

    let p = read_private_pool(&svm, pool);
    assert_eq!(p.state, PoolState::Resolved);
    assert_eq!(p.winner, None);
    assert_eq!(p.vrf_paid, 0);
}
