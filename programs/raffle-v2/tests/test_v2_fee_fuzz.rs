//! Property-based fuzz: assert settle math is sound across the new 0-3000 bps
//! creator-fee range with the new 100 bps protocol fee.

use proptest::prelude::*;

const PROTOCOL_FEE_BPS: u64 = 100;
const BPS_DENOMINATOR: u64 = 10_000;
const VRF_COST_LAMPORTS: u64 = 2_000_000;

fn settle_split(pot: u64, creator_fee_bps: u64, vrf_paid: u64) -> (u64, u64, u64) {
    // Mirror of the on-chain settle math (see settle_draw_private.rs).
    let protocol_fee = pot.checked_mul(PROTOCOL_FEE_BPS).unwrap() / BPS_DENOMINATOR;
    let creator_fee = pot.checked_mul(creator_fee_bps).unwrap() / BPS_DENOMINATOR;
    let treasury_share = protocol_fee.saturating_sub(vrf_paid);
    let winner_share = pot
        .checked_sub(protocol_fee)
        .unwrap()
        .checked_sub(creator_fee)
        .unwrap();
    (winner_share, treasury_share, creator_fee)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn settle_math_balances_across_full_v2_range(
        pot in 10_000_000u64..1_000_000_000_000u64,   // 0.01 SOL to 1000 SOL
        creator_fee_bps in 0u64..=3000u64,            // full v2 range
        vrf_paid in 0u64..=VRF_COST_LAMPORTS,         // ≤ refund cap
    ) {
        let (winner, treasury, creator) = settle_split(pot, creator_fee_bps, vrf_paid);

        // Winner + creator + treasury + vrf_paid (if any) must equal the pot
        // exactly, less any rounding loss bounded above by 1 lamport per fee.
        let total_out = winner.checked_add(creator).unwrap()
            .checked_add(treasury).unwrap()
            .checked_add(vrf_paid).unwrap();
        prop_assert!(total_out <= pot, "total_out exceeds pot");
        prop_assert!(pot - total_out <= 2, "rounding loss > 2 lamports");

        // Treasury never negative; saturating_sub guards.
        prop_assert!(treasury <= pot);
    }

    #[test]
    fn creator_fee_at_max_does_not_underflow_winner(
        pot in 100_000u64..10_000_000_000u64,
    ) {
        let creator_fee_bps = 3000u64;
        let (winner, _treasury, creator) = settle_split(pot, creator_fee_bps, 0);

        // At 30% creator + 1% protocol, winner gets 69% — must be > 0.
        prop_assert!(winner > 0);
        prop_assert!(creator > 0);
    }
}
