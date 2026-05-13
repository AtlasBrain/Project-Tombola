//! Step-9 tests for `redeem_invite_code_whitelist` and
//! `redeem_invite_code_one_ticket`. Cover both modes' happy paths and every
//! gate in `redeem_common_gates` (D-052).

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::{
            CreatePrivatePool as CreateAccs, RedeemInviteCodeOneTicket as RedeemOneAccs,
            RedeemInviteCodeWhitelist as RedeemWhitelistAccs,
        },
        constants::TICKET_PRICE_LAMPORTS,
        instruction::{
            CreatePrivatePool as CreateArgs, RedeemInviteCodeOneTicket as RedeemOneArgs,
            RedeemInviteCodeWhitelist as RedeemWhitelistArgs,
        },
        state::AccessMode,
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const ERR_POOL_CLOSED: u32 = 6004;
const ERR_INVALID_MERKLE_PROOF: u32 = 6020;
const ERR_WRONG_ACCESS_MODE: u32 = 6021;
const ERR_PROOF_TOO_LONG: u32 = 6024;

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

/// Sample 4-code set used by all tests; the merkle root is computed by
/// `merkle_tree_from_codes` and matches what the buyer's tx submits.
fn sample_codes() -> [&'static [u8]; 4] {
    [
        b"alpha-secret",
        b"beta-secret",
        b"gamma-secret",
        b"delta-secret",
    ]
}

/// Spin up an SVM with a private pool already created in `mode`, given the
/// sample 4-code Merkle root. Returns (svm, creator, pool_pda, layers).
fn svm_with_private_pool(
    mode: AccessMode,
) -> (litesvm::LiteSVM, Keypair, Pubkey, Vec<Vec<[u8; 32]>>) {
    let (mut svm, creator) = svm_with_funded_deployer();

    let codes = sample_codes();
    let codes_slice: Vec<&[u8]> = codes.to_vec();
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
            ticket_price: TICKET_PRICE_LAMPORTS,
            duration: 24 * 60 * 60,
            creator_fee_bps: 200,
            access_mode: mode,
            merkle_root: root,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    svm.send_transaction(tx).expect("create_private_pool");

    (svm, creator, pool, layers)
}

fn redeem_whitelist(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    buyer: &Keypair,
    code: Vec<u8>,
    proof: Vec<[u8; 32]>,
) -> litesvm::types::TransactionResult {
    let code_hash = hash_leaf(&code);
    let accs = RedeemWhitelistAccs {
        pool,
        redemption_record: redemption_pda(&pool, &code_hash),
        whitelisted: whitelisted_pda(&pool, &buyer.pubkey()),
        buyer: buyer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accs.to_account_metas(None),
        data: RedeemWhitelistArgs { code, proof }.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[buyer]).unwrap();
    svm.send_transaction(tx)
}

fn redeem_one_ticket(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    buyer: &Keypair,
    code: Vec<u8>,
    proof: Vec<[u8; 32]>,
    expected_first_ticket_id: u64,
) -> litesvm::types::TransactionResult {
    let code_hash = hash_leaf(&code);
    let accs = RedeemOneAccs {
        pool,
        redemption_record: redemption_pda(&pool, &code_hash),
        ticket_batch: batch_pda(&pool, expected_first_ticket_id),
        buyer: buyer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accs.to_account_metas(None),
        data: RedeemOneArgs { code, proof }.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[buyer]).unwrap();
    svm.send_transaction(tx)
}

fn read_private_pool(svm: &litesvm::LiteSVM, addr: Pubkey) -> raffle::PrivatePool {
    let acc = svm.get_account(&addr).expect("pool exists");
    anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
}

// ============================== WhitelistMode ==============================

#[test]
fn redeem_whitelist_happy_path_creates_redemption_and_whitelist_pdas() {
    let (mut svm, _creator, pool, layers) = svm_with_private_pool(AccessMode::WhitelistMode);
    let codes = sample_codes();

    let buyer = fresh_funded_buyer(&mut svm, 100_000_000);
    let code = codes[1].to_vec();
    let proof = proof_for(&layers, 1);

    redeem_whitelist(&mut svm, pool, &buyer, code.clone(), proof).expect("redeem");

    // RedeemedCode PDA carries the right fields.
    let code_hash = hash_leaf(&code);
    let rec_acc = svm
        .get_account(&redemption_pda(&pool, &code_hash))
        .expect("redemption_record exists");
    let rec: raffle::RedeemedCode =
        anchor_lang::AccountDeserialize::try_deserialize(&mut rec_acc.data.as_slice()).unwrap();
    assert_eq!(rec.pool, pool);
    assert_eq!(rec.code_hash, code_hash);
    assert_eq!(rec.redeemer, buyer.pubkey());

    // Whitelisted PDA exists and points at this buyer.
    let wl_acc = svm
        .get_account(&whitelisted_pda(&pool, &buyer.pubkey()))
        .expect("whitelisted exists");
    let wl: raffle::Whitelisted =
        anchor_lang::AccountDeserialize::try_deserialize(&mut wl_acc.data.as_slice()).unwrap();
    assert_eq!(wl.pool, pool);
    assert_eq!(wl.wallet, buyer.pubkey());
}

#[test]
fn redeem_whitelist_on_one_code_per_ticket_pool_fails() {
    // Pool is in OneCodePerTicket mode; whitelist handler must reject.
    let (mut svm, _, pool, layers) = svm_with_private_pool(AccessMode::OneCodePerTicket);
    let codes = sample_codes();

    let buyer = fresh_funded_buyer(&mut svm, 100_000_000);
    let result = redeem_whitelist(
        &mut svm,
        pool,
        &buyer,
        codes[0].to_vec(),
        proof_for(&layers, 0),
    );
    assert!(
        fails_with_anchor_error(result, ERR_WRONG_ACCESS_MODE),
        "expected WrongAccessMode (code {}) calling whitelist handler on OneCodePerTicket pool",
        ERR_WRONG_ACCESS_MODE,
    );
}

/// D-073: proof longer than `MAX_PROOF_LEN` (32) is rejected before any
/// keccak work happens. Bounds the per-instruction CU cost auditors must
/// reason about.
#[test]
fn redeem_with_oversized_proof_fails() {
    let (mut svm, _, pool, _) = svm_with_private_pool(AccessMode::WhitelistMode);
    let codes = sample_codes();

    let buyer = fresh_funded_buyer(&mut svm, 100_000_000);
    // 33 sibling hashes — one over the limit.
    let oversized: Vec<[u8; 32]> = (0..33).map(|i| [i as u8; 32]).collect();
    let result = redeem_whitelist(&mut svm, pool, &buyer, codes[0].to_vec(), oversized);
    assert!(
        fails_with_anchor_error(result, ERR_PROOF_TOO_LONG),
        "expected ProofTooLong (code {}) for >32 proof",
        ERR_PROOF_TOO_LONG,
    );
}

#[test]
fn redeem_whitelist_with_invalid_proof_fails() {
    let (mut svm, _, pool, layers) = svm_with_private_pool(AccessMode::WhitelistMode);
    let codes = sample_codes();

    // Use code[0]'s code but code[2]'s proof — won't reconstruct root.
    let buyer = fresh_funded_buyer(&mut svm, 100_000_000);
    let bad_proof = proof_for(&layers, 2);
    let result = redeem_whitelist(&mut svm, pool, &buyer, codes[0].to_vec(), bad_proof);
    assert!(
        fails_with_anchor_error(result, ERR_INVALID_MERKLE_PROOF),
        "expected InvalidMerkleProof (code {}) for mismatched proof",
        ERR_INVALID_MERKLE_PROOF,
    );
}

#[test]
fn redeem_whitelist_replay_same_code_fails() {
    let (mut svm, _, pool, layers) = svm_with_private_pool(AccessMode::WhitelistMode);
    let codes = sample_codes();

    let buyer_a = fresh_funded_buyer(&mut svm, 100_000_000);
    redeem_whitelist(
        &mut svm,
        pool,
        &buyer_a,
        codes[0].to_vec(),
        proof_for(&layers, 0),
    )
    .expect("first redeem");

    // A different buyer tries to use the same code → init constraint on
    // RedeemedCode PDA (seeds = [redeem, pool, code_hash]) fails.
    let buyer_b = fresh_funded_buyer(&mut svm, 100_000_000);
    let result = redeem_whitelist(
        &mut svm,
        pool,
        &buyer_b,
        codes[0].to_vec(),
        proof_for(&layers, 0),
    );
    assert!(
        result.is_err(),
        "second redeem of the same code must fail at the init constraint"
    );
}

#[test]
fn redeem_whitelist_after_close_time_fails() {
    let (mut svm, _, pool, layers) = svm_with_private_pool(AccessMode::WhitelistMode);
    let codes = sample_codes();

    // Pool was created with duration = 24h. Bump unix_timestamp 25h.
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp += 25 * 60 * 60;
    svm.set_sysvar(&clock);

    let buyer = fresh_funded_buyer(&mut svm, 100_000_000);
    let result = redeem_whitelist(
        &mut svm,
        pool,
        &buyer,
        codes[0].to_vec(),
        proof_for(&layers, 0),
    );
    assert!(
        fails_with_anchor_error(result, ERR_POOL_CLOSED),
        "expected PoolClosed (code {}) after close_time",
        ERR_POOL_CLOSED,
    );
}

// ============================ OneCodePerTicket ============================

#[test]
fn redeem_one_ticket_happy_path_mints_one_ticket_and_moves_lamports() {
    let (mut svm, _, pool, layers) = svm_with_private_pool(AccessMode::OneCodePerTicket);
    let codes = sample_codes();

    let buyer = fresh_funded_buyer(&mut svm, 200_000_000);
    let buyer_before = svm.get_balance(&buyer.pubkey()).unwrap();
    let pool_before = svm.get_balance(&pool).unwrap();

    redeem_one_ticket(
        &mut svm,
        pool,
        &buyer,
        codes[0].to_vec(),
        proof_for(&layers, 0),
        0, // first_ticket_id
    )
    .expect("redeem one ticket");

    let p = read_private_pool(&svm, pool);
    assert_eq!(p.total_tickets, 1);
    assert_eq!(p.total_pot, TICKET_PRICE_LAMPORTS);

    // Pool gained exactly ticket_price; buyer's net out >= ticket_price
    // (also pays rent + tx fee).
    let buyer_after = svm.get_balance(&buyer.pubkey()).unwrap();
    let pool_after = svm.get_balance(&pool).unwrap();
    assert_eq!(pool_after - pool_before, TICKET_PRICE_LAMPORTS);
    assert!(buyer_before - buyer_after >= TICKET_PRICE_LAMPORTS);

    // TicketBatch [0..=0] exists, owned by buyer.
    let batch_acc = svm.get_account(&batch_pda(&pool, 0)).unwrap();
    let batch: raffle::TicketBatch =
        anchor_lang::AccountDeserialize::try_deserialize(&mut batch_acc.data.as_slice()).unwrap();
    assert_eq!(batch.first_ticket_id, 0);
    assert_eq!(batch.last_ticket_id, 0);
    assert_eq!(batch.owner, buyer.pubkey());
    assert_eq!(batch.pool, pool);
}

#[test]
fn redeem_one_ticket_on_whitelist_pool_fails() {
    let (mut svm, _, pool, layers) = svm_with_private_pool(AccessMode::WhitelistMode);
    let codes = sample_codes();

    let buyer = fresh_funded_buyer(&mut svm, 200_000_000);
    let result = redeem_one_ticket(
        &mut svm,
        pool,
        &buyer,
        codes[0].to_vec(),
        proof_for(&layers, 0),
        0,
    );
    assert!(
        fails_with_anchor_error(result, ERR_WRONG_ACCESS_MODE),
        "expected WrongAccessMode (code {}) calling one-ticket handler on Whitelist pool",
        ERR_WRONG_ACCESS_MODE,
    );
}

#[test]
fn redeem_one_ticket_three_buyers_get_sequential_per_batch_ids() {
    let (mut svm, _, pool, layers) = svm_with_private_pool(AccessMode::OneCodePerTicket);
    let codes = sample_codes();

    // Three different buyers redeem three different codes → batches [0], [1], [2].
    for (idx, code) in codes.iter().take(3).enumerate() {
        let buyer = fresh_funded_buyer(&mut svm, 200_000_000);
        redeem_one_ticket(
            &mut svm,
            pool,
            &buyer,
            code.to_vec(),
            proof_for(&layers, idx),
            idx as u64,
        )
        .unwrap_or_else(|e| panic!("redeem {} failed: {:?}", idx, e));
    }

    let p = read_private_pool(&svm, pool);
    assert_eq!(p.total_tickets, 3);
    assert_eq!(p.total_pot, 3 * TICKET_PRICE_LAMPORTS);

    // Each batch is a single-ticket range at its index.
    for idx in 0..3u64 {
        let batch_acc = svm.get_account(&batch_pda(&pool, idx)).unwrap();
        let batch: raffle::TicketBatch =
            anchor_lang::AccountDeserialize::try_deserialize(&mut batch_acc.data.as_slice())
                .unwrap();
        assert_eq!(batch.first_ticket_id, idx);
        assert_eq!(batch.last_ticket_id, idx);
    }
}
