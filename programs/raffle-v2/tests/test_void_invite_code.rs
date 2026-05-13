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
