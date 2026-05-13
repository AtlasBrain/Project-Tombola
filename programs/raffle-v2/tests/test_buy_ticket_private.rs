//! Step-10 tests for `buy_ticket_private` (WhitelistMode-only flow).

#![allow(clippy::result_large_err)]

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle_v2::{
        accounts::{
            BuyTicketPrivate as BuyAccs, CreatePrivatePool as CreateAccs,
            RedeemInviteCodeWhitelist as RedeemAccs,
        },
        constants::TICKET_PRICE_LAMPORTS,
        instruction::{
            BuyTicketPrivate as BuyArgs, CreatePrivatePool as CreateArgs,
            RedeemInviteCodeWhitelist as RedeemArgs,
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
const ERR_ZERO_QUANTITY: u32 = 6005;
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

const SAMPLE_CODES: [&[u8]; 4] = [b"a-code", b"b-code", b"c-code", b"d-code"];

/// Spin up an SVM with: a WhitelistMode private pool + one redeemed buyer
/// who now has a `Whitelisted` PDA. Returns (svm, pool, buyer, root, layers).
fn setup_whitelist_pool_with_buyer() -> (litesvm::LiteSVM, Pubkey, Keypair) {
    let (mut svm, creator) = svm_with_funded_deployer();
    let codes_slice: Vec<&[u8]> = SAMPLE_CODES.to_vec();
    let (_, layers, root) = merkle_tree_from_codes(&codes_slice);

    // Create private pool, WhitelistMode.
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
    svm.send_transaction(tx).expect("create private pool");

    // Redeem code 0 for a fresh buyer → gets Whitelisted PDA.
    let buyer = fresh_funded_buyer(&mut svm, 2_000_000_000);
    let code = SAMPLE_CODES[0].to_vec();
    let proof = proof_for(&layers, 0);
    let code_hash = hash_leaf(&code);
    let ix = Instruction {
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
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&buyer]).unwrap();
    svm.send_transaction(tx).expect("redeem whitelist");

    (svm, pool, buyer)
}

fn buy_private(
    svm: &mut litesvm::LiteSVM,
    pool: Pubkey,
    buyer: &Keypair,
    first_ticket_id: u64,
    quantity: u64,
) -> litesvm::types::TransactionResult {
    let accs = BuyAccs {
        pool,
        whitelisted: whitelisted_pda(&pool, &buyer.pubkey()),
        ticket_batch: batch_pda(&pool, first_ticket_id),
        buyer: buyer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accs.to_account_metas(None),
        data: BuyArgs { quantity }.data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[buyer]).unwrap();
    svm.send_transaction(tx)
}

fn read_private_pool(svm: &litesvm::LiteSVM, addr: Pubkey) -> raffle_v2::PrivatePool {
    let acc = svm.get_account(&addr).expect("pool exists");
    anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
}

#[test]
fn buy_ticket_private_whitelisted_buyer_can_buy_multiple_tickets() {
    let (mut svm, pool, buyer) = setup_whitelist_pool_with_buyer();

    let qty = 7u64;
    buy_private(&mut svm, pool, &buyer, 0, qty).expect("buy succeeds");

    let p = read_private_pool(&svm, pool);
    assert_eq!(p.total_tickets, qty);
    assert_eq!(p.total_pot, qty * TICKET_PRICE_LAMPORTS);

    let batch_acc = svm.get_account(&batch_pda(&pool, 0)).unwrap();
    let batch: raffle_v2::TicketBatch =
        anchor_lang::AccountDeserialize::try_deserialize(&mut batch_acc.data.as_slice()).unwrap();
    assert_eq!(batch.first_ticket_id, 0);
    assert_eq!(batch.last_ticket_id, qty - 1);
    assert_eq!(batch.owner, buyer.pubkey());
}

#[test]
fn buy_ticket_private_buyer_without_whitelist_fails() {
    let (mut svm, pool, _whitelisted_buyer) = setup_whitelist_pool_with_buyer();
    // A different buyer who never redeemed → no Whitelisted PDA exists.
    let attacker = fresh_funded_buyer(&mut svm, 2_000_000_000);

    let result = buy_private(&mut svm, pool, &attacker, 0, 1);
    assert!(
        result.is_err(),
        "buyer without Whitelisted PDA must fail at the seeds constraint"
    );
}

#[test]
fn buy_ticket_private_after_close_time_fails() {
    let (mut svm, pool, buyer) = setup_whitelist_pool_with_buyer();

    // Pool was created with 24h duration. Bump 25h.
    let mut clock = svm.get_sysvar::<anchor_lang::solana_program::clock::Clock>();
    clock.unix_timestamp += 25 * 60 * 60;
    svm.set_sysvar(&clock);

    let result = buy_private(&mut svm, pool, &buyer, 0, 1);
    assert!(
        fails_with_anchor_error(result, ERR_POOL_CLOSED),
        "expected PoolClosed (code {}) after close_time",
        ERR_POOL_CLOSED,
    );
}

#[test]
fn buy_ticket_private_zero_quantity_fails() {
    let (mut svm, pool, buyer) = setup_whitelist_pool_with_buyer();
    let result = buy_private(&mut svm, pool, &buyer, 0, 0);
    assert!(
        fails_with_anchor_error(result, ERR_ZERO_QUANTITY),
        "expected ZeroQuantity (code {})",
        ERR_ZERO_QUANTITY,
    );
}

#[test]
fn buy_ticket_private_two_calls_yield_two_batches() {
    let (mut svm, pool, buyer) = setup_whitelist_pool_with_buyer();
    buy_private(&mut svm, pool, &buyer, 0, 3).expect("first buy");
    buy_private(&mut svm, pool, &buyer, 3, 4).expect("second buy");

    let p = read_private_pool(&svm, pool);
    assert_eq!(p.total_tickets, 7);
    assert_eq!(p.total_pot, 7 * TICKET_PRICE_LAMPORTS);

    let b1: raffle_v2::TicketBatch = {
        let acc = svm.get_account(&batch_pda(&pool, 0)).unwrap();
        anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
    };
    assert_eq!((b1.first_ticket_id, b1.last_ticket_id), (0, 2));

    let b2: raffle_v2::TicketBatch = {
        let acc = svm.get_account(&batch_pda(&pool, 3)).unwrap();
        anchor_lang::AccountDeserialize::try_deserialize(&mut acc.data.as_slice()).unwrap()
    };
    assert_eq!((b2.first_ticket_id, b2.last_ticket_id), (3, 6));
}
