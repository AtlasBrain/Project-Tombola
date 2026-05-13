//! Property-based fuzz suite for `merkle::verify_proof` (D-063, spec line 310).
//!
//! Four properties, each run over hundreds of randomly-shaped trees:
//!
//!   P1. Any leaf in a valid tree verifies against the tree's root with the
//!       proof produced by [`build_merkle_tree`].
//!   P2. A tampered leaf hash NEVER verifies against the unmodified root.
//!   P3. A tampered single proof step (one byte flipped) NEVER verifies.
//!   P4. A tampered root (one byte flipped) NEVER verifies.
//!
//! Plus a fifth bonus property:
//!
//!   P5. Verifying a leaf with another leaf's proof from the same tree NEVER
//!       passes (for trees with ≥ 4 distinct leaves — the bound where
//!       sorted-pair node hashing always disambiguates positions).

mod common;

use common::{build_merkle_tree, hash_leaf, proof_for};
use proptest::prelude::*;
use raffle_v2::merkle::verify_proof;

/// Generate `n` distinct leaf hashes by hashing the integers 0..n. Distinct
/// inputs guarantee distinct leaves (collision probability is 2^-256).
fn leaves(n: usize) -> Vec<[u8; 32]> {
    (0..n).map(|i| hash_leaf(&i.to_le_bytes())).collect()
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 256,
        ..ProptestConfig::default()
    })]

    /// P1: every leaf in a valid tree must verify against the tree root.
    #[test]
    fn p1_valid_tree_every_leaf_verifies(n in 1usize..=64) {
        let leaves = leaves(n);
        let (root, layers) = build_merkle_tree(leaves.clone());
        for (i, leaf) in leaves.iter().enumerate() {
            let proof = proof_for(&layers, i);
            prop_assert!(
                verify_proof(*leaf, &proof, root),
                "leaf {i} of {n} failed to verify in a freshly built tree"
            );
        }
    }

    /// P2: any single-bit tamper of a leaf must break verification.
    #[test]
    fn p2_tampered_leaf_never_verifies(n in 1usize..=32, leaf_seed in 0usize..1024, byte in 0usize..32, mask in 1u8..=255) {
        let leaf_idx = leaf_seed % n;
        let leaves = leaves(n);
        let (root, layers) = build_merkle_tree(leaves.clone());
        let proof = proof_for(&layers, leaf_idx);

        let mut tampered = leaves[leaf_idx];
        tampered[byte] ^= mask;
        // (mask >= 1 guarantees tampered != original; no extra assume needed.)

        prop_assert!(
            !verify_proof(tampered, &proof, root),
            "tampered leaf at index {leaf_idx} (byte {byte} ^ {mask:#x}) verified against an unrelated proof"
        );
    }

    /// P3: any single-bit tamper of one proof step must break verification.
    #[test]
    fn p3_tampered_proof_step_never_verifies(n in 2usize..=32, leaf_seed in 0usize..1024, step_seed in 0usize..1024, byte in 0usize..32, mask in 1u8..=255) {
        let leaf_idx = leaf_seed % n;
        let leaves = leaves(n);
        let (root, layers) = build_merkle_tree(leaves.clone());
        let mut proof = proof_for(&layers, leaf_idx);
        // Single-leaf trees and odd-leaf-out positions can produce empty proofs.
        prop_assume!(!proof.is_empty());
        let step_idx = step_seed % proof.len();

        proof[step_idx][byte] ^= mask;

        prop_assert!(
            !verify_proof(leaves[leaf_idx], &proof, root),
            "tampered proof step {step_idx} (byte {byte} ^ {mask:#x}) still verified"
        );
    }

    /// P4: any single-bit tamper of the root must break verification.
    #[test]
    fn p4_tampered_root_never_verifies(n in 1usize..=32, leaf_seed in 0usize..1024, byte in 0usize..32, mask in 1u8..=255) {
        let leaf_idx = leaf_seed % n;
        let leaves = leaves(n);
        let (root, layers) = build_merkle_tree(leaves.clone());
        let proof = proof_for(&layers, leaf_idx);

        let mut bad_root = root;
        bad_root[byte] ^= mask;

        prop_assert!(
            !verify_proof(leaves[leaf_idx], &proof, bad_root),
            "tampered root (byte {byte} ^ {mask:#x}) still verified"
        );
    }

    /// P5: in a tree of ≥ 4 distinct leaves, verifying leaf A using leaf B's
    /// proof never passes.
    #[test]
    fn p5_proof_swap_never_verifies(n in 4usize..=32, a_seed in 0usize..1024, b_seed in 0usize..1024) {
        let a = a_seed % n;
        let b = b_seed % n;
        prop_assume!(a != b);
        let leaves = leaves(n);
        let (root, layers) = build_merkle_tree(leaves.clone());
        let proof_b = proof_for(&layers, b);

        prop_assert!(
            !verify_proof(leaves[a], &proof_b, root),
            "leaf {a} verified using leaf {b}'s proof in an n={n} tree"
        );
    }
}

/// Smoke test: empty proof on a single-leaf tree verifies, and a tamper on it
/// doesn't. Lives outside the `proptest!` block because the search space is
/// trivially small and we want the result reported as a normal test, not a
/// proptest "passed N cases".
#[test]
fn single_leaf_tree_invariants() {
    let leaf = hash_leaf(b"singleton");
    let (root, _) = build_merkle_tree(vec![leaf]);
    assert_eq!(root, leaf);
    assert!(verify_proof(leaf, &[], root));
    let mut tampered = leaf;
    tampered[0] ^= 0xff;
    assert!(!verify_proof(tampered, &[], root));
}
