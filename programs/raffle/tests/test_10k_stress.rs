//! Step-12 audit-prep stress test: 10 000 single-ticket purchases in one
//! Weekly public pool round, then a clean draw + settle.
//!
//! Spec line 311: "simulate a pool with 10,000 ticket purchases and verify
//! draw resolution." Resolves the open-item from spec line 304 ("Ticket-batch
//! lookup mechanism beyond 10k batches") by demonstrating that:
//!
//!   1. The program accepts 10 000 sequential `buy_ticket_public(1)` calls
//!      without hitting LiteSVM OOM, CU starvation, or rent-exemption issues.
//!   2. `settle_draw_public` correctly resolves a winner whose batch lives
//!      at an arbitrary index in the 10 000-batch population.
//!   3. The off-chain client-side batch scan (find batch containing winner_id)
//!      remains O(n) but fits within reasonable wall-clock for n=10 000.
//!
//! This test is `#[ignore]`'d so a normal `cargo test` doesn't pay its cost
//! (~30–120s wall-clock + ~150 MB RAM). Opt in:
//!
//!   cargo test --release --test test_10k_stress -- --ignored --nocapture
//!
//! Released-mode run is ~3× faster; `--nocapture` lets the progress prints
//! through so a stalled run is obvious.

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::{
            BuyTicketPublic as BuyAccs, CommitDrawPublic as CommitAccs,
            InitializePublicPool as InitPoolAccs, SettleDrawPublic as SettleAccs,
        },
        constants::{DURATION_WEEKLY, PROTOCOL_FEE_BPS, TICKET_PRICE_LAMPORTS, VRF_COST_LAMPORTS},
        instruction::{
            BuyTicketPublic as BuyArgs, CommitDrawPublic as CommitArgs,
            InitializePublicPool as InitPoolArgs, SettleDrawPublic as SettleArgs,
        },
        state::PoolState,
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
    std::time::Instant,
};

const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");
const N_BATCHES: u64 = 10_000;

fn read_pool(svm: &litesvm::LiteSVM, pool: Pubkey) -> raffle::PublicPool {
    let acc = svm.get_account(&pool).expect("pool exists");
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
#[ignore = "audit-prep stress test (~30–120s); opt in with --ignored"]
fn ten_thousand_batches_resolve_correctly() {
    use raffle::accounts::InitializeProtocol as InitProtoAccs;
    use raffle::instruction::InitializeProtocol as InitProtoArgs;

    let total_start = Instant::now();
    let (mut svm, deployer) = svm_with_funded_deployer();

    // ---- 1. Init protocol ----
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

    // ---- 2. Init weekly pool, round 1 ----
    let pool_type = 0u8;
    let close_time = TEST_CLOCK_UNIX + DURATION_WEEKLY;
    let pool = pool_pda(pool_type, 1);
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: InitPoolAccs {
                counter: counter_pda(pool_type),
                pool,
                payer: deployer.pubkey(),
                program: PROGRAM_ID,
                program_data: programdata_address(&PROGRAM_ID),
                system_program: SYSTEM_PROGRAM_ID,
            }
            .to_account_metas(None),
            data: InitPoolArgs {
                pool_type,
                first_close_time: close_time,
            }
            .data(),
        },
        &[&deployer],
    );

    // ---- 3. Single buyer, fund for 10 000 tickets + tx fees + rent ----
    // Each ticket: 0.01 SOL pot + ~0.0014 SOL rent for the batch + ~0.000005 SOL fee.
    // 10 000 tickets ⇒ 100 SOL pot + 14 SOL rent + 0.05 SOL fees ≈ 115 SOL total.
    let buyer = fresh_funded_buyer(&mut svm, 200_000_000_000); // 200 SOL

    eprintln!("[stress] buying {} tickets...", N_BATCHES);
    let buy_start = Instant::now();
    for i in 0..N_BATCHES {
        send(
            &mut svm,
            Instruction {
                program_id: PROGRAM_ID,
                accounts: BuyAccs {
                    pool,
                    ticket_batch: batch_pda(&pool, i),
                    buyer: buyer.pubkey(),
                    system_program: SYSTEM_PROGRAM_ID,
                }
                .to_account_metas(None),
                data: BuyArgs {
                    pool_type,
                    round: 1,
                    quantity: 1,
                }
                .data(),
            },
            &[&buyer],
        );
        if (i + 1) % 1_000 == 0 {
            eprintln!(
                "[stress]   {} / {} buys ({:.1}s elapsed)",
                i + 1,
                N_BATCHES,
                buy_start.elapsed().as_secs_f64()
            );
        }
    }
    eprintln!(
        "[stress] all {} buys done in {:.1}s",
        N_BATCHES,
        buy_start.elapsed().as_secs_f64()
    );

    let after_buys = read_pool(&svm, pool);
    assert_eq!(after_buys.total_tickets, N_BATCHES);
    assert_eq!(after_buys.total_pot, N_BATCHES * TICKET_PRICE_LAMPORTS);

    // ---- 4. Fast-forward past close_time ----
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = close_time + 60;
    svm.set_sysvar(&clock);

    // ---- 5. Commit draw ----
    let randomness_pk = Pubkey::new_unique();
    // D-066: pre-mock so commit's discriminator validation passes; we re-mock
    // with real values before settle.
    mock_switchboard_randomness(&mut svm, randomness_pk, 0, 0, 0);
    let commit_caller = fresh_funded_buyer(&mut svm, 100_000_000);
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: CommitAccs {
                pool,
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

    let committed = read_pool(&svm, pool);
    assert_eq!(committed.state, PoolState::AwaitingVrf);

    // ---- 6. Mock Switchboard reveal — pick a winner near the END of the
    //         batch population so settle has to verify a high-index batch
    //         (stresses the off-chain "find the right batch" client task).
    let winner_id: u64 = N_BATCHES - 1; // batch #9999, the very last batch
    let reveal_slot = committed.commit_slot + 2;
    mock_switchboard_randomness(
        &mut svm,
        randomness_pk,
        committed.commit_slot + 1,
        reveal_slot,
        winner_id, // value % N_BATCHES = N_BATCHES - 1
    );
    set_test_slot(&mut svm, reveal_slot);

    // ---- 7. Off-chain batch scan: find the batch whose [first..=last] range
    //         contains winner_id. With single-ticket buys, this is O(n) but
    //         each lookup is O(log n) via PDA derivation. We measure it.
    let scan_start = Instant::now();
    let winning_batch_pda = {
        let mut found = None;
        for batch_first in 0..N_BATCHES {
            let candidate = batch_pda(&pool, batch_first);
            let acc = svm.get_account(&candidate).expect("batch exists");
            let batch: raffle::TicketBatch =
                anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap();
            if batch.first_ticket_id <= winner_id && winner_id <= batch.last_ticket_id {
                found = Some(candidate);
                break;
            }
        }
        found.expect("scanned all batches without finding winner")
    };
    eprintln!(
        "[stress] off-chain batch scan ({}=last) took {:.1}s",
        winner_id,
        scan_start.elapsed().as_secs_f64()
    );

    // ---- 8. Settle ----
    let settle_caller = fresh_funded_buyer(&mut svm, 100_000_000);
    let buyer_balance_before = svm.get_balance(&buyer.pubkey()).unwrap();
    let treasury_before = svm.get_balance(&treasury).unwrap_or(0);

    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: SettleAccs {
                pool,
                winning_batch: winning_batch_pda,
                winner: buyer.pubkey(),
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

    // ---- 9. Assertions ----
    let resolved = read_pool(&svm, pool);
    assert_eq!(resolved.state, PoolState::Resolved);
    assert_eq!(resolved.winning_ticket, Some(winner_id));
    assert_eq!(resolved.winner, Some(buyer.pubkey()));

    let pot = N_BATCHES * TICKET_PRICE_LAMPORTS;
    let protocol_fee = pot * PROTOCOL_FEE_BPS as u64 / 10_000;
    let winner_share = pot - protocol_fee;
    let treasury_share = protocol_fee - VRF_COST_LAMPORTS;

    let buyer_balance_after = svm.get_balance(&buyer.pubkey()).unwrap();
    let treasury_after = svm.get_balance(&treasury).unwrap_or(0);

    assert_eq!(buyer_balance_after - buyer_balance_before, winner_share);
    assert_eq!(treasury_after - treasury_before, treasury_share);

    eprintln!(
        "[stress] PASS — total wall-clock {:.1}s, pot={} lamports, fee={}",
        total_start.elapsed().as_secs_f64(),
        pot,
        protocol_fee,
    );
}
