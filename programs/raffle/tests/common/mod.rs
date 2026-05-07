//! Shared LiteSVM setup for raffle integration tests.
//!
//! Background: `initialize_protocol` verifies the caller is the program's
//! upgrade authority. LiteSVM's `add_program` loads under the upgradeable
//! loader correctly, but hardcodes `upgrade_authority_address: None`.
//!
//! Strategy: let `add_program` do the standard load (program + program_data
//! accounts wired up correctly), then `set_account` the program_data with a
//! patched header that carries our desired upgrade authority.
//!
//! Two helpers:
//!   - `svm_with_upgrade_authority(auth)` — load program with `auth` set
//!   - `svm_with_funded_deployer()` — happy path: deployer == auth, funded
//!
//! All other tests with negative-path needs build on the first form.

#![allow(dead_code)]

use anchor_lang::solana_program::bpf_loader_upgradeable;
use anchor_lang::solana_program::clock::Clock;
use anchor_lang::{InstructionData, ToAccountMetas};
use litesvm::LiteSVM;
use solana_account::Account;
use solana_instruction::Instruction;
use solana_keypair::Keypair;
use solana_message::{Message, VersionedMessage};
use solana_pubkey::Pubkey;
use solana_signer::Signer;
use solana_transaction::versioned::VersionedTransaction;

/// Default unix_timestamp the helpers seed into the Clock sysvar:
/// 2026-01-01T00:00:00Z. Picked because:
///   - safely far in the future (no past-time validation off-by-one bugs)
///   - lets `+ DURATION_*` arithmetic produce realistic close_times
///   - constant across runs, so tests are deterministic
pub const TEST_CLOCK_UNIX: i64 = 1_767_225_600;

/// Anchor-generated program ID. Must match `declare_id!()` in lib.rs.
pub const PROGRAM_ID: Pubkey =
    solana_pubkey::pubkey!("qWyk54XHmEaRhYCuuhoEPKSWRnucyiUiVJGZJFvZB1M");

/// Path of the compiled SBF artifact, relative to this test crate.
pub const PROGRAM_SO: &[u8] = include_bytes!("../../../../target/deploy/raffle.so");

/// Returns the BPF-upgradeable ProgramData PDA for a given program ID.
pub fn programdata_address(program_id: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[program_id.as_ref()], &bpf_loader_upgradeable::id()).0
}

/// Patch the program_data account to set its upgrade authority. Assumes the
/// program is already loaded via `add_program` (so the account exists).
fn patch_upgrade_authority(svm: &mut LiteSVM, upgrade_authority: Pubkey) {
    let pd_addr = programdata_address(&PROGRAM_ID);
    let existing = svm
        .get_account(&pd_addr)
        .expect("program_data must already exist (call add_program first)");

    // ProgramData layout (45-byte header + bytecode):
    //   [u32 disc=3][u64 slot][u8 opt-tag][32 bytes auth][bytecode...]
    // We rewrite the 33 bytes of the optional pubkey to Some(upgrade_authority).
    let mut data = existing.data.clone();
    assert!(data.len() >= 45, "program_data header must be >= 45 bytes");
    data[12] = 1; // Option<Pubkey>::Some tag
    data[13..45].copy_from_slice(upgrade_authority.as_ref());

    let patched = Account {
        lamports: existing.lamports,
        data,
        owner: existing.owner,
        executable: existing.executable,
        rent_epoch: existing.rent_epoch,
    };
    svm.set_account(pd_addr, patched)
        .expect("patch program_data");
}

/// Set the Clock sysvar to `TEST_CLOCK_UNIX`. LiteSVM defaults it to 0, which
/// silently breaks any handler that uses `Clock::get()?.unix_timestamp`.
pub fn set_test_clock(svm: &mut LiteSVM) {
    let mut clock = svm.get_sysvar::<Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX;
    svm.set_sysvar(&clock);
}

/// Build a fresh LiteSVM with the raffle program loaded, `upgrade_authority`
/// installed in the program_data account, and the Clock sysvar set to a
/// realistic timestamp.
pub fn svm_with_upgrade_authority(upgrade_authority: Pubkey) -> LiteSVM {
    let mut svm = LiteSVM::new();
    svm.add_program(PROGRAM_ID, PROGRAM_SO)
        .expect("add raffle program");
    patch_upgrade_authority(&mut svm, upgrade_authority);
    set_test_clock(&mut svm);
    svm
}

/// Convenience: spin up an SVM where a fresh keypair is *both* the program's
/// upgrade authority and a funded payer — the common happy-path setup.
pub fn svm_with_funded_deployer() -> (LiteSVM, Keypair) {
    let deployer = Keypair::new();
    let mut svm = svm_with_upgrade_authority(deployer.pubkey());
    svm.airdrop(&deployer.pubkey(), 10_000_000_000).unwrap();
    (svm, deployer)
}

// ---------- PDA derivation helpers ----------

pub fn config_pda() -> Pubkey {
    Pubkey::find_program_address(&[b"config"], &PROGRAM_ID).0
}

pub fn counter_pda(pool_type: u8) -> Pubkey {
    Pubkey::find_program_address(&[b"counter", &[pool_type]], &PROGRAM_ID).0
}

pub fn pool_pda(pool_type: u8, round: u64) -> Pubkey {
    Pubkey::find_program_address(
        &[b"public_pool", &[pool_type], &round.to_le_bytes()],
        &PROGRAM_ID,
    )
    .0
}

pub fn batch_pda(pool: &Pubkey, first_ticket_id: u64) -> Pubkey {
    Pubkey::find_program_address(
        &[b"batch", pool.as_ref(), &first_ticket_id.to_le_bytes()],
        &PROGRAM_ID,
    )
    .0
}

// ---------- Higher-level setup ----------

const SYSTEM_PROGRAM_ID: Pubkey = solana_pubkey::pubkey!("11111111111111111111111111111111");

/// Initializes a Weekly public pool with `close_time = TEST_CLOCK_UNIX +
/// DURATION_WEEKLY` and returns (svm, payer, pool_pda). Skips
/// `initialize_protocol` because step 2 D-024 established that pool init has
/// no dependency on it.
pub fn svm_with_weekly_pool_open() -> (LiteSVM, Keypair, Pubkey) {
    use raffle::accounts::InitializePublicPool as InitPoolAccounts;
    use raffle::instruction::InitializePublicPool as InitPoolArgs;

    let (mut svm, payer) = svm_with_funded_deployer();

    // Weekly = pool_type 0; round = 1.
    let pool_type: u8 = 0;
    let close_time = TEST_CLOCK_UNIX + 7 * 86_400;

    let accounts = InitPoolAccounts {
        counter: counter_pda(pool_type),
        pool: pool_pda(pool_type, 1),
        payer: payer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accounts.to_account_metas(None),
        data: InitPoolArgs {
            pool_type,
            first_close_time: close_time,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&payer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&payer]).unwrap();
    svm.send_transaction(tx).expect("init weekly pool");

    let pool = pool_pda(pool_type, 1);
    (svm, payer, pool)
}

/// Airdrop helper that returns a freshly-keyed funded Keypair.
pub fn fresh_funded_buyer(svm: &mut LiteSVM, lamports: u64) -> Keypair {
    let kp = Keypair::new();
    svm.airdrop(&kp.pubkey(), lamports).unwrap();
    kp
}
