//! Step-4 tests for `settle_draw_public`. Cover:
//!   - happy path: random=0 → winner_id=0 → first buyer wins; payouts split
//!     winner 99.5% / treasury (0.5% - vrf_paid)
//!   - settle with wrong winning_batch (range doesn't contain winner_id)
//!     fails with WrongWinningBatch
//!   - settle before randomness ready (clock.slot != reveal_slot) fails with
//!     RandomnessNotReady
//!   - settle with randomness_account mismatching the one stored at commit
//!     fails with RandomnessAccountMismatch

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::SettleDrawPublic as SettleAccs,
        constants::{PROTOCOL_FEE_BPS, TICKET_PRICE_LAMPORTS},
        instruction::SettleDrawPublic as SettleArgs,
        state::PoolState,
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const ERR_WRONG_WINNING_BATCH: u32 = 6012;
const ERR_RANDOMNESS_NOT_READY: u32 = 6011;
const ERR_RANDOMNESS_MISMATCH: u32 = 6009;
const ERR_STALE_RANDOMNESS: u32 = 6023;
const ERR_RANDOMNESS_WRONG_OWNER: u32 = 6026;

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

const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");

fn settle(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    winning_batch: Pubkey,
    winner: Pubkey,
    treasury: Pubkey,
    randomness_pk: Pubkey,
    caller: &Keypair,
) -> litesvm::types::TransactionResult {
    let _ = SYSTEM_PROGRAM_ID; // suppress unused-warning if it slips out
    let accs = SettleAccs {
        pool,
        winning_batch,
        winner,
        config: config_pda(),
        treasury,
        randomness_account: randomness_pk,
        caller: caller.pubkey(),
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accs.to_account_metas(None),
        data: SettleArgs {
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

#[test]
fn settle_draw_happy_path_pays_winner_995_and_treasury_05_minus_vrf() {
    // 100 tickets total: alice 50 (ids 0..=49), bob 50 (ids 50..=99). Pot
    // = 1 SOL. Protocol fee at 50 bps = 5_000_000 lamports. vrf_paid was
    // capped at VRF_COST_LAMPORTS = 2_000_000. Treasury share = 3_000_000.
    let mut setup = setup_committed_pool(&[50, 50]);

    let reveal_slot = setup.commit_slot + 1;
    mock_switchboard_randomness(
        &mut setup.svm,
        setup.randomness_pk,
        setup.commit_slot,
        reveal_slot,
        0, // value_seed = 0 → winner_id = 0
    );
    set_test_slot(&mut setup.svm, reveal_slot);

    let alice_pubkey = setup.buyers[0].pubkey();
    let alice_batch = setup.batch_for(0, &[50, 50]);

    let alice_before = setup.svm.get_balance(&alice_pubkey).unwrap();
    let treasury_before = setup.svm.get_balance(&setup.treasury).unwrap_or(0);
    let pool_before = setup.svm.get_balance(&setup.pool).unwrap();

    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    settle(
        &mut setup.svm,
        setup.pool,
        alice_batch,
        alice_pubkey,
        setup.treasury,
        setup.randomness_pk,
        &caller,
    )
    .expect("settle succeeds");

    let alice_after = setup.svm.get_balance(&alice_pubkey).unwrap();
    let treasury_after = setup.svm.get_balance(&setup.treasury).unwrap_or(0);
    let pool_after = setup.svm.get_balance(&setup.pool).unwrap();

    let pot: u64 = 100 * TICKET_PRICE_LAMPORTS; // 1_000_000_000
    let protocol_fee = pot * PROTOCOL_FEE_BPS as u64 / 10_000; // 5_000_000
    let winner_share = pot - protocol_fee; // 995_000_000

    let p = read_pool(&setup.svm, setup.pool);
    let treasury_share = protocol_fee
        .checked_sub(p.vrf_paid)
        .expect("protocol_fee >= vrf_paid by D-030 construction");

    assert_eq!(
        alice_after - alice_before,
        winner_share,
        "winner gains exactly 99.5% of pot"
    );
    assert_eq!(
        treasury_after - treasury_before,
        treasury_share,
        "treasury gains protocol_fee - vrf_paid"
    );
    assert_eq!(
        pool_before - pool_after,
        winner_share + treasury_share,
        "pool loses winner_share + treasury_share (rent retained)"
    );

    assert_eq!(p.state, PoolState::Resolved);
    assert_eq!(p.winning_ticket, Some(0), "winner_id = 0 mod 100 = 0");
    assert_eq!(p.winner, Some(alice_pubkey));
}

#[test]
fn settle_with_wrong_winning_batch_fails() {
    // Alice 50 (0..=49), Bob 50 (50..=99). winner_id = 0 ⇒ alice's batch is
    // correct. We submit BOB's batch and the winner = bob — must reject.
    let mut setup = setup_committed_pool(&[50, 50]);
    let reveal_slot = setup.commit_slot + 1;
    mock_switchboard_randomness(
        &mut setup.svm,
        setup.randomness_pk,
        setup.commit_slot,
        reveal_slot,
        0,
    );
    set_test_slot(&mut setup.svm, reveal_slot);

    let bob_pubkey = setup.buyers[1].pubkey();
    let bob_batch = setup.batch_for(1, &[50, 50]);
    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);

    let result = settle(
        &mut setup.svm,
        setup.pool,
        bob_batch,
        bob_pubkey,
        setup.treasury,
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
fn settle_before_randomness_ready_fails() {
    let mut setup = setup_committed_pool(&[50, 50]);
    // Mock with reveal_slot = commit_slot + 5 but set clock to commit_slot +
    // 1 — the parse will see clock != reveal_slot → RandomnessNotReady.
    mock_switchboard_randomness(
        &mut setup.svm,
        setup.randomness_pk,
        setup.commit_slot,
        setup.commit_slot + 5,
        0,
    );
    set_test_slot(&mut setup.svm, setup.commit_slot + 1);

    let alice_pubkey = setup.buyers[0].pubkey();
    let alice_batch = setup.batch_for(0, &[50, 50]);
    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);

    let result = settle(
        &mut setup.svm,
        setup.pool,
        alice_batch,
        alice_pubkey,
        setup.treasury,
        setup.randomness_pk,
        &caller,
    );
    assert!(
        fails_with_anchor_error(result, ERR_RANDOMNESS_NOT_READY),
        "expected RandomnessNotReady (code {}) when clock.slot != reveal_slot",
        ERR_RANDOMNESS_NOT_READY,
    );
}

#[test]
fn settle_with_wrong_randomness_account_fails() {
    let mut setup = setup_committed_pool(&[50, 50]);
    let reveal_slot = setup.commit_slot + 1;
    mock_switchboard_randomness(
        &mut setup.svm,
        setup.randomness_pk,
        setup.commit_slot,
        reveal_slot,
        0,
    );
    let attacker_randomness = Pubkey::new_unique();
    mock_switchboard_randomness(
        &mut setup.svm,
        attacker_randomness,
        setup.commit_slot,
        reveal_slot,
        0,
    );
    set_test_slot(&mut setup.svm, reveal_slot);

    let alice_pubkey = setup.buyers[0].pubkey();
    let alice_batch = setup.batch_for(0, &[50, 50]);
    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);

    let result = settle(
        &mut setup.svm,
        setup.pool,
        alice_batch,
        alice_pubkey,
        setup.treasury,
        attacker_randomness, // ← wrong account
        &caller,
    );
    assert!(
        fails_with_anchor_error(result, ERR_RANDOMNESS_MISMATCH),
        "expected RandomnessAccountMismatch (code {}) when randomness != committed",
        ERR_RANDOMNESS_MISMATCH,
    );
}

/// C-2 / D-072: settle must reject a randomness account whose `seed_slot`
/// predates the pool's `commit_slot`. This blocks an attacker from binding
/// the pool to a pre-staged randomness account that was committed BEFORE
/// the raffle's own commit_draw ran (defense-in-depth on top of the
/// `randomness_account == pool.vrf_request` pubkey check).
#[test]
fn settle_with_stale_seed_slot_fails() {
    let mut setup = setup_committed_pool(&[50, 50]);
    let reveal_slot = setup.commit_slot + 1;
    // Adversary seeds the bound randomness account with seed_slot ONE
    // BEFORE our commit_slot. Without the read_seed_slot check this would
    // settle normally (the discriminator + reveal_slot + key all match).
    let stale_seed_slot = setup.commit_slot - 1;
    mock_switchboard_randomness(
        &mut setup.svm,
        setup.randomness_pk,
        stale_seed_slot,
        reveal_slot,
        0,
    );
    set_test_slot(&mut setup.svm, reveal_slot);

    let alice_pubkey = setup.buyers[0].pubkey();
    let alice_batch = setup.batch_for(0, &[50, 50]);
    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);

    let result = settle(
        &mut setup.svm,
        setup.pool,
        alice_batch,
        alice_pubkey,
        setup.treasury,
        setup.randomness_pk,
        &caller,
    );
    assert!(
        fails_with_anchor_error(result, ERR_STALE_RANDOMNESS),
        "expected StaleRandomness (code {}) when seed_slot < commit_slot",
        ERR_STALE_RANDOMNESS,
    );
}

/// D-073: settle must reject a randomness account whose owner is NOT
/// the Switchboard On-Demand program. Defense-in-depth on top of the
/// 8-byte discriminator check in `vrf::read_revealed_value`.
#[test]
fn settle_with_wrong_randomness_owner_fails() {
    let mut setup = setup_committed_pool(&[50, 50]);
    let reveal_slot = setup.commit_slot + 1;
    // Mock the data correctly...
    mock_switchboard_randomness(
        &mut setup.svm,
        setup.randomness_pk,
        setup.commit_slot,
        reveal_slot,
        0,
    );
    // ...then overwrite the owner to the system program (a forged
    // randomness account masquerading as Switchboard).
    let mut acc = setup.svm.get_account(&setup.randomness_pk).unwrap();
    const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");
    acc.owner = SYSTEM_PROGRAM_ID;
    setup.svm.set_account(setup.randomness_pk, acc).unwrap();
    set_test_slot(&mut setup.svm, reveal_slot);

    let alice_pubkey = setup.buyers[0].pubkey();
    let alice_batch = setup.batch_for(0, &[50, 50]);
    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);
    let result = settle(
        &mut setup.svm,
        setup.pool,
        alice_batch,
        alice_pubkey,
        setup.treasury,
        setup.randomness_pk,
        &caller,
    );
    assert!(
        fails_with_anchor_error(result, ERR_RANDOMNESS_WRONG_OWNER),
        "expected RandomnessAccountWrongOwner (code {}) when owner != SB",
        ERR_RANDOMNESS_WRONG_OWNER,
    );
}

/// Same-tx bundling: when SB commit_ix runs in the same tx as raffle
/// commit_draw, seed_slot equals commit_slot. Settle must succeed
/// (the check is `seed_slot >= commit_slot`, equality allowed).
#[test]
fn settle_with_seed_slot_equal_to_commit_slot_succeeds() {
    let mut setup = setup_committed_pool(&[50, 50]);
    let reveal_slot = setup.commit_slot + 1;
    mock_switchboard_randomness(
        &mut setup.svm,
        setup.randomness_pk,
        setup.commit_slot, // equality is the expected real-world case
        reveal_slot,
        0,
    );
    set_test_slot(&mut setup.svm, reveal_slot);

    let alice_pubkey = setup.buyers[0].pubkey();
    let alice_batch = setup.batch_for(0, &[50, 50]);
    let caller = fresh_funded_buyer(&mut setup.svm, 100_000_000);

    settle(
        &mut setup.svm,
        setup.pool,
        alice_batch,
        alice_pubkey,
        setup.treasury,
        setup.randomness_pk,
        &caller,
    )
    .expect("settle succeeds when seed_slot == commit_slot");
}
