//! Step-10 tests for `settle_draw_private`. Most important: the three-way
//! payout split (winner / treasury / creator).

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::{
            CommitDrawPrivate as CommitAccs, CreatePrivatePool as CreateAccs,
            InitializeProtocol as InitProtoAccs, RedeemInviteCodeOneTicket as RedeemAccs,
            SettleDrawPrivate as SettleAccs,
        },
        constants::{PROTOCOL_FEE_BPS, VRF_COST_LAMPORTS},
        instruction::{
            CommitDrawPrivate as CommitArgs, CreatePrivatePool as CreateArgs,
            InitializeProtocol as InitProtoArgs, RedeemInviteCodeOneTicket as RedeemArgs,
            SettleDrawPrivate as SettleArgs,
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

const ERR_WRONG_WINNING_BATCH: u32 = 6012;
const ERR_STALE_RANDOMNESS: u32 = 6023;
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

struct CommittedPrivate {
    svm: litesvm::LiteSVM,
    creator: Keypair,
    pool: Pubkey,
    treasury: Pubkey,
    randomness_pk: Pubkey,
    commit_slot: u64,
    /// Buyer pubkeys, in redeem order (each redeemed exactly one code → one ticket).
    buyers: Vec<Pubkey>,
}

/// Full pipeline to a committed private pool: init_protocol →
/// create_private_pool (OneCodePerTicket, ticket_price=1 SOL,
/// creator_fee=200bps) → N redeems (each = 1 ticket) →
/// fast-forward → commit_draw_private. Returns everything settle needs.
fn setup_committed_private_pool(num_tickets: usize) -> CommittedPrivate {
    assert!(num_tickets <= SAMPLE_CODES.len());
    let (mut svm, creator) = svm_with_funded_deployer();
    let codes: Vec<&[u8]> = SAMPLE_CODES.to_vec();
    let (_, layers, root) = merkle_tree_from_codes(&codes);

    // ---- initialize_protocol ----
    let treasury = Pubkey::new_unique();
    let vrf_oracle = Pubkey::new_unique();
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: InitProtoAccs {
            config: config_pda(),
            deployer: creator.pubkey(),
            program: PROGRAM_ID,
            program_data: programdata_address(&PROGRAM_ID),
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: InitProtoArgs {
            treasury,
            vrf_oracle,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    svm.send_transaction(tx).expect("init_protocol");

    // ---- create_private_pool (OneCodePerTicket, 1 SOL ticket price, 200bps creator fee) ----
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
            ticket_price: 1_000_000_000, // 1 SOL — chosen so protocol_fee > VRF_COST
            duration: 24 * 60 * 60,
            creator_fee_bps: 200,
            access_mode: AccessMode::OneCodePerTicket,
            merkle_root: root,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    svm.send_transaction(tx).expect("create_private_pool");

    // ---- N redeems (each mints 1 ticket) ----
    let mut buyers = Vec::with_capacity(num_tickets);
    for (i, sample) in SAMPLE_CODES.iter().enumerate().take(num_tickets) {
        let buyer = fresh_funded_buyer(&mut svm, 2_000_000_000);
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
        svm.send_transaction(tx).expect("redeem");
        buyers.push(buyer.pubkey());
    }

    // ---- fast-forward + commit ----
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + 25 * 60 * 60;
    svm.set_sysvar(&clock);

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

    let pool_acc = svm.get_account(&pool).unwrap();
    let p: raffle::PrivatePool =
        anchor_lang::AccountDeserialize::try_deserialize(&mut pool_acc.data.as_slice()).unwrap();
    let commit_slot = p.commit_slot;

    CommittedPrivate {
        svm,
        creator,
        pool,
        treasury,
        randomness_pk,
        commit_slot,
        buyers,
    }
}

#[allow(clippy::too_many_arguments)]
fn settle_private(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    winning_batch: Pubkey,
    winner: Pubkey,
    treasury: Pubkey,
    creator: Pubkey,
    randomness_pk: Pubkey,
    caller: &Keypair,
) -> litesvm::types::TransactionResult {
    let accs = SettleAccs {
        pool,
        winning_batch,
        winner,
        config: config_pda(),
        treasury,
        creator,
        randomness_account: randomness_pk,
        caller: caller.pubkey(),
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accs.to_account_metas(None),
        data: SettleArgs {}.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&caller.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[caller]).unwrap();
    svm.send_transaction(tx)
}

#[test]
fn settle_draw_private_three_way_split_winner_treasury_creator() {
    // 4 tickets at 1 SOL each = 4 SOL pot.
    //   protocol_fee  = 4e9 * 50/10_000 = 20_000_000
    //   creator_fee   = 4e9 * 200/10_000 = 80_000_000
    //   winner_share  = 4e9 - 20_000_000 - 80_000_000 = 3_900_000_000
    //   vrf_paid      = min(VRF_COST_LAMPORTS, protocol_fee) = 2_000_000
    //   treasury_share= 20_000_000 - 2_000_000 = 18_000_000
    let mut setup = setup_committed_private_pool(4);

    // value=2 → winner_id = 2 % 4 = 2 → buyers[2] wins; their batch is at
    // first_ticket_id = 2.
    let reveal_slot = setup.commit_slot + 1;
    mock_switchboard_randomness(
        &mut setup.svm,
        setup.randomness_pk,
        setup.commit_slot,
        reveal_slot,
        2,
    );
    set_test_slot(&mut setup.svm, reveal_slot);

    let winner_pk = setup.buyers[2];
    let winning_batch = batch_pda(&setup.pool, 2);
    let creator_pk = setup.creator.pubkey();

    let winner_before = setup.svm.get_balance(&winner_pk).unwrap();
    let treasury_before = setup.svm.get_balance(&setup.treasury).unwrap_or(0);
    let creator_before = setup.svm.get_balance(&creator_pk).unwrap();
    let pool_before = setup.svm.get_balance(&setup.pool).unwrap();

    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    settle_private(
        &mut setup.svm,
        setup.pool,
        winning_batch,
        winner_pk,
        setup.treasury,
        creator_pk,
        setup.randomness_pk,
        &caller,
    )
    .expect("settle_draw_private");

    let pot: u64 = 4 * 1_000_000_000;
    let protocol_fee = pot * PROTOCOL_FEE_BPS as u64 / 10_000;
    let creator_fee = pot * 200u64 / 10_000;
    let winner_share = pot - protocol_fee - creator_fee;
    let treasury_share = protocol_fee - VRF_COST_LAMPORTS;

    let winner_after = setup.svm.get_balance(&winner_pk).unwrap();
    let treasury_after = setup.svm.get_balance(&setup.treasury).unwrap_or(0);
    let creator_after = setup.svm.get_balance(&creator_pk).unwrap();
    let pool_after = setup.svm.get_balance(&setup.pool).unwrap();

    assert_eq!(
        winner_after - winner_before,
        winner_share,
        "winner gets pot - protocol_fee - creator_fee"
    );
    assert_eq!(
        treasury_after - treasury_before,
        treasury_share,
        "treasury gets protocol_fee - vrf_paid"
    );
    assert_eq!(
        creator_after - creator_before,
        creator_fee,
        "creator gets pot * creator_fee_bps / 10_000"
    );
    assert_eq!(
        pool_before - pool_after,
        winner_share + treasury_share + creator_fee,
        "pool loses winner + treasury + creator (rent retained)"
    );

    let pool_acc = setup.svm.get_account(&setup.pool).unwrap();
    let p: raffle::PrivatePool =
        anchor_lang::AccountDeserialize::try_deserialize(&mut pool_acc.data.as_slice()).unwrap();
    assert_eq!(p.state, PoolState::Resolved);
    assert_eq!(p.winning_ticket, Some(2));
    assert_eq!(p.winner, Some(winner_pk));
}

#[test]
fn settle_draw_private_with_wrong_winning_batch_fails() {
    // value=2 → winner_id=2. Submit batch[3] (buyer 3's range) — must reject.
    let mut setup = setup_committed_private_pool(4);
    let reveal_slot = setup.commit_slot + 1;
    mock_switchboard_randomness(
        &mut setup.svm,
        setup.randomness_pk,
        setup.commit_slot,
        reveal_slot,
        2,
    );
    set_test_slot(&mut setup.svm, reveal_slot);

    let wrong_winner = setup.buyers[3];
    let wrong_batch = batch_pda(&setup.pool, 3);
    let creator_pk = setup.creator.pubkey();

    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    let result = settle_private(
        &mut setup.svm,
        setup.pool,
        wrong_batch,
        wrong_winner,
        setup.treasury,
        creator_pk,
        setup.randomness_pk,
        &caller,
    );
    assert!(
        fails_with_anchor_error(result, ERR_WRONG_WINNING_BATCH),
        "expected WrongWinningBatch (code {}) for batch not containing winner_id",
        ERR_WRONG_WINNING_BATCH,
    );
}

#[test]
fn settle_draw_private_with_zero_creator_fee_pays_only_winner_and_treasury() {
    // Recreate setup but with creator_fee_bps = 0 — the third payout split
    // collapses to zero. Useful regression for the "creator_fee = 0" edge.
    let (mut svm, creator) = svm_with_funded_deployer();
    let codes: Vec<&[u8]> = SAMPLE_CODES.to_vec();
    let (_, layers, root) = merkle_tree_from_codes(&codes);

    // init_protocol
    let treasury = Pubkey::new_unique();
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: InitProtoAccs {
            config: config_pda(),
            deployer: creator.pubkey(),
            program: PROGRAM_ID,
            program_data: programdata_address(&PROGRAM_ID),
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: InitProtoArgs {
            treasury,
            vrf_oracle: Pubkey::new_unique(),
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    svm.send_transaction(tx).unwrap();

    // create pool with creator_fee_bps = 0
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
            ticket_price: 1_000_000_000,
            duration: 24 * 60 * 60,
            creator_fee_bps: 0,
            access_mode: AccessMode::OneCodePerTicket,
            merkle_root: root,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    svm.send_transaction(tx).unwrap();

    // 1 redeem
    let buyer = fresh_funded_buyer(&mut svm, 2_000_000_000);
    let code = SAMPLE_CODES[0].to_vec();
    let proof = proof_for(&layers, 0);
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: RedeemAccs {
            pool,
            redemption_record: redemption_pda(&pool, &hash_leaf(&code)),
            ticket_batch: batch_pda(&pool, 0),
            buyer: buyer.pubkey(),
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: RedeemArgs { code, proof }.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&buyer]).unwrap();
    svm.send_transaction(tx).unwrap();

    // fast-forward + commit
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + 25 * 60 * 60;
    svm.set_sysvar(&clock);
    let randomness_pk = Pubkey::new_unique();
    let cc = fresh_funded_buyer(&mut svm, 100_000_000);
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: CommitAccs {
            pool,
            randomness_account: randomness_pk,
            caller: cc.pubkey(),
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: CommitArgs {}.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&cc.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&cc]).unwrap();
    svm.send_transaction(tx).unwrap();

    let p: raffle::PrivatePool = {
        let acc = svm.get_account(&pool).unwrap();
        anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
    };

    // mock + slot
    let reveal_slot = p.commit_slot + 1;
    mock_switchboard_randomness(&mut svm, randomness_pk, p.commit_slot, reveal_slot, 0);
    set_test_slot(&mut svm, reveal_slot);

    let creator_before = svm.get_balance(&creator.pubkey()).unwrap();
    let caller = fresh_funded_buyer(&mut svm, 100_000_000);
    settle_private(
        &mut svm,
        pool,
        batch_pda(&pool, 0),
        buyer.pubkey(),
        treasury,
        creator.pubkey(),
        randomness_pk,
        &caller,
    )
    .expect("settle");
    let creator_after = svm.get_balance(&creator.pubkey()).unwrap();
    assert_eq!(
        creator_after - creator_before,
        0,
        "creator gets nothing when creator_fee_bps = 0"
    );
}

/// C-2 / D-072: settle_draw_private must reject a randomness account whose
/// `seed_slot` predates the pool's `commit_slot`. Mirrors the public-pool
/// negative test.
#[test]
fn settle_draw_private_with_stale_seed_slot_fails() {
    let mut setup = setup_committed_private_pool(4);
    let reveal_slot = setup.commit_slot + 1;
    let stale_seed_slot = setup.commit_slot - 1;
    mock_switchboard_randomness(
        &mut setup.svm,
        setup.randomness_pk,
        stale_seed_slot,
        reveal_slot,
        2,
    );
    set_test_slot(&mut setup.svm, reveal_slot);

    let winner_pk = setup.buyers[2];
    let winning_batch = batch_pda(&setup.pool, 2);
    let creator_pk = setup.creator.pubkey();

    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    let result = settle_private(
        &mut setup.svm,
        setup.pool,
        winning_batch,
        winner_pk,
        setup.treasury,
        creator_pk,
        setup.randomness_pk,
        &caller,
    );
    assert!(
        fails_with_anchor_error(result, ERR_STALE_RANDOMNESS),
        "expected StaleRandomness (code {}) when seed_slot < commit_slot",
        ERR_STALE_RANDOMNESS,
    );
}
