//! Tests for v2's new void_invite_code instruction. The creator marks an
//! unredeemed code as permanently unusable by creating the RedeemedCode PDA
//! with a sentinel redeemer (Pubkey::default()).

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle_v2::{
        accounts::{
            CreatePrivatePool as CreateAccs, RedeemInviteCodeWhitelist as RedeemWhitelistAccs,
            VoidInviteCode as VoidAccs,
        },
        constants::TICKET_PRICE_LAMPORTS,
        instruction::{
            CreatePrivatePool as CreateArgs, RedeemInviteCodeWhitelist as RedeemWhitelistArgs,
            VoidInviteCode as VoidArgs,
        },
        state::{AccessMode, RedeemedCode},
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");
const ERR_NOT_POOL_CREATOR: u32 = 6023;
const ERR_INVALID_MERKLE_PROOF: u32 = 6020;

fn sample_codes() -> [&'static [u8]; 4] {
    [
        b"alpha-secret",
        b"beta-secret",
        b"gamma-secret",
        b"delta-secret",
    ]
}

/// Create a private pool in WhitelistMode with a 4-code Merkle tree.
/// Returns (svm, creator, pool, layers).
fn svm_with_private_pool() -> (litesvm::LiteSVM, Keypair, Pubkey, Vec<Vec<[u8; 32]>>) {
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
            access_mode: AccessMode::WhitelistMode,
            merkle_root: root,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    svm.send_transaction(tx).expect("create_private_pool");

    (svm, creator, pool, layers)
}

#[test]
fn creator_can_void_unredeemed_code() {
    let (mut svm, creator, pool, layers) = svm_with_private_pool();

    let code = sample_codes()[0];
    let code_leaf = hash_leaf(code);
    let proof = proof_for(&layers, 0);

    let redemption_record = redemption_pda(&pool, &code_leaf);

    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: VoidAccs {
            pool,
            creator: creator.pubkey(),
            redemption_record,
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: VoidArgs {
            code: code.to_vec(),
            proof,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    svm.send_transaction(tx).expect("void_invite_code");

    // Verify: redemption_record now exists with sentinel redeemer.
    let acc = svm
        .get_account(&redemption_record)
        .expect("redemption record must exist after void");
    let rec: RedeemedCode =
        anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice())
            .expect("decode RedeemedCode");
    assert_eq!(rec.pool, pool);
    assert_eq!(rec.code_hash, code_leaf);
    assert_eq!(
        rec.redeemer,
        Pubkey::default(),
        "voided codes use Pubkey::default() as sentinel redeemer"
    );
}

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

#[test]
fn non_creator_cannot_void() {
    let (mut svm, _creator, pool, layers) = svm_with_private_pool();
    let attacker = fresh_funded_buyer(&mut svm, 1_000_000_000);

    let code = sample_codes()[1];
    let code_leaf = hash_leaf(code);
    let proof = proof_for(&layers, 1);
    let redemption_record = redemption_pda(&pool, &code_leaf);

    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: VoidAccs {
            pool,
            creator: attacker.pubkey(),
            redemption_record,
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: VoidArgs {
            code: code.to_vec(),
            proof,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&attacker.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&attacker]).unwrap();
    let res = svm.send_transaction(tx);

    assert!(
        fails_with_anchor_error(res, ERR_NOT_POOL_CREATOR),
        "non-creator void must fail with NotPoolCreator (6023)"
    );
}

#[test]
fn cannot_void_same_code_twice() {
    let (mut svm, creator, pool, layers) = svm_with_private_pool();

    let code = sample_codes()[2];
    let code_leaf = hash_leaf(code);
    let proof = proof_for(&layers, 2);
    let redemption_record = redemption_pda(&pool, &code_leaf);

    let void_ix = || Instruction {
        program_id: PROGRAM_ID,
        accounts: VoidAccs {
            pool,
            creator: creator.pubkey(),
            redemption_record,
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: VoidArgs {
            code: code.to_vec(),
            proof: proof.clone(),
        }
        .data(),
    };

    // First void succeeds.
    let msg1 = Message::new_with_blockhash(
        &[void_ix()],
        Some(&creator.pubkey()),
        &svm.latest_blockhash(),
    );
    let tx1 = VersionedTransaction::try_new(VersionedMessage::Legacy(msg1), &[&creator]).unwrap();
    svm.send_transaction(tx1).expect("first void");

    // Second void on same code fails — RedeemedCode PDA already exists.
    let msg2 = Message::new_with_blockhash(
        &[void_ix()],
        Some(&creator.pubkey()),
        &svm.latest_blockhash(),
    );
    let tx2 = VersionedTransaction::try_new(VersionedMessage::Legacy(msg2), &[&creator]).unwrap();
    let res = svm.send_transaction(tx2);
    assert!(
        res.is_err(),
        "second void on same code must fail (PDA exists)"
    );
}

#[test]
fn cannot_void_with_invalid_merkle_proof() {
    let (mut svm, creator, pool, layers) = svm_with_private_pool();

    // Use a real code but the WRONG sibling proof.
    let code = sample_codes()[0];
    let code_leaf = hash_leaf(code);
    let wrong_proof = proof_for(&layers, 2); // proof for delta, not alpha
    let redemption_record = redemption_pda(&pool, &code_leaf);

    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: VoidAccs {
            pool,
            creator: creator.pubkey(),
            redemption_record,
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: VoidArgs {
            code: code.to_vec(),
            proof: wrong_proof,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    let res = svm.send_transaction(tx);

    assert!(
        fails_with_anchor_error(res, ERR_INVALID_MERKLE_PROOF),
        "void with wrong proof must fail with InvalidMerkleProof (6020)"
    );
}

#[test]
fn cannot_void_after_pool_state_changes() {
    // Pool transitioning out of Open (e.g. AwaitingVrf) must reject void.
    use raffle_v2::state::PoolState;

    let (mut svm, creator, pool, layers) = svm_with_private_pool();

    // Mutate the pool account directly to simulate AwaitingVrf state — same
    // pattern other tests use to test handlers without going through the full
    // commit lifecycle.
    let mut pool_acc = svm.get_account(&pool).expect("pool exists");
    let mut pool_state: raffle_v2::state::PrivatePool =
        anchor_lang::AccountDeserialize::try_deserialize(&mut pool_acc.data.as_slice()).unwrap();
    pool_state.state = PoolState::AwaitingVrf;
    let mut serialized = Vec::with_capacity(pool_acc.data.len());
    anchor_lang::AccountSerialize::try_serialize(&pool_state, &mut serialized).unwrap();
    pool_acc.data[..serialized.len()].copy_from_slice(&serialized);
    svm.set_account(pool, pool_acc).expect("patch pool state");

    let code = sample_codes()[0];
    let code_leaf = hash_leaf(code);
    let proof = proof_for(&layers, 0);
    let redemption_record = redemption_pda(&pool, &code_leaf);

    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: VoidAccs {
            pool,
            creator: creator.pubkey(),
            redemption_record,
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: VoidArgs {
            code: code.to_vec(),
            proof,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    let res = svm.send_transaction(tx);

    const ERR_POOL_NOT_ACTIVE_FOR_VOID: u32 = 6024;
    assert!(
        fails_with_anchor_error(res, ERR_POOL_NOT_ACTIVE_FOR_VOID),
        "void on non-Open pool must fail with PoolNotActiveForVoid (6024)"
    );
}

#[test]
fn cannot_void_a_redeemed_code() {
    // A buyer legitimately redeems code[3], then creator tries to void it. Must fail.
    let (mut svm, creator, pool, layers) = svm_with_private_pool();
    let buyer = fresh_funded_buyer(&mut svm, 1_000_000_000);

    let code = sample_codes()[3];
    let code_leaf = hash_leaf(code);
    let proof = proof_for(&layers, 3);
    let redemption_record = redemption_pda(&pool, &code_leaf);
    let wl = whitelisted_pda(&pool, &buyer.pubkey());

    // Buyer redeems first.
    let redeem_ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: RedeemWhitelistAccs {
            pool,
            redemption_record,
            whitelisted: wl,
            buyer: buyer.pubkey(),
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: RedeemWhitelistArgs {
            code: code.to_vec(),
            proof: proof.clone(),
        }
        .data(),
    };
    let msg =
        Message::new_with_blockhash(&[redeem_ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&buyer]).unwrap();
    svm.send_transaction(tx).expect("buyer redeem");

    // Creator now tries to void — must fail (PDA already exists).
    let void_ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: VoidAccs {
            pool,
            creator: creator.pubkey(),
            redemption_record,
            system_program: SYSTEM_PROGRAM_ID,
        }
        .to_account_metas(None),
        data: VoidArgs {
            code: code.to_vec(),
            proof,
        }
        .data(),
    };
    let msg =
        Message::new_with_blockhash(&[void_ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&creator]).unwrap();
    let res = svm.send_transaction(tx);
    assert!(res.is_err(), "void after redeem must fail (PDA exists)");
}
