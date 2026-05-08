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

/// Slot the Clock sysvar starts at. LiteSVM defaults to 0, which trips any
/// handler that asserts a non-zero slot (e.g. step-4 commit_draw stores
/// `commit_slot = clock.slot` and tests assert > 0). Set high enough to
/// leave room for slot increments during a test.
pub const TEST_CLOCK_START_SLOT: u64 = 100;

/// Set the Clock sysvar to `TEST_CLOCK_UNIX` + `TEST_CLOCK_START_SLOT`.
/// LiteSVM defaults both fields to 0, which silently breaks any handler
/// that uses `Clock::get()?.unix_timestamp` or `clock.slot`.
pub fn set_test_clock(svm: &mut LiteSVM) {
    let mut clock = svm.get_sysvar::<Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX;
    clock.slot = TEST_CLOCK_START_SLOT;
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

    // D-069 / MEDIUM-1: payer must be the upgrade authority. Helper installs
    // the test deployer as upgrade authority via patch_upgrade_authority.
    let accounts = InitPoolAccounts {
        counter: counter_pda(pool_type),
        pool: pool_pda(pool_type, 1),
        payer: payer.pubkey(),
        program: PROGRAM_ID,
        program_data: programdata_address(&PROGRAM_ID),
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

// ==================== Switchboard On-Demand mock ====================
//
// Real Switchboard isn't loaded into LiteSVM. We fabricate the post-reveal
// state of a `RandomnessAccountData` account so our `settle_draw_public`
// handler's `RandomnessAccountData::parse(...)` + `get_value(clock.slot)`
// chain returns the value of our choice.
//
// Layout (matches `switchboard-on-demand-0.10.8::on_demand::accounts::randomness`):
//   discriminator: [u8; 8]   = [10, 66, 229, 135, 220, 239, 217, 114]
//   authority:     Pubkey    (32 bytes)
//   queue:         Pubkey    (32)
//   seed_slothash: [u8; 32]
//   seed_slot:     u64       (8, little-endian)
//   oracle:        Pubkey    (32)
//   reveal_slot:   u64       (8, little-endian)
//   value:         [u8; 32]
//   _ebuf2:        [u8; 96]
//   _ebuf1:        [u8; 128]
//   total = 408 bytes
//
// The struct is `#[repr(C)]` Pod with no alignment padding (all fields are
// either [u8; N] or u64 placed at 8-aligned positions), so a hand-rolled
// byte buffer matches `bytemuck::from_bytes` exactly.

const SB_DISCRIMINATOR: [u8; 8] = [10, 66, 229, 135, 220, 239, 217, 114];
pub const SB_RANDOMNESS_ACCOUNT_LEN: usize = 408;

/// Mainnet On-Demand program id, used as account owner for the mock. The
/// raffle's `settle_draw_public` does not check this owner because it parses
/// via raw bytes, but mirroring real layout helps catch drift.
pub const SB_MAINNET_PROGRAM_ID: Pubkey =
    solana_pubkey::pubkey!("SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv");

/// Inject a fully-fabricated post-reveal `RandomnessAccountData` at the given
/// pubkey. `value_seed` is hashed (well, just expanded) into the 32-byte
/// `value` field — pass any u64 for deterministic test outcomes.
pub fn mock_switchboard_randomness(
    svm: &mut LiteSVM,
    randomness_pk: Pubkey,
    seed_slot: u64,
    reveal_slot: u64,
    value_seed: u64,
) {
    let mut data = vec![0u8; SB_RANDOMNESS_ACCOUNT_LEN];
    // discriminator
    data[0..8].copy_from_slice(&SB_DISCRIMINATOR);
    // authority @ offset 8 — leave zero
    // queue @ offset 40 — leave zero
    // seed_slothash @ offset 72 — leave zero
    // seed_slot @ offset 104
    data[104..112].copy_from_slice(&seed_slot.to_le_bytes());
    // oracle @ offset 112 — leave zero
    // reveal_slot @ offset 144
    data[144..152].copy_from_slice(&reveal_slot.to_le_bytes());
    // value @ offset 152 — fan out value_seed across 32 bytes so a test
    // wanting `winning_ticket = N` can pick a `value_seed` that produces N
    // mod total_tickets. We just expand: value[0..8] = value_seed_le, rest 0.
    data[152..160].copy_from_slice(&value_seed.to_le_bytes());
    // _ebuf2 @ 184, _ebuf1 @ 280 — leave zero

    // Lamports: rent-exempt for 408 bytes. ~0.0029 SOL is plenty.
    let acc = Account {
        lamports: 5_000_000,
        data,
        owner: SB_MAINNET_PROGRAM_ID,
        executable: false,
        rent_epoch: 0,
    };
    svm.set_account(randomness_pk, acc)
        .expect("set switchboard randomness account");
}

/// Set the LiteSVM clock's `slot` field. LiteSVM has separate cursor for slot
/// and unix_timestamp; settle tests need slot to match the randomness
/// account's `reveal_slot` field.
pub fn set_test_slot(svm: &mut LiteSVM, slot: u64) {
    let mut clock = svm.get_sysvar::<Clock>();
    clock.slot = slot;
    svm.set_sysvar(&clock);
}

// ==================== Merkle test helpers ====================
//
// Mirrors the on-chain `merkle::hash_leaf` + `verify_proof` scheme so tests
// can build a tree, snapshot the root, and produce proofs for known leaves.
// Same scheme as `programs/raffle/src/merkle.rs` tests (D-046, D-047).

use solana_keccak_hasher as keccak;

/// On-chain leaf-hash function (must match `raffle::merkle::hash_leaf`).
pub fn hash_leaf(code: &[u8]) -> [u8; 32] {
    let inner = keccak::hashv(&[code]).to_bytes();
    keccak::hashv(&[&inner]).to_bytes()
}

/// Builds a sorted-pair Merkle tree from the given leaf hashes; returns the
/// root and the layered tree (used by `proof_for`).
pub fn build_merkle_tree(leaves: Vec<[u8; 32]>) -> ([u8; 32], Vec<Vec<[u8; 32]>>) {
    assert!(!leaves.is_empty(), "empty tree");
    let mut layers = vec![leaves];
    while layers.last().unwrap().len() > 1 {
        let cur = layers.last().unwrap();
        let mut next = Vec::with_capacity(cur.len().div_ceil(2));
        for chunk in cur.chunks(2) {
            if chunk.len() == 2 {
                let (a, b) = if chunk[0] <= chunk[1] {
                    (chunk[0], chunk[1])
                } else {
                    (chunk[1], chunk[0])
                };
                next.push(keccak::hashv(&[&a, &b]).to_bytes());
            } else {
                next.push(chunk[0]);
            }
        }
        layers.push(next);
    }
    let root = layers.last().unwrap()[0];
    (root, layers)
}

/// Produces the proof for the leaf at `index` in the layered tree.
pub fn proof_for(layers: &[Vec<[u8; 32]>], mut index: usize) -> Vec<[u8; 32]> {
    let mut proof = Vec::new();
    for layer in &layers[..layers.len() - 1] {
        let sibling_idx = index ^ 1;
        if sibling_idx < layer.len() {
            proof.push(layer[sibling_idx]);
        }
        index /= 2;
    }
    proof
}

/// Hash, layered tree, and Merkle root for a set of raw codes.
pub type TreeBundle = (Vec<[u8; 32]>, Vec<Vec<[u8; 32]>>, [u8; 32]);

/// Convenience: build the leaves + tree + root from raw codes in one call.
pub fn merkle_tree_from_codes(codes: &[&[u8]]) -> TreeBundle {
    let leaves: Vec<[u8; 32]> = codes.iter().map(|c| hash_leaf(c)).collect();
    let (root, layers) = build_merkle_tree(leaves.clone());
    (leaves, layers, root)
}

// ==================== Private-pool PDA derivation ====================

pub fn private_pool_pda(creator: &Pubkey, pool_id: u64) -> Pubkey {
    Pubkey::find_program_address(
        &[b"private_pool", creator.as_ref(), &pool_id.to_le_bytes()],
        &PROGRAM_ID,
    )
    .0
}

pub fn redemption_pda(pool: &Pubkey, code_hash: &[u8; 32]) -> Pubkey {
    Pubkey::find_program_address(&[b"redeem", pool.as_ref(), code_hash], &PROGRAM_ID).0
}

pub fn whitelisted_pda(pool: &Pubkey, wallet: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(
        &[b"whitelisted", pool.as_ref(), wallet.as_ref()],
        &PROGRAM_ID,
    )
    .0
}

// ==================== Higher-level "ready for settle" setup ====================

/// Output of [`setup_committed_pool`]. Holds the SVM and every pubkey/keypair
/// the settle/retry tests need to construct an instruction.
pub struct CommittedPoolSetup {
    pub svm: LiteSVM,
    /// Address of the round's PublicPool PDA.
    pub pool: Pubkey,
    /// Treasury pubkey passed into `initialize_protocol`. settle pays
    /// `protocol_fee - vrf_paid` here.
    pub treasury: Pubkey,
    /// The Switchboard randomness account pubkey bound to the round.
    pub randomness_pk: Pubkey,
    /// One funded keypair per call in `buyer_quantities`, in order. Each
    /// buyer's batch starts at the cumulative ticket count up to that index.
    pub buyers: Vec<Keypair>,
    /// The slot at which `commit_draw_public` ran. Settle expects clock.slot
    /// to be set to this slot's *reveal_slot* (commit_slot + a small bump).
    pub commit_slot: u64,
}

impl CommittedPoolSetup {
    /// Returns the TicketBatch PDA for the n-th buyer (0-indexed). Each
    /// buyer gets exactly one batch in this helper.
    pub fn batch_for(&self, idx: usize, buyer_quantities: &[u64]) -> Pubkey {
        let first = buyer_quantities[..idx].iter().sum::<u64>();
        batch_pda(&self.pool, first)
    }
}

/// Fastest path to a Resolved round-1 weekly pool: init_pool, fast-forward
/// past close_time, commit_draw on the empty pool (zero-ticket short-circuit
/// transitions straight to Resolved per spec line 105). Skips
/// `initialize_protocol` because reopen doesn't need ProtocolConfig.
///
/// Returns (svm, payer, pool_pk) where pool_pk is the round-1 PDA, now in
/// state Resolved with no winner.
pub fn svm_with_resolved_round_one() -> (LiteSVM, Keypair, Pubkey) {
    use raffle::accounts::CommitDrawPublic as CommitAccs;
    use raffle::instruction::CommitDrawPublic as CommitArgs;

    let (mut svm, payer, pool) = svm_with_weekly_pool_open();

    // Fast-forward past close_time.
    let mut clock = svm.get_sysvar::<Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + 8 * 86_400;
    svm.set_sysvar(&clock);

    // Zero-ticket commit transitions Open → Resolved directly.
    let randomness_pk = Pubkey::new_unique();
    let accs = CommitAccs {
        pool,
        randomness_account: randomness_pk,
        caller: payer.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: accs.to_account_metas(None),
        data: CommitArgs {
            pool_type: 0,
            round: 1,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&payer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&payer]).unwrap();
    svm.send_transaction(tx).expect("commit on empty pool");

    (svm, payer, pool)
}

/// End-to-end setup: init_protocol → init_pool → buy from N buyers →
/// fast-forward → commit_draw. Returns a [`CommittedPoolSetup`] ready for
/// settle/retry tests to consume.
pub fn setup_committed_pool(buyer_quantities: &[u64]) -> CommittedPoolSetup {
    use raffle::accounts::{
        BuyTicketPublic as BuyAccs, CommitDrawPublic as CommitAccs,
        InitializeProtocol as InitProtoAccs, InitializePublicPool as InitPoolAccs,
    };
    use raffle::instruction::{
        BuyTicketPublic as BuyArgs, CommitDrawPublic as CommitArgs,
        InitializeProtocol as InitProtoArgs, InitializePublicPool as InitPoolArgs,
    };

    let (mut svm, deployer) = svm_with_funded_deployer();

    // ---- initialize_protocol with deployer as upgrade authority ----
    let treasury = Pubkey::new_unique();
    let vrf_oracle = Pubkey::new_unique();
    let init_proto_accs = InitProtoAccs {
        config: config_pda(),
        deployer: deployer.pubkey(),
        program: PROGRAM_ID,
        program_data: programdata_address(&PROGRAM_ID),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: init_proto_accs.to_account_metas(None),
        data: InitProtoArgs {
            treasury,
            vrf_oracle,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&deployer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&deployer]).unwrap();
    svm.send_transaction(tx).expect("init_protocol");

    // ---- initialize_public_pool: weekly, round 1 ----
    let pool_type: u8 = 0;
    let close_time = TEST_CLOCK_UNIX + 7 * 86_400;
    // D-069: pool init now requires upgrade authority. Same pattern as init_protocol.
    let init_pool_accs = InitPoolAccs {
        counter: counter_pda(pool_type),
        pool: pool_pda(pool_type, 1),
        payer: deployer.pubkey(),
        program: PROGRAM_ID,
        program_data: programdata_address(&PROGRAM_ID),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: init_pool_accs.to_account_metas(None),
        data: InitPoolArgs {
            pool_type,
            first_close_time: close_time,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&deployer.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&deployer]).unwrap();
    svm.send_transaction(tx).expect("init_public_pool");

    let pool = pool_pda(pool_type, 1);

    // ---- buy from each buyer ----
    let mut buyers = Vec::with_capacity(buyer_quantities.len());
    let mut cumulative: u64 = 0;
    for &qty in buyer_quantities {
        // Airdrop covers 0.01 SOL × qty + ~1M lamports for rent + tx fee.
        let funding = qty * 10_000_000 + 5_000_000;
        let buyer = fresh_funded_buyer(&mut svm, funding);
        let buy_accs = BuyAccs {
            pool,
            ticket_batch: batch_pda(&pool, cumulative),
            buyer: buyer.pubkey(),
            system_program: SYSTEM_PROGRAM_ID,
        };
        let ix = Instruction {
            program_id: PROGRAM_ID,
            accounts: buy_accs.to_account_metas(None),
            data: BuyArgs {
                pool_type,
                round: 1,
                quantity: qty,
            }
            .data(),
        };
        let msg =
            Message::new_with_blockhash(&[ix], Some(&buyer.pubkey()), &svm.latest_blockhash());
        let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&buyer]).unwrap();
        svm.send_transaction(tx)
            .unwrap_or_else(|e| panic!("buy {} tickets failed: {:?}", qty, e));
        buyers.push(buyer);
        cumulative += qty;
    }

    // ---- fast-forward past close_time ----
    let mut clock = svm.get_sysvar::<Clock>();
    clock.unix_timestamp = TEST_CLOCK_UNIX + 8 * 86_400;
    svm.set_sysvar(&clock);

    // ---- commit_draw ----
    let randomness_pk = Pubkey::new_unique();
    // D-066: pre-mock a valid Switchboard randomness account so commit's
    // discriminator validation passes. Tests that need real seed_slot/reveal_slot
    // values for settle re-mock with the real values just before settle.
    mock_switchboard_randomness(&mut svm, randomness_pk, 0, 0, 0);
    let caller = fresh_funded_buyer(&mut svm, 100_000_000);
    let commit_accs = CommitAccs {
        pool,
        randomness_account: randomness_pk,
        caller: caller.pubkey(),
        system_program: SYSTEM_PROGRAM_ID,
    };
    let ix = Instruction {
        program_id: PROGRAM_ID,
        accounts: commit_accs.to_account_metas(None),
        data: CommitArgs {
            pool_type,
            round: 1,
        }
        .data(),
    };
    let msg = Message::new_with_blockhash(&[ix], Some(&caller.pubkey()), &svm.latest_blockhash());
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &[&caller]).unwrap();
    svm.send_transaction(tx).expect("commit_draw");

    // The commit_slot field is now in the pool. Read it back.
    let pool_acc = svm.get_account(&pool).expect("pool exists");
    let pool_state: raffle::PublicPool =
        anchor_lang::AccountDeserialize::try_deserialize(&mut pool_acc.data.as_slice()).unwrap();
    let commit_slot = pool_state.commit_slot;

    CommittedPoolSetup {
        svm,
        pool,
        treasury,
        randomness_pk,
        buyers,
        commit_slot,
    }
}
