//! Property-based fuzz suite for the checked-arithmetic on the ticket / pot /
//! payout hot paths (D-063, spec line 232 + 310).
//!
//! These tests mirror the inline arithmetic in:
//!   - `buy_ticket_public.rs:56-89`
//!   - `buy_ticket_private.rs:62-89`
//!   - `redeem_invite_code.rs:151-180`
//!   - `settle_draw_public.rs:107-118`
//!   - `settle_draw_private.rs:97-115`
//!
//! Drift detection (mirror diverges from handler) is the LiteSVM integration
//! tests' job. This file exclusively validates that the *expressions
//! themselves* never panic or violate invariants across the full u64 input
//! space — including pathological inputs the integration tests don't reach
//! (near-`u64::MAX`, zero pots, max creator fees).

use proptest::prelude::*;

const TICKET_PRICE_LAMPORTS: u64 = 10_000_000;
const BPS_DENOMINATOR: u64 = 10_000;
const PROTOCOL_FEE_BPS: u64 = 50;
const MAX_CREATOR_FEE_BPS: u64 = 500;

/// Mirror of the batch-range arithmetic in `buy_ticket_*` handlers
/// (including the `require!(quantity > 0, ZeroQuantity)` guard at the top
/// of those handlers — buy_ticket_public.rs:44, buy_ticket_private.rs:45).
/// Returns `Some((first, last))` if `qty >= 1` and `first + qty` doesn't
/// overflow `u64`; `None` otherwise.
fn batch_range(first: u64, qty: u64) -> Option<(u64, u64)> {
    if qty == 0 {
        return None; // matches require!(quantity > 0)
    }
    let last = first.checked_add(qty).and_then(|sum| sum.checked_sub(1))?;
    Some((first, last))
}

/// Mirror of the cost arithmetic in `buy_ticket_*`: `qty * ticket_price`.
fn ticket_cost(qty: u64, ticket_price: u64) -> Option<u64> {
    qty.checked_mul(ticket_price)
}

/// Mirror of the public-pool payout split (settle_draw_public:107-118).
/// Returns `Some((winner, treasury))` or `None` if any checked op fails.
/// Treasury here is `protocol_fee - vrf_paid`, with `vrf_paid` capped at
/// `protocol_fee` (D-036). Winner is `pot - protocol_fee`.
fn public_split(pot: u64, vrf_paid: u64) -> Option<(u64, u64)> {
    let protocol_fee = pot
        .checked_mul(PROTOCOL_FEE_BPS)?
        .checked_div(BPS_DENOMINATOR)?;
    let winner = pot.checked_sub(protocol_fee)?;
    let capped_vrf = vrf_paid.min(protocol_fee);
    let treasury = protocol_fee.checked_sub(capped_vrf)?;
    Some((winner, treasury))
}

/// Mirror of the private-pool three-way split (settle_draw_private:97-118).
fn private_split(pot: u64, creator_fee_bps: u64, vrf_paid: u64) -> Option<(u64, u64, u64)> {
    let protocol_fee = pot
        .checked_mul(PROTOCOL_FEE_BPS)?
        .checked_div(BPS_DENOMINATOR)?;
    let creator_fee = pot
        .checked_mul(creator_fee_bps)?
        .checked_div(BPS_DENOMINATOR)?;
    let winner = pot.checked_sub(protocol_fee)?.checked_sub(creator_fee)?;
    let capped_vrf = vrf_paid.min(protocol_fee);
    let treasury = protocol_fee.checked_sub(capped_vrf)?;
    Some((winner, treasury, creator_fee))
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 512,
        ..ProptestConfig::default()
    })]

    /// `batch_range` succeeds iff `qty >= 1` and `first + qty` does not overflow.
    /// On success, `last - first + 1 == qty`, `last >= first`, and the range is closed.
    #[test]
    fn p1_batch_range_invariants(first in 0u64..=u64::MAX, qty in 0u64..=u64::MAX) {
        match batch_range(first, qty) {
            Some((f, l)) => {
                prop_assert_eq!(f, first);
                prop_assert!(l >= f);
                prop_assert_eq!(l - f + 1, qty);
                prop_assert!(qty >= 1);
            }
            None => {
                // Two failure modes are valid:
                //   (a) qty == 0  → checked_sub(1) on first+0 underflows
                //   (b) first + qty overflows u64
                let overflow = first.checked_add(qty).is_none();
                prop_assert!(qty == 0 || overflow);
            }
        }
    }

    /// `ticket_cost` succeeds iff `qty * ticket_price <= u64::MAX`. Test against the
    /// realistic spec price (10_000_000 lamports = 0.01 SOL) and arbitrary prices.
    #[test]
    fn p2_ticket_cost_overflow_at_boundary(qty in 0u64..=u64::MAX, ticket_price in 1u64..=u64::MAX) {
        match ticket_cost(qty, ticket_price) {
            Some(cost) => {
                // Inverse holds when divisor is non-zero.
                prop_assert_eq!(cost / ticket_price, qty);
            }
            None => prop_assert!(qty.checked_mul(ticket_price).is_none()),
        }
    }

    /// At the spec ticket price (10_000_000 lamports), the maximum non-overflowing
    /// quantity is `u64::MAX / TICKET_PRICE_LAMPORTS`. Past that, we expect None.
    #[test]
    fn p3_ticket_cost_spec_price_boundary(qty in 0u64..=u64::MAX) {
        let max_safe = u64::MAX / TICKET_PRICE_LAMPORTS;
        let cost = ticket_cost(qty, TICKET_PRICE_LAMPORTS);
        if qty <= max_safe {
            prop_assert!(cost.is_some());
            prop_assert_eq!(cost.unwrap(), qty * TICKET_PRICE_LAMPORTS);
        } else {
            prop_assert!(cost.is_none());
        }
    }

    /// Public-pool split: `winner + protocol_fee == pot` (the protocol-fee identity).
    /// Treasury is `protocol_fee - min(vrf_paid, protocol_fee)`, never negative.
    /// Bounded by u64::MAX / PROTOCOL_FEE_BPS so `pot * 50` doesn't overflow.
    #[test]
    fn p4_public_split_conserves_pot(pot in 0u64..=(u64::MAX / PROTOCOL_FEE_BPS), vrf_paid in 0u64..=u64::MAX) {
        let split = public_split(pot, vrf_paid);
        prop_assert!(split.is_some());
        let (winner, treasury) = split.unwrap();
        let protocol_fee = pot * PROTOCOL_FEE_BPS / BPS_DENOMINATOR;
        prop_assert_eq!(winner + protocol_fee, pot);
        prop_assert!(treasury <= protocol_fee);
    }

    /// Private-pool three-way split: `winner + protocol_fee + creator_fee == pot`.
    /// Bounded by u64::MAX / MAX_CREATOR_FEE_BPS so `pot * 500` doesn't overflow.
    /// (~3.7 × 10^16 lamports = ~3.7 × 10^7 SOL — far above any realistic raffle pot.)
    #[test]
    fn p5_private_split_conserves_pot(
        pot in 0u64..=(u64::MAX / MAX_CREATOR_FEE_BPS),
        creator_fee_bps in 0u64..=MAX_CREATOR_FEE_BPS,
        vrf_paid in 0u64..=u64::MAX,
    ) {
        let split = private_split(pot, creator_fee_bps, vrf_paid);
        prop_assert!(split.is_some(), "private_split returned None for pot={pot}, bps={creator_fee_bps}");
        let (winner, treasury, creator_fee) = split.unwrap();
        let protocol_fee = pot * PROTOCOL_FEE_BPS / BPS_DENOMINATOR;
        prop_assert_eq!(winner + protocol_fee + creator_fee, pot);
        prop_assert!(treasury <= protocol_fee);
        prop_assert!(creator_fee <= pot);
        prop_assert!(creator_fee <= pot * MAX_CREATOR_FEE_BPS / BPS_DENOMINATOR + 1);
    }

    /// Three-way split monotonicity: increasing `creator_fee_bps` cannot
    /// increase `winner` or `treasury`.
    #[test]
    fn p6_creator_fee_bps_monotone(
        pot in 1u64..=(u64::MAX / MAX_CREATOR_FEE_BPS),
        bps_low in 0u64..=MAX_CREATOR_FEE_BPS,
        bps_high in 0u64..=MAX_CREATOR_FEE_BPS,
        vrf_paid in 0u64..=u64::MAX,
    ) {
        prop_assume!(bps_low < bps_high);
        let lo = private_split(pot, bps_low, vrf_paid).unwrap();
        let hi = private_split(pot, bps_high, vrf_paid).unwrap();
        prop_assert!(lo.0 >= hi.0);
        prop_assert_eq!(lo.1, hi.1);
        prop_assert!(lo.2 <= hi.2);
    }

    /// Empty pot ⇒ all three components are zero (degenerate but valid).
    #[test]
    fn p7_zero_pot_zero_split(creator_fee_bps in 0u64..=MAX_CREATOR_FEE_BPS, vrf_paid in 0u64..=u64::MAX) {
        let (winner, treasury, creator_fee) = private_split(0, creator_fee_bps, vrf_paid).unwrap();
        prop_assert_eq!(winner, 0);
        prop_assert_eq!(treasury, 0);
        prop_assert_eq!(creator_fee, 0);
    }

    /// D-073 retry-cycle invariant: across any sequence of N commit→retry→commit
    /// cycles on the same pot, the running `vrf_paid` accumulator (a) never
    /// exceeds `protocol_fee`, (b) is monotone non-decreasing, and (c) at
    /// settle satisfies `vrf_paid + treasury_share == protocol_fee` exactly
    /// (where treasury_share is what settle_draw_public computes).
    ///
    /// Mirrors `commit_draw_public::handler` lines 67-103 + `retry_draw_public`
    /// preservation semantics + `settle_draw_public`'s treasury_share derivation.
    /// `VRF_COST_LAMPORTS` is reflected as 2_000_000 here (programs/raffle/src/constants.rs).
    #[test]
    fn p8_retry_cycle_vrf_paid_invariant(
        pot in 1u64..=(u64::MAX / PROTOCOL_FEE_BPS),
        num_cycles in 1usize..=20usize,
    ) {
        const VRF_COST_LAMPORTS: u64 = 2_000_000;
        let protocol_fee = pot * PROTOCOL_FEE_BPS / BPS_DENOMINATOR;
        let mut vrf_paid: u64 = 0;
        let mut prev_vrf_paid: u64 = 0;

        for _cycle in 0..num_cycles {
            // Mirror of commit_draw_public:75-76 + 100-103.
            let remaining_fee = protocol_fee.saturating_sub(vrf_paid);
            let refund = remaining_fee.min(VRF_COST_LAMPORTS);
            vrf_paid = vrf_paid.checked_add(refund).expect("checked_add");

            // Invariants per cycle:
            prop_assert!(vrf_paid <= protocol_fee, "vrf_paid never exceeds protocol_fee");
            prop_assert!(vrf_paid >= prev_vrf_paid, "monotone non-decreasing");
            prop_assert!(refund <= VRF_COST_LAMPORTS, "per-cycle refund capped");

            prev_vrf_paid = vrf_paid;
        }

        // Settle invariants (settle_draw_public:106-114). vrf_paid persists
        // across retries (retry_draw_public deliberately does NOT clear it).
        let treasury_share = protocol_fee
            .checked_sub(vrf_paid)
            .expect("vrf_paid <= protocol_fee by construction");
        prop_assert_eq!(
            vrf_paid.checked_add(treasury_share).unwrap(),
            protocol_fee,
            "core invariant: vrf_paid + treasury_share == protocol_fee"
        );

        let winner_share = pot.checked_sub(protocol_fee).expect("pot >= protocol_fee");
        prop_assert_eq!(
            winner_share.checked_add(treasury_share).unwrap().checked_add(vrf_paid).unwrap(),
            pot,
            "conservation of lamports: winner + treasury + vrf_paid == pot"
        );
    }

    /// D-073 private-pool variant: same retry-cycle invariant + creator_fee
    /// is independent of vrf_paid and accounted separately.
    #[test]
    fn p9_retry_cycle_private_invariant(
        pot in 1u64..=(u64::MAX / (PROTOCOL_FEE_BPS + MAX_CREATOR_FEE_BPS)),
        creator_fee_bps in 0u64..=MAX_CREATOR_FEE_BPS,
        num_cycles in 1usize..=20usize,
    ) {
        const VRF_COST_LAMPORTS: u64 = 2_000_000;
        let protocol_fee = pot * PROTOCOL_FEE_BPS / BPS_DENOMINATOR;
        let creator_fee = pot * creator_fee_bps / BPS_DENOMINATOR;
        let mut vrf_paid: u64 = 0;

        for _ in 0..num_cycles {
            let remaining_fee = protocol_fee.saturating_sub(vrf_paid);
            let refund = remaining_fee.min(VRF_COST_LAMPORTS);
            vrf_paid = vrf_paid.checked_add(refund).unwrap();
            prop_assert!(vrf_paid <= protocol_fee);
        }

        let treasury_share = protocol_fee.checked_sub(vrf_paid).unwrap();
        let winner_share = pot
            .checked_sub(protocol_fee).unwrap()
            .checked_sub(creator_fee).unwrap();

        prop_assert_eq!(
            winner_share
                .checked_add(treasury_share).unwrap()
                .checked_add(creator_fee).unwrap()
                .checked_add(vrf_paid).unwrap(),
            pot,
            "conservation: winner + treasury + creator_fee + vrf_paid == pot"
        );
    }
}

#[test]
fn batch_range_zero_qty_rejects() {
    assert!(batch_range(0, 0).is_none());
    assert!(batch_range(123, 0).is_none());
}

#[test]
fn batch_range_one_qty_collapses_to_single_id() {
    let (f, l) = batch_range(42, 1).unwrap();
    assert_eq!(f, 42);
    assert_eq!(l, 42);
}

#[test]
fn batch_range_overflow_rejects() {
    assert!(batch_range(u64::MAX, 1).is_none());
    assert!(batch_range(u64::MAX - 1, 2).is_none());
    assert!(batch_range(u64::MAX / 2, u64::MAX / 2 + 2).is_none());
}
