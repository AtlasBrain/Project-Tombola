//! Step-10 tests for `close_empty_private_pool` (creator-only zero-ticket
//! cleanup, refunds rent).

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle_v2::{
        accounts::{
            CloseEmptyPrivatePool as CloseAccs, CreatePrivatePool as CreateAccs,
            RedeemInviteCodeOneTicket as RedeemAccs,
        },
        instruction::{
            CloseEmptyPrivatePool as CloseArgs, CreatePrivatePool as CreateArgs,
            RedeemInviteCodeOneTicket as RedeemArgs,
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

const ERR_NON_EMPTY_POOL: u32 = 6022;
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

/// Create a private pool with the sample 4-code merkle root.
fn make_private_pool(svm: &mut litesvm::LiteSVM, creator: &Keypair, mode: AccessMode) -> Pubkey {
    let codes: Vec<&[u8]> = SAMPLE_CODES.to_vec();
    let (_, _, root) = merkle_tree_from_codes(&codes);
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
            ticket_price: 10_000_000,
            duration: 24 * 60 * 60,
            creator_fee_bps: 100,
            access_mode: mode,
            merkle_root: root,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[creator]).unwrap();
    svm.send_transaction(tx).expect("create pool");
    pool
}

fn close(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    creator: &Keypair,
) -> litesvm::types::TransactionResult {
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: CloseAccs {
            pool,
            creator: creator.pubkey(),
        }
        .to_account_metas(None),
        data: CloseArgs {}.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&creator.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[creator]).unwrap();
    svm.send_transaction(tx)
}

#[test]
fn close_empty_private_pool_refunds_rent_and_zeroes_account() {
    let (mut svm, creator) = svm_with_funded_deployer();
    let pool = make_private_pool(&mut svm, &creator, AccessMode::WhitelistMode);

    let creator_before = svm.get_balance(&creator.pubkey()).unwrap();
    let pool_lamports_before = svm.get_balance(&pool).unwrap();
    assert!(pool_lamports_before > 0, "pool was funded with rent");

    close(&mut svm, pool, &creator).expect("close empty pool");

    // Pool account is zeroed (Anchor's `close = creator` drains lamports).
    assert_eq!(
        svm.get_balance(&pool).unwrap_or(0),
        0,
        "pool PDA's lamports drained"
    );
    // Creator gained ~rent_lamports - tx_fee.
    let creator_after = svm.get_balance(&creator.pubkey()).unwrap();
    let net_gain = creator_after as i128 - creator_before as i128;
    assert!(
        net_gain > pool_lamports_before as i128 - 100_000,
        "creator gained ~the rent (minus tx fee), got delta {}",
        net_gain
    );
}

#[test]
fn close_empty_private_pool_by_non_creator_fails() {
    let (mut svm, creator) = svm_with_funded_deployer();
    let pool = make_private_pool(&mut svm, &creator, AccessMode::WhitelistMode);

    let attacker = fresh_funded_buyer(&mut svm, 100_000_000);
    let result = close(&mut svm, pool, &attacker);
    assert!(
        result.is_err(),
        "non-creator must not be able to close (has_one constraint)"
    );
}

#[test]
fn close_empty_private_pool_with_tickets_fails() {
    let (mut svm, creator) = svm_with_funded_deployer();
    let codes: Vec<&[u8]> = SAMPLE_CODES.to_vec();
    let (_, layers, _) = merkle_tree_from_codes(&codes);
    let pool = make_private_pool(&mut svm, &creator, AccessMode::OneCodePerTicket);

    // Mint 1 ticket via OneCodePerTicket redeem so total_tickets = 1.
    let buyer = fresh_funded_buyer(&mut svm, 100_000_000);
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
    svm.send_transaction(tx).expect("redeem");

    // Now total_tickets = 1; close must fail.
    let result = close(&mut svm, pool, &creator);
    assert!(
        fails_with_anchor_error(result, ERR_NON_EMPTY_POOL),
        "expected NonEmptyPool (code {}) when pool has tickets",
        ERR_NON_EMPTY_POOL,
    );
}
