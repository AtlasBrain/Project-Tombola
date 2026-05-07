//! Step-2 tests for `initialize_protocol`. Each test boots a fresh LiteSVM
//! with the raffle program loaded under the BPF Upgradeable Loader so the
//! handler's upgrade-authority check has a real ProgramData account to
//! validate against.
//!
//! See `common/mod.rs` for the SVM/program setup helpers.

mod common;

use {
    anchor_lang::{InstructionData, ToAccountMetas},
    common::*,
    raffle::{
        accounts::InitializeProtocol as InitializeProtocolAccounts,
        instruction::InitializeProtocol as InitializeProtocolArgs,
    },
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

fn config_pda() -> Pubkey {
    Pubkey::find_program_address(&[b"config"], &PROGRAM_ID).0
}

fn build_initialize_protocol_ix(
    deployer: &Keypair,
    treasury: Pubkey,
    vrf_oracle: Pubkey,
) -> Instruction {
    let accounts = InitializeProtocolAccounts {
        config: config_pda(),
        deployer: deployer.pubkey(),
        program: PROGRAM_ID,
        program_data: programdata_address(&PROGRAM_ID),
        system_program: solana_pubkey::pubkey!("11111111111111111111111111111111"),
    };
    Instruction {
        program_id: PROGRAM_ID,
        accounts: accounts.to_account_metas(None),
        data: InitializeProtocolArgs {
            treasury,
            vrf_oracle,
        }
        .data(),
    }
}

/// Anchor error codes start at 6000 and follow declaration order in
/// `error.rs`. Unauthorized is variant 0 → 6000.
const ERR_UNAUTHORIZED: u32 = 6000;

fn fails_with_anchor_error(
    result: litesvm::types::TransactionResult,
    expected_code: u32,
) -> bool {
    match result {
        Ok(_) => false,
        Err(meta) => meta.meta.logs.iter().any(|l| {
            l.contains(&format!("Error Number: {}", expected_code))
        }),
    }
}

#[test]
fn initialize_protocol_writes_config_fields() {
    let (mut svm, deployer) = svm_with_funded_deployer();

    let treasury = Pubkey::new_unique();
    let vrf_oracle = Pubkey::new_unique();

    let ix = build_initialize_protocol_ix(&deployer, treasury, vrf_oracle);
    let msg = Message::new_with_blockhash(
        &[ix],
        Some(&deployer.pubkey()),
        &svm.latest_blockhash(),
    );
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&deployer]).unwrap();

    svm.send_transaction(tx).expect("initialize_protocol tx");

    // Read back the on-chain ProtocolConfig account and assert each field is
    // exactly what the handler must have written. Fields default to zero/
    // Pubkey::default() before any writes — those defaults are what catches
    // the stub handler.
    let cfg_account = svm.get_account(&config_pda()).expect("config exists");
    let cfg: raffle::ProtocolConfig = anchor_lang::AccountDeserialize::try_deserialize(
        &mut cfg_account.data.as_slice(),
    )
    .expect("deserialize ProtocolConfig");

    assert_eq!(cfg.treasury, treasury, "treasury must equal arg");
    assert_eq!(cfg.vrf_oracle, vrf_oracle, "vrf_oracle must equal arg");
    assert_eq!(cfg.protocol_fee_bps, 50, "protocol fee must be 50 bps (spec § Payout split)");
    assert_eq!(cfg.max_creator_fee_bps, 500, "max creator fee must be 500 bps");
    assert_ne!(cfg.bump, 0, "bump must be set (canonical bump never 0 in practice for this PDA)");
}

#[test]
fn initialize_protocol_rejects_caller_who_isnt_upgrade_authority() {
    // Program's upgrade authority is `auth_a`, but `attacker` (a different
    // keypair) tries to call init. The Anchor account constraint on
    // program_data.upgrade_authority_address must reject the tx with
    // Unauthorized (error code 6000).
    let auth_a = Pubkey::new_unique();
    let mut svm = svm_with_upgrade_authority(auth_a);

    let attacker = Keypair::new();
    svm.airdrop(&attacker.pubkey(), 10_000_000_000).unwrap();

    let ix = build_initialize_protocol_ix(
        &attacker,
        Pubkey::new_unique(),
        Pubkey::new_unique(),
    );
    let msg = Message::new_with_blockhash(
        &[ix],
        Some(&attacker.pubkey()),
        &svm.latest_blockhash(),
    );
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&attacker]).unwrap();

    let result = svm.send_transaction(tx);
    assert!(
        fails_with_anchor_error(result, ERR_UNAUTHORIZED),
        "expected Unauthorized (code {}) when caller != upgrade authority",
        ERR_UNAUTHORIZED,
    );
}

#[test]
fn initialize_protocol_rejects_second_call() {
    // First call succeeds; second call must fail because Anchor's `init`
    // constraint refuses to (re)create an account that already exists.
    let (mut svm, deployer) = svm_with_funded_deployer();
    let treasury = Pubkey::new_unique();
    let vrf_oracle = Pubkey::new_unique();

    // 1st call
    let ix1 = build_initialize_protocol_ix(&deployer, treasury, vrf_oracle);
    let msg1 = Message::new_with_blockhash(
        &[ix1],
        Some(&deployer.pubkey()),
        &svm.latest_blockhash(),
    );
    let tx1 = VersionedTransaction::try_new(VersionedMessage::Legacy(msg1), &[&deployer]).unwrap();
    svm.send_transaction(tx1).expect("first init succeeds");

    // 2nd call (same deployer, different args) — must fail.
    let ix2 = build_initialize_protocol_ix(
        &deployer,
        Pubkey::new_unique(),
        Pubkey::new_unique(),
    );
    let msg2 = Message::new_with_blockhash(
        &[ix2],
        Some(&deployer.pubkey()),
        &svm.latest_blockhash(),
    );
    let tx2 = VersionedTransaction::try_new(VersionedMessage::Legacy(msg2), &[&deployer]).unwrap();
    let result = svm.send_transaction(tx2);
    assert!(result.is_err(), "second initialize_protocol must fail");

    // The on-chain config must still reflect the *first* call's args, not the
    // second call's, proving no state leaked through.
    let cfg_account = svm.get_account(&config_pda()).expect("config exists");
    let cfg: raffle::ProtocolConfig = anchor_lang::AccountDeserialize::try_deserialize(
        &mut cfg_account.data.as_slice(),
    )
    .expect("deserialize ProtocolConfig");
    assert_eq!(cfg.treasury, treasury, "first treasury must persist");
    assert_eq!(cfg.vrf_oracle, vrf_oracle, "first vrf_oracle must persist");
}
