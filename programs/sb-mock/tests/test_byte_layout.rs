//! Drift-detection harness: asserts that sb-mock writes byte-for-byte the
//! same `RandomnessAccountData` layout as the existing
//! `programs/raffle/tests/common::mock_switchboard_randomness` helper.
//! If either drifts, this test fails.
//!
//! Gated on `--features localnet-mock` because sb_mock.so is only built
//! with that feature.

#![cfg(feature = "localnet-mock")]

use anchor_lang::{InstructionData, ToAccountMetas};
use litesvm::LiteSVM;
use sb_mock::{SB_RANDOMNESS_DATA_LEN, SB_RANDOMNESS_DISCRIMINATOR};
use solana_account::Account;
use solana_instruction::Instruction;
use solana_keypair::Keypair;
use solana_message::{Message, VersionedMessage};
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use solana_transaction::versioned::VersionedTransaction;

const SB_MOCK_PROGRAM_ID: Pubkey =
    solana_pubkey::pubkey!("SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv");
const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");

const SB_MOCK_SO: &[u8] = include_bytes!("../../../target/deploy/sb_mock.so");

/// Mirrors mock_switchboard_randomness in raffle's test helpers
/// (programs/raffle/tests/common/mod.rs:224).
fn expected_bytes(
    seed_slot: u64,
    reveal_slot: u64,
    value: [u8; 32],
) -> [u8; SB_RANDOMNESS_DATA_LEN] {
    let mut data = [0u8; SB_RANDOMNESS_DATA_LEN];
    data[0..8].copy_from_slice(&SB_RANDOMNESS_DISCRIMINATOR);
    data[104..112].copy_from_slice(&seed_slot.to_le_bytes());
    data[144..152].copy_from_slice(&reveal_slot.to_le_bytes());
    data[152..184].copy_from_slice(&value);
    data
}

#[test]
fn create_randomness_writes_canonical_layout() {
    let mut svm = LiteSVM::new();
    svm.add_program(SB_MOCK_PROGRAM_ID, SB_MOCK_SO)
        .expect("add sb-mock program");

    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 1_000_000_000).unwrap();

    let randomness = Keypair::new();

    let seed_slot: u64 = 42;
    let reveal_slot: u64 = 99;
    let value: [u8; 32] = [0xAB; 32];

    let accounts = sb_mock::accounts::CreateRandomness {
        randomness: randomness.pubkey(),
        payer: payer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: SB_MOCK_PROGRAM_ID,
        accounts: accounts.to_account_metas(None),
        data: sb_mock::instruction::CreateRandomness {
            _seed_slot: seed_slot,
            _reveal_slot: reveal_slot,
            _value: value,
        }
        .data(),
    };

    let msg = Message::new_with_blockhash(&[ix], Some(&payer.pubkey()), &svm.latest_blockhash());
    // randomness is writable but not a signer in the current stub (UncheckedAccount #[account(mut)]).
    // Task 3 will add is_signer=true via AccountMeta when the system-program CPI is wired up.
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&payer]).unwrap();
    svm.send_transaction(tx).expect("create_randomness");

    let acc: Account = svm
        .get_account(&randomness.pubkey())
        .expect("account exists");
    assert_eq!(
        acc.data.len(),
        SB_RANDOMNESS_DATA_LEN,
        "expected {}-byte account, got {}",
        SB_RANDOMNESS_DATA_LEN,
        acc.data.len()
    );
    assert_eq!(
        acc.owner, SB_MOCK_PROGRAM_ID,
        "owner must be sb-mock program"
    );

    let expected = expected_bytes(seed_slot, reveal_slot, value);
    assert_eq!(
        acc.data.as_slice(),
        &expected[..],
        "byte layout mismatch — sb-mock must produce the same bytes as mock_switchboard_randomness in raffle/tests/common/mod.rs"
    );
}
