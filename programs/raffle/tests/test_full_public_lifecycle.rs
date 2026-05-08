//! Step-6 E2E test: a single test that chains every public-pool instruction
//! from steps 1–5 in sequence and verifies state at each step.
//!
//! Each individual instruction has unit tests in its own file. The point of
//! this test is to catch regressions in the *composition* — places where a
//! field written in step N is read in step N+M and a name/format change
//! breaks the link. Run-time is roughly the sum of the individual setups
//! (~50–100ms total), tolerable as a single canary.
//!
//! Flow:
//!   1. initialize_protocol (sets treasury, vrf_oracle)
//!   2. initialize_public_pool (Weekly, round 1)
//!   3. buy_ticket_public × 2 (alice 30, bob 70 → 100 tickets total)
//!   4. fast-forward past close_time
//!   5. commit_draw_public (binds randomness account; refunds caller from fee)
//!   6. mock the Switchboard randomness account (value=42 → winner_id = 42)
//!   7. settle_draw_public (bob's batch wins; payouts split 99.5%/0.5%-vrf)
//!   8. reopen_public_pool (round 2 opens at round1.close + DURATION_WEEKLY)
//!   9. buy_ticket_public in round 2 (verify the new pool actually accepts buys)

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::{
            BuyTicketPublic as BuyAccs, CommitDrawPublic as CommitAccs,
            InitializePublicPool as InitPoolAccs, ReopenPublicPool as ReopenAccs,
            SettleDrawPublic as SettleAccs,
        },
        constants::{DURATION_WEEKLY, PROTOCOL_FEE_BPS, TICKET_PRICE_LAMPORTS, VRF_COST_LAMPORTS},
        instruction::{
            BuyTicketPublic as BuyArgs, CommitDrawPublic as CommitArgs,
            InitializePublicPool as InitPoolArgs, ReopenPublicPool as ReopenArgs,
            SettleDrawPublic as SettleArgs,
        },
        state::PoolState,
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");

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

fn send(svm: &mut litesvm::LiteSVM, ix: Instruction, signers: &[&Keypair]) {
    let payer = signers[0].pubkey();
    let blockhash = svm.latest_blockhash();
    let msg = Message::new_with_blockhash(&[ix], Some(&payer), &blockhash);
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), signers).unwrap();
    svm.send_transaction(tx)
        .unwrap_or_else(|e| panic!("tx failed: {:?}", e));
}

#[test]
fn full_public_pool_lifecycle_completes_two_rounds() {
    use raffle::accounts::InitializeProtocol as InitProtoAccs;
    use raffle::instruction::InitializeProtocol as InitProtoArgs;

    let (mut svm, deployer) = svm_with_funded_deployer();

    // ====================================================================
    // 1. initialize_protocol
    // ====================================================================
    let treasury = Pubkey::new_unique();
    let vrf_oracle = Pubkey::new_unique();
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: InitProtoAccs {
                config: config_pda(),
                deployer: deployer.pubkey(),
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
        },
        &[&deployer],
    );

    let cfg_acc = svm.get_account(&config_pda()).expect("config");
    let cfg: raffle::ProtocolConfig =
        anchor_lang::AccountDeserialize::try_deserialize(&mut cfg_acc.data.as_slice()).unwrap();
    assert_eq!(cfg.treasury, treasury);
    assert_eq!(cfg.vrf_oracle, vrf_oracle);
    assert_eq!(cfg.protocol_fee_bps, PROTOCOL_FEE_BPS);

    // ====================================================================
    // 2. initialize_public_pool (Weekly, round 1)
    // ====================================================================
    let pool_type = 0u8;
    let round1_close = TEST_CLOCK_UNIX + DURATION_WEEKLY;
    let round1_pool = pool_pda(pool_type, 1);
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: InitPoolAccs {
                counter: counter_pda(pool_type),
                pool: round1_pool,
                payer: deployer.pubkey(),
                program: PROGRAM_ID,
                program_data: programdata_address(&PROGRAM_ID),
                system_program: SYSTEM_PROGRAM_ID,
            }
            .to_account_metas(None),
            data: InitPoolArgs {
                pool_type,
                first_close_time: round1_close,
            }
            .data(),
        },
        &[&deployer],
    );

    assert_eq!(read_counter(&svm, pool_type).current_round, 1);
    let r1 = read_pool(&svm, round1_pool);
    assert_eq!(r1.state, PoolState::Open);
    assert_eq!(r1.close_time, round1_close);

    // ====================================================================
    // 3. buy_ticket_public × 2 (alice 30, bob 70)
    // ====================================================================
    let alice = fresh_funded_buyer(&mut svm, 1_000_000_000);
    let bob = fresh_funded_buyer(&mut svm, 1_500_000_000);

    // Alice 30 → batch [0..=29]
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: BuyAccs {
                pool: round1_pool,
                ticket_batch: batch_pda(&round1_pool, 0),
                buyer: alice.pubkey(),
                system_program: SYSTEM_PROGRAM_ID,
            }
            .to_account_metas(None),
            data: BuyArgs {
                pool_type,
                round: 1,
                quantity: 30,
            }
            .data(),
        },
        &[&alice],
    );
    // Bob 70 → batch [30..=99]
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: BuyAccs {
                pool: round1_pool,
                ticket_batch: batch_pda(&round1_pool, 30),
                buyer: bob.pubkey(),
                system_program: SYSTEM_PROGRAM_ID,
            }
            .to_account_metas(None),
            data: BuyArgs {
                pool_type,
                round: 1,
                quantity: 70,
            }
            .data(),
        },
        &[&bob],
    );

    let r1_post_buys = read_pool(&svm, round1_pool);
    assert_eq!(r1_post_buys.total_tickets, 100);
    assert_eq!(r1_post_buys.total_pot, 100 * TICKET_PRICE_LAMPORTS);

    // ====================================================================
    // 4. fast-forward past close_time
    // ====================================================================
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = round1_close + 60;
    svm.set_sysvar(&clock);

    // ====================================================================
    // 5. commit_draw_public
    // ====================================================================
    let randomness_pk = Pubkey::new_unique();
    // D-066: pre-mock so commit's discriminator validation passes; we re-mock
    // with the real seed_slot/reveal_slot/value before settle.
    mock_switchboard_randomness(&mut svm, randomness_pk, 0, 0, 0);
    let commit_caller = fresh_funded_buyer(&mut svm, 100_000_000);
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: CommitAccs {
                pool: round1_pool,
                randomness_account: randomness_pk,
                caller: commit_caller.pubkey(),
                system_program: SYSTEM_PROGRAM_ID,
            }
            .to_account_metas(None),
            data: CommitArgs {
                pool_type,
                round: 1,
            }
            .data(),
        },
        &[&commit_caller],
    );

    let r1_committed = read_pool(&svm, round1_pool);
    assert_eq!(r1_committed.state, PoolState::AwaitingVrf);
    assert_eq!(r1_committed.vrf_request, Some(randomness_pk));
    assert_eq!(r1_committed.vrf_paid, VRF_COST_LAMPORTS);

    // ====================================================================
    // 6. mock Switchboard randomness — value=42 → winner_id = 42 % 100 = 42
    //    Bob's range [30..=99] contains 42, so Bob wins.
    // ====================================================================
    let reveal_slot = r1_committed.commit_slot + 2;
    mock_switchboard_randomness(
        &mut svm,
        randomness_pk,
        r1_committed.commit_slot + 1,
        reveal_slot,
        42,
    );
    set_test_slot(&mut svm, reveal_slot);

    // ====================================================================
    // 7. settle_draw_public — Bob wins, gets 99.5% of pot, treasury gets
    //    0.5% - vrf_paid (= 5_000_000 - 2_000_000 = 3_000_000)
    // ====================================================================
    let bob_balance_before = svm.get_balance(&bob.pubkey()).unwrap();
    let treasury_before = svm.get_balance(&treasury).unwrap_or(0);
    let pool_before = svm.get_balance(&round1_pool).unwrap();
    let bob_batch = batch_pda(&round1_pool, 30);

    let settle_caller = fresh_funded_buyer(&mut svm, 100_000_000);
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: SettleAccs {
                pool: round1_pool,
                winning_batch: bob_batch,
                winner: bob.pubkey(),
                config: config_pda(),
                treasury,
                randomness_account: randomness_pk,
                caller: settle_caller.pubkey(),
            }
            .to_account_metas(None),
            data: SettleArgs {
                pool_type,
                round: 1,
            }
            .data(),
        },
        &[&settle_caller],
    );

    let r1_resolved = read_pool(&svm, round1_pool);
    assert_eq!(r1_resolved.state, PoolState::Resolved);
    assert_eq!(r1_resolved.winning_ticket, Some(42));
    assert_eq!(r1_resolved.winner, Some(bob.pubkey()));

    let pot = 100 * TICKET_PRICE_LAMPORTS;
    let protocol_fee = pot * PROTOCOL_FEE_BPS as u64 / 10_000;
    let winner_share = pot - protocol_fee;
    let treasury_share = protocol_fee - VRF_COST_LAMPORTS;

    let bob_balance_after = svm.get_balance(&bob.pubkey()).unwrap();
    let treasury_after = svm.get_balance(&treasury).unwrap_or(0);
    let pool_after = svm.get_balance(&round1_pool).unwrap();

    assert_eq!(bob_balance_after - bob_balance_before, winner_share);
    assert_eq!(treasury_after - treasury_before, treasury_share);
    assert_eq!(pool_before - pool_after, winner_share + treasury_share);

    // ====================================================================
    // 8. reopen_public_pool — round 2 opens at round1.close + DURATION_WEEKLY
    // ====================================================================
    let round2_pool = pool_pda(pool_type, 2);
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: ReopenAccs {
                counter: counter_pda(pool_type),
                previous_pool: round1_pool,
                new_pool: round2_pool,
                payer: deployer.pubkey(),
                system_program: SYSTEM_PROGRAM_ID,
            }
            .to_account_metas(None),
            data: ReopenArgs { pool_type }.data(),
        },
        &[&deployer],
    );

    assert_eq!(read_counter(&svm, pool_type).current_round, 2);
    let r2 = read_pool(&svm, round2_pool);
    assert_eq!(r2.state, PoolState::Open);
    assert_eq!(r2.round_number, 2);
    // D-071 / MEDIUM-4: catch-up reopen. The test fast-forwarded clock to
    // round1_close + 60 before reopening, so the new close is `now +
    // DURATION_WEEKLY` (the snap-forward branch), not `prev.close + duration`.
    let now_at_reopen = TEST_CLOCK_UNIX + 7 * 86_400 + 60;
    assert_eq!(r2.close_time, now_at_reopen + DURATION_WEEKLY);
    assert_eq!(r2.total_tickets, 0);
    assert_eq!(r2.total_pot, 0);

    // ====================================================================
    // 9. buy in round 2 — confirm the new pool actually accepts purchases
    // ====================================================================
    let charlie = fresh_funded_buyer(&mut svm, 200_000_000);
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: BuyAccs {
                pool: round2_pool,
                ticket_batch: batch_pda(&round2_pool, 0),
                buyer: charlie.pubkey(),
                system_program: SYSTEM_PROGRAM_ID,
            }
            .to_account_metas(None),
            data: BuyArgs {
                pool_type,
                round: 2,
                quantity: 5,
            }
            .data(),
        },
        &[&charlie],
    );

    let r2_post_buy = read_pool(&svm, round2_pool);
    assert_eq!(r2_post_buy.total_tickets, 5);
    assert_eq!(r2_post_buy.total_pot, 5 * TICKET_PRICE_LAMPORTS);

    // Round 1's resolved record still exists and unchanged.
    let r1_after_round2_buy = read_pool(&svm, round1_pool);
    assert_eq!(r1_after_round2_buy.state, PoolState::Resolved);
    assert_eq!(r1_after_round2_buy.winner, Some(bob.pubkey()));
}
