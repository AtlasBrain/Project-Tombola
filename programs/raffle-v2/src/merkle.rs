//! Merkle proof verification for invite codes.
//!
//! Scheme (DESIGN_DECISIONS D-046, D-047):
//!   - hash function: `keccak256` (Solana sycall via `solana_program::keccak`)
//!   - leaves: `hash_leaf(code) = keccak256(keccak256(code))`. Double-hashing
//!     domain-separates leaf hashes (always `keccak(32 bytes)`) from node
//!     hashes (always `keccak(64 bytes)`), preventing second-preimage forgery.
//!   - nodes: `node(L, R) = keccak256(min(L, R) || max(L, R))`. Sorted-pair
//!     concat — proof doesn't need to encode left/right direction.
//!   - root match uses `constant_time_eq` (D-048). Spec § Security line 238.
//!
//! The TypeScript SDK in step 11 must mirror this scheme exactly.

use solana_keccak_hasher as keccak;

/// Hash a raw invite code into its Merkle leaf representation.
pub fn hash_leaf(code: &[u8]) -> [u8; 32] {
    let inner = keccak::hashv(&[code]).to_bytes();
    keccak::hashv(&[&inner]).to_bytes()
}

/// Verify that `leaf` is part of the Merkle tree with the given `root`,
/// using `proof` as the sequence of sibling hashes from leaf upward to root.
pub fn verify_proof(leaf: [u8; 32], proof: &[[u8; 32]], root: [u8; 32]) -> bool {
    let mut current = leaf;
    for sibling in proof {
        current = if current <= *sibling {
            keccak::hashv(&[&current, sibling]).to_bytes()
        } else {
            keccak::hashv(&[sibling, &current]).to_bytes()
        };
    }
    constant_time_eq(&current, &root)
}

/// Constant-time 32-byte comparison. ORs all per-byte XOR diffs into one
/// accumulator — no early return on first mismatch (D-048).
pub fn constant_time_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff: u8 = 0;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use solana_keccak_hasher as keccak;

    /// Test helper: build a Merkle tree's root from an in-order list of leaf
    /// hashes using the same sorted-pair node hashing as `verify_proof`.
    /// Returns (root, layers) where layers[0] is the leaves and layers.last()
    /// is the singleton root layer.
    fn build_tree(leaves: Vec<[u8; 32]>) -> ([u8; 32], Vec<Vec<[u8; 32]>>) {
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
                    // Odd leaf out: promote unchanged (standard practice
                    // for non-power-of-two trees).
                    next.push(chunk[0]);
                }
            }
            layers.push(next);
        }
        let root = layers.last().unwrap()[0];
        (root, layers)
    }

    /// Test helper: produce a Merkle proof for the leaf at `index` from the
    /// layered tree returned by `build_tree`.
    fn proof_for(layers: &[Vec<[u8; 32]>], mut index: usize) -> Vec<[u8; 32]> {
        let mut proof = Vec::new();
        for layer in &layers[..layers.len() - 1] {
            let sibling_idx = index ^ 1;
            if sibling_idx < layer.len() {
                proof.push(layer[sibling_idx]);
            }
            // odd leaf out: no sibling, no proof step
            index /= 2;
        }
        proof
    }

    #[test]
    fn hash_leaf_double_hashes_input() {
        let code = b"hello-world";
        let inner = keccak::hashv(&[code]).to_bytes();
        let expected = keccak::hashv(&[&inner]).to_bytes();
        assert_eq!(hash_leaf(code), expected);
    }

    #[test]
    fn single_leaf_tree_verifies_with_empty_proof() {
        let leaf = hash_leaf(b"only-code");
        let (root, _) = build_tree(vec![leaf]);
        assert_eq!(root, leaf, "single-leaf tree's root equals the leaf hash");
        assert!(verify_proof(leaf, &[], root));
    }

    #[test]
    fn two_leaf_tree_each_leaf_verifies() {
        let a = hash_leaf(b"alpha");
        let b = hash_leaf(b"beta");
        let (root, layers) = build_tree(vec![a, b]);

        let proof_a = proof_for(&layers, 0);
        let proof_b = proof_for(&layers, 1);

        assert!(verify_proof(a, &proof_a, root), "leaf A verifies");
        assert!(verify_proof(b, &proof_b, root), "leaf B verifies");
    }

    #[test]
    fn four_leaf_tree_each_leaf_verifies() {
        let leaves: Vec<[u8; 32]> = (0..4)
            .map(|i| hash_leaf(format!("code-{}", i).as_bytes()))
            .collect();
        let (root, layers) = build_tree(leaves.clone());

        for (i, leaf) in leaves.iter().enumerate() {
            let proof = proof_for(&layers, i);
            assert!(
                verify_proof(*leaf, &proof, root),
                "leaf {} must verify against root",
                i
            );
        }
    }

    #[test]
    fn seven_leaf_tree_unbalanced_verifies() {
        // 7 leaves → tree with one promoted leaf at the odd level. Tests the
        // odd-leaf-out branch of `build_tree`.
        let leaves: Vec<[u8; 32]> = (0..7)
            .map(|i| hash_leaf(format!("c{}", i).as_bytes()))
            .collect();
        let (root, layers) = build_tree(leaves.clone());
        for (i, leaf) in leaves.iter().enumerate() {
            let proof = proof_for(&layers, i);
            assert!(
                verify_proof(*leaf, &proof, root),
                "leaf {} of 7 must verify",
                i
            );
        }
    }

    #[test]
    fn tampered_leaf_fails_verification() {
        let real = hash_leaf(b"real-code");
        let other = hash_leaf(b"other-code");
        let (root, layers) = build_tree(vec![real, other]);
        let proof_real = proof_for(&layers, 0);

        let fake = hash_leaf(b"fake-code");
        assert!(
            !verify_proof(fake, &proof_real, root),
            "swapping leaf must fail"
        );
    }

    #[test]
    fn tampered_proof_sibling_fails_verification() {
        let a = hash_leaf(b"alpha");
        let b = hash_leaf(b"beta");
        let c = hash_leaf(b"gamma");
        let d = hash_leaf(b"delta");
        let (root, layers) = build_tree(vec![a, b, c, d]);

        let mut proof_a = proof_for(&layers, 0);
        // Flip one byte in the first sibling of A's proof.
        proof_a[0][0] ^= 0xFF;
        assert!(
            !verify_proof(a, &proof_a, root),
            "flipping a sibling byte must fail"
        );
    }

    #[test]
    fn tampered_root_fails_verification() {
        let a = hash_leaf(b"alpha");
        let b = hash_leaf(b"beta");
        let (real_root, layers) = build_tree(vec![a, b]);
        let proof_a = proof_for(&layers, 0);

        let mut fake_root = real_root;
        fake_root[31] ^= 1;
        assert!(
            !verify_proof(a, &proof_a, fake_root),
            "wrong root must fail"
        );
    }

    #[test]
    fn constant_time_eq_returns_true_for_equal_arrays() {
        let a = [0xABu8; 32];
        let b = [0xABu8; 32];
        assert!(constant_time_eq(&a, &b));
    }

    #[test]
    fn constant_time_eq_returns_false_for_diff_at_any_position() {
        let base = [0xABu8; 32];
        for i in 0..32 {
            let mut other = base;
            other[i] ^= 0x01;
            assert!(
                !constant_time_eq(&base, &other),
                "byte {} differs but ct_eq returned true",
                i
            );
        }
    }
}
