//! Step-10 E2E test: a single test that chains the full WhitelistMode
//! private-pool flow end-to-end. Complements settle_draw_private's
//! three-way-payout test (which uses OneCodePerTicket).
//!
//! Flow:
//!   1. initialize_protocol
//!   2. create_private_pool (WhitelistMode, creator_fee_bps=100, pot=10 SOL)
//!   3. alice + bob redeem distinct codes → both get Whitelisted PDAs
//!   4. buy_ticket_private: alice buys 3 (batch [0..=2]), bob buys 7 (batch [3..=9])
//!   5. fast-forward past close_time
//!   6. commit_draw_private
//!   7. mock VRF: value=8 → winner_id = 8 → bob's batch [3..=9] wins
//!   8. settle_draw_private: bob 99% (winner) / treasury 0.5%-vrf / creator 1%
//!   9. verify all three payouts arrive at the right pubkeys

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::{
            BuyTicketPrivate as BuyAccs, CommitDrawPrivate as CommitAccs,
            CreatePrivatePool as CreateAccs, InitializeProtocol as InitProtoAccs,
            RedeemInviteCodeWhitelist as RedeemAccs, SettleDrawPrivate as SettleAccs,
        },
        constants::{PROTOCOL_FEE_BPS, VRF_COST_LAMPORTS},
        instruction::{
            BuyTicketPrivate as BuyArgs, CommitDrawPrivate as CommitArgs,
            CreatePrivatePool as CreateArgs, InitializeProtocol as InitProtoArgs,
            RedeemInviteCodeWhitelist as RedeemArgs, SettleDrawPrivate as SettleArgs,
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
const TICKET_PRICE: u64 = 1_000_000_000; // 1 SOL — chosen so protocol_fee > VRF_COST_LAMPORTS

fn send(svm: &mut litesvm::LiteSVM, ix: Instruction, signers: &[&Keypair]) {
    let payer = signers[0].pubkey();
    let blockhash = svm.latest_blockhash();
    let msg = Message::new_with_blockhash(&[ix], Some(&payer), &blockhash);
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), signers).unwrap();
    svm.send_transaction(tx)
        .unwrap_or_else(|e| panic!("tx failed: {:?}", e));
}

#[test]
fn full_private_pool_whitelist_lifecycle_pays_three_ways() {
    let (mut svm, creator) = svm_with_funded_deployer();

    // codes[0] for alice, codes[1] for bob (build a 4-leaf tree even though
    // only 2 are used).
    let codes: Vec<&[u8]> = vec![b"alice-code", b"bob-code", b"carol-code", b"dave-code"];
    let (_, layers, root) = merkle_tree_from_codes(&codes);

    // 1. initialize_protocol
    let treasury = Pubkey::new_unique();
    send(
        &mut svm,
        Instruction {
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
        },
        &[&creator],
    );

    // 2. create_private_pool (WhitelistMode, 1 SOL ticket, 100 bps creator fee)
    let pool_id = 0u64;
    let pool = private_pool_pda(&creator.pubkey(), pool_id);
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: CreateAccs {
                pool,
                creator: creator.pubkey(),
                system_program: SYSTEM_PROGRAM_ID,
            }
            .to_account_metas(None),
            data: CreateArgs {
                pool_id,
                ticket_price: TICKET_PRICE,
                duration: 24 * 60 * 60,
                creator_fee_bps: 100,
                access_mode: AccessMode::WhitelistMode,
                merkle_root: root,
            }
            .data(),
        },
        &[&creator],
    );

    // 3. alice + bob redeem
    let alice = fresh_funded_buyer(&mut svm, 5_000_000_000);
    let bob = fresh_funded_buyer(&mut svm, 10_000_000_000);

    for (idx, buyer) in [&alice, &bob].iter().enumerate() {
        let code = codes[idx].to_vec();
        let proof = proof_for(&layers, idx);
        let code_hash = hash_leaf(&code);
        send(
            &mut svm,
            Instruction {
                program_id: PROGRAM_ID,
                accounts: RedeemAccs {
                    pool,
                    redemption_record: redemption_pda(&pool, &code_hash),
                    whitelisted: whitelisted_pda(&pool, &buyer.pubkey()),
                    buyer: buyer.pubkey(),
                    system_program: SYSTEM_PROGRAM_ID,
                }
                .to_account_metas(None),
                data: RedeemArgs { code, proof }.data(),
            },
            &[buyer],
        );
    }

    // 4. buy_ticket_private — alice 3 tickets, bob 7 tickets → 10 total = 10 SOL pot
    let buy = |svm: &mut litesvm::LiteSVM, buyer: &Keypair, first: u64, qty: u64| {
        send(
            svm,
            Instruction {
                program_id: PROGRAM_ID,
                accounts: BuyAccs {
                    pool,
                    whitelisted: whitelisted_pda(&pool, &buyer.pubkey()),
                    ticket_batch: batch_pda(&pool, first),
                    buyer: buyer.pubkey(),
                    system_program: SYSTEM_PROGRAM_ID,
                }
                .to_account_metas(None),
                data: BuyArgs { quantity: qty }.data(),
            },
            &[buyer],
        );
    };
    buy(&mut svm, &alice, 0, 3);
    buy(&mut svm, &bob, 3, 7);

    let pool_acc = svm.get_account(&pool).unwrap();
    let p_buys: raffle::PrivatePool =
        anchor_lang::AccountDeserialize::try_deserialize(&mut pool_acc.data.as_slice()).unwrap();
    assert_eq!(p_buys.total_tickets, 10);
    assert_eq!(p_buys.total_pot, 10 * TICKET_PRICE);

    // 5. fast-forward
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + 25 * 60 * 60;
    svm.set_sysvar(&clock);

    // 6. commit_draw_private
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
            data: CommitArgs {}.data(),
        },
        &[&commit_caller],
    );

    let p_committed: raffle::PrivatePool = {
        let acc = svm.get_account(&pool).unwrap();
        anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
    };
    let commit_slot = p_committed.commit_slot;

    // 7. mock VRF — value=8 → winner_id = 8 % 10 = 8 → bob's batch [3..=9] wins
    let reveal_slot = commit_slot + 2;
    mock_switchboard_randomness(&mut svm, randomness_pk, commit_slot + 1, reveal_slot, 8);
    set_test_slot(&mut svm, reveal_slot);

    // 8. settle_draw_private — 3-way payout
    let winner_pk = bob.pubkey();
    let winning_batch = batch_pda(&pool, 3);

    let bob_before = svm.get_balance(&winner_pk).unwrap();
    let treasury_before = svm.get_balance(&treasury).unwrap_or(0);
    let creator_before = svm.get_balance(&creator.pubkey()).unwrap();

    let settle_caller = fresh_funded_buyer(&mut svm, 100_000_000);
    send(
        &mut svm,
        Instruction {
            program_id: PROGRAM_ID,
            accounts: SettleAccs {
                pool,
                winning_batch,
                winner: winner_pk,
                config: config_pda(),
                treasury,
                creator: creator.pubkey(),
                randomness_account: randomness_pk,
                caller: settle_caller.pubkey(),
            }
            .to_account_metas(None),
            data: SettleArgs {}.data(),
        },
        &[&settle_caller],
    );

    let pot = 10 * TICKET_PRICE;
    let protocol_fee = pot * PROTOCOL_FEE_BPS as u64 / 10_000;
    let creator_fee = pot * 100u64 / 10_000;
    let winner_share = pot - protocol_fee - creator_fee;
    let treasury_share = protocol_fee - VRF_COST_LAMPORTS;

    assert_eq!(
        svm.get_balance(&winner_pk).unwrap() - bob_before,
        winner_share
    );
    assert_eq!(
        svm.get_balance(&treasury).unwrap_or(0) - treasury_before,
        treasury_share
    );
    assert_eq!(
        svm.get_balance(&creator.pubkey()).unwrap() - creator_before,
        creator_fee
    );

    let p_resolved: raffle::PrivatePool = {
        let acc = svm.get_account(&pool).unwrap();
        anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
    };
    assert_eq!(p_resolved.state, PoolState::Resolved);
    assert_eq!(p_resolved.winning_ticket, Some(8));
    assert_eq!(p_resolved.winner, Some(winner_pk));

    // alice's batch (the loser) is untouched.
    let alice_batch_acc = svm.get_account(&batch_pda(&pool, 0)).unwrap();
    let alice_batch: raffle::TicketBatch =
        anchor_lang::AccountDeserialize::try_deserialize(&mut alice_batch_acc.data.as_slice())
            .unwrap();
    assert_eq!(alice_batch.owner, alice.pubkey());
    assert_eq!(
        (alice_batch.first_ticket_id, alice_batch.last_ticket_id),
        (0, 2)
    );
}
