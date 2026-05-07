# Solana Raffle Protocol — Build Spec

## Project overview

Build a fully on-chain raffle (parimutuel lottery) protocol on Solana. Users buy tickets in SOL; at scheduled close times, a verifiable random number selects one ticket as winner; the pot is paid out atomically minus a 0.5% protocol fee. The protocol runs four perpetual public pools at different cadences and supports permissionless creation of private pools with invite-code access control.

The entire system must be trustless: no admin can pause, drain, or manipulate any pool. The only privileged action is the multisig treasury claiming its accumulated 0.5% fees.

## Tech stack

- **Chain:** Solana (mainnet-beta target; develop on devnet)
- **Framework:** Anchor (latest stable, currently 0.30.x)
- **Language:** Rust for the program; TypeScript for tests and client SDK
- **Currency:** Native SOL only (no SPL tokens in v1)
- **Randomness:** Switchboard VRF (on-chain Switchboard On-Demand)
- **Treasury:** Squads multisig 2-of-3 (signers configured at deployment; treat as a regular pubkey from the program's perspective)
- **Testing:** Anchor's built-in test framework with `solana-program-test`; integration tests against local validator with mocked VRF

## Core concept: parimutuel structure

The prize is **not** fixed. It is the sum of all tickets sold during a round, minus fees. Every ticket has equal odds of winning (1/N where N is total tickets in the round). One winning ticket is selected; that ticket's owner receives the prize.

Ticket price is fixed per pool. Buyers may purchase unlimited tickets per wallet. More tickets = more chances to win, proportionally.

## Public pools

Four perpetual pools running in parallel, each automatically resetting after every draw.

| Pool type | Duration | Close day (first round, then every N days) |
|-----------|----------|---------------------------------------------|
| Weekly    | 7 days   | Sunday 20:00 UTC                            |
| Biweekly  | 14 days  | Wednesday 20:00 UTC                         |
| Triweekly | 21 days  | Friday 20:00 UTC                            |
| Monthly   | 28 days  | Saturday 20:00 UTC                          |

**Common parameters across all public pools:**
- Ticket price: **0.01 SOL** (10_000_000 lamports), uniform
- No purchase limit per wallet
- Always draw, even if pot is tiny — no minimum threshold, no rollovers
- Round number indexing is **per pool type** (Weekly #1, #2, #3...; Monthly has its own #1, #2, #3...)
- Draw close time is enforced by Solana clock sysvar
- After payout, the next round opens automatically with `close_time = previous_close_time + duration`

**Launch sequencing:** All four pools are initialized on Day 0 (a Monday). First closes land on Day 7 (Sunday weekly), Day 10 (Wednesday biweekly — adjust to nearest target weekday), Day 12 (Friday triweekly), Day 13 (Saturday monthly), and the cadences continue from there.

## Private pools

Permissionless creation. Any wallet can create a private pool with no identity verification.

**Creator-defined parameters at pool creation:**
- Ticket price (fixed for the round, in lamports)
- Duration (in seconds; sensible bounds e.g. min 1 hour, max 90 days — enforce in program)
- Creator fee (0–500 basis points, i.e. 0–5.00%, hard-capped at 5%)
- Access mode: `WhitelistMode` (code unlocks unlimited buys) or `OneCodePerTicket`
- Merkle root of the invite code set (32 bytes)

**Lifecycle:**
- Single round only — pool ends after one draw, does not auto-reopen
- Creator pays rent for pool PDA at creation
- Buyers redeem invite codes; redemption record stored in a separate PDA, rent paid by buyer

**Indexing:** Per creator. Each creator's first private pool is `pool_id = 0`, then `1`, `2`, etc.

## Payout split

| Pool type | Winner share | Protocol fee | Creator fee |
|-----------|--------------|--------------|-------------|
| Public    | 99.50%       | 0.50%        | —           |
| Private   | 99.50% − creator% | 0.50%   | 0–5.00% (creator-set) |

Payouts are atomic in the VRF callback transaction. No "claim" step required — winner receives SOL directly.

## Invite code system (Merkle pattern)

**Off-chain (creator side):**
1. Creator generates N random codes (any format, any length).
2. Each code is hashed with `keccak256` (or sha256 — pick one and document it).
3. Hashes are arranged into a Merkle tree.
4. The 32-byte Merkle root is submitted on-chain when the pool is created.

**On-chain storage:** Only the root. Storage cost is fixed regardless of code count (10 codes or 10 million — same cost).

**Redemption flow:**
1. Buyer submits: their raw code + a Merkle proof (array of sibling hashes).
2. Program hashes the code, verifies the proof reconstructs the stored root.
3. If valid, program records the redemption in a PDA (prevents reuse) and either:
   - **WhitelistMode:** marks the buyer's wallet as whitelisted; they can now buy unlimited tickets in this pool
   - **OneCodePerTicket:** mints exactly one ticket for this code; the code is burned

**Redemption PDA:** `seeds = [b"redeem", pool_pubkey, code_hash]`. Existence of this PDA = code already redeemed. Buyer pays rent.

## VRF integration

Use Switchboard On-Demand for randomness. The flow:

1. At or after `close_time`, anyone (permissionless) calls `request_draw(pool)`.
2. Program creates a VRF request, paying the SOL cost from the protocol fee accumulated in the pool.
3. Switchboard fulfills the request asynchronously.
4. The fulfillment callback (`fulfill_draw`) computes `winning_ticket_id = random_u64 % total_tickets_sold`, looks up the owner, and atomically transfers:
   - Winner share to winner
   - Protocol fee to treasury pubkey
   - Creator fee to creator (private pools only)
5. For public pools, the same instruction (or a follow-up `reopen` instruction) initializes the next round PDA.

**Edge case — zero tickets sold:** If a public pool has zero tickets at close, skip VRF, no payout, just open next round. If a private pool has zero tickets, allow the creator to reclaim their PDA rent and close the pool.

**Edge case — VRF callback fails or stalls:** After a generous timeout (e.g. 1 hour past close + VRF SLA), allow a permissionless `retry_draw` instruction. Funds remain locked in the pool PDA, never lost.

## Account structures (suggested — refine in implementation)

```rust
// Per-pool-type singleton tracking the current round number
#[account]
pub struct PoolTypeCounter {
    pub pool_type: u8,           // 0=weekly, 1=biweekly, 2=triweekly, 3=monthly
    pub current_round: u64,
    pub bump: u8,
}

// One per active public round
#[account]
pub struct PublicPool {
    pub pool_type: u8,
    pub round_number: u64,
    pub open_time: i64,
    pub close_time: i64,
    pub ticket_price: u64,       // lamports, always 10_000_000 for v1
    pub total_tickets: u64,
    pub total_pot: u64,          // lamports
    pub state: PoolState,        // Open, AwaitingVRF, Resolved
    pub winning_ticket: Option<u64>,
    pub winner: Option<Pubkey>,
    pub vrf_request: Option<Pubkey>,
    pub bump: u8,
}

// One per private pool
#[account]
pub struct PrivatePool {
    pub creator: Pubkey,
    pub pool_id: u64,
    pub open_time: i64,
    pub close_time: i64,
    pub ticket_price: u64,
    pub creator_fee_bps: u16,    // 0–500
    pub access_mode: AccessMode, // WhitelistMode or OneCodePerTicket
    pub merkle_root: [u8; 32],
    pub total_tickets: u64,
    pub total_pot: u64,
    pub state: PoolState,
    pub winning_ticket: Option<u64>,
    pub winner: Option<Pubkey>,
    pub vrf_request: Option<Pubkey>,
    pub bump: u8,
}

// Ticket batch — one per (buyer, pool) combination, accumulates as they buy
#[account]
pub struct TicketBatch {
    pub pool: Pubkey,
    pub owner: Pubkey,
    pub first_ticket_id: u64,
    pub last_ticket_id: u64,     // inclusive range
    pub bump: u8,
}

// Redemption marker (existence = code consumed)
#[account]
pub struct RedeemedCode {
    pub pool: Pubkey,
    pub code_hash: [u8; 32],
    pub redeemer: Pubkey,
    pub bump: u8,
}

// Whitelist marker for WhitelistMode private pools
#[account]
pub struct Whitelisted {
    pub pool: Pubkey,
    pub wallet: Pubkey,
    pub bump: u8,
}

// Global protocol config
#[account]
pub struct ProtocolConfig {
    pub treasury: Pubkey,        // Squads multisig pubkey
    pub protocol_fee_bps: u16,   // 50 (= 0.5%)
    pub max_creator_fee_bps: u16,// 500 (= 5%)
    pub vrf_oracle: Pubkey,      // Switchboard config
    pub bump: u8,
}
```

**Ticket lookup approach:** Tickets are issued as contiguous ID ranges per buyer. To find the winner of `winning_ticket_id`, iterate through `TicketBatch` accounts for the pool until you find the one whose range contains the ID. For very high ticket counts this is inefficient; if it becomes a problem, build an indexed structure off-chain and pass the relevant batch into the fulfill instruction (the program just verifies the range contains the winning ID).

## Instruction list

```
// One-time setup
initialize_protocol(treasury, vrf_oracle)
initialize_public_pool(pool_type, first_close_time)

// Public pool flow
buy_ticket_public(pool_type, round, quantity)
request_draw_public(pool_type, round)
fulfill_draw_public(pool_type, round, winning_batch_account) // VRF callback
reopen_public_pool(pool_type) // permissionless after fulfill

// Private pool flow
create_private_pool(price, duration, creator_fee_bps, access_mode, merkle_root)
redeem_invite_code(pool, code, merkle_proof)        // WhitelistMode or OneCodePerTicket
buy_ticket_private(pool, quantity)                   // requires Whitelisted PDA
request_draw_private(pool)
fulfill_draw_private(pool, winning_batch_account)
close_empty_private_pool(pool)                       // creator reclaims rent if 0 tickets

// Treasury
// (no instruction — protocol fee transferred directly to treasury pubkey at fulfill)
```

## State machine

```
Open ──[time >= close_time, request_draw called]──> AwaitingVRF
AwaitingVRF ──[VRF fulfilled, fulfill_draw runs]──> Resolved
Resolved ──[reopen_public_pool, public only]──> (new pool PDA in Open state)
```

## Security requirements

- Use `checked_*` arithmetic everywhere. No silent overflow.
- All PDAs derived with bumps stored in their accounts.
- VRF result must be cryptographically verified by Switchboard before use.
- No authority/admin keys with pool-mutation power. Treasury pubkey only receives funds, never authorizes anything.
- Reentrancy is not a Solana concern in the same way as EVM, but ensure state mutations precede external transfers within instructions.
- Time checks use `Clock::get()?.unix_timestamp`, not user-supplied timestamps.
- Merkle proof verification must use a constant-time comparison and a documented hash function.
- Test the "winning ticket lookup" path against malicious inputs: the caller could submit a `TicketBatch` that doesn't contain the winning ID. Program must reject.

## Repository structure

```
/programs/raffle/           Anchor program (Rust)
  /src/
    lib.rs                  Entry point + instruction routing
    state.rs                Account structs
    instructions/           One file per instruction
    errors.rs               Custom error enum
    merkle.rs               Merkle proof verification
    vrf.rs                  Switchboard integration helpers
/tests/                     TypeScript integration tests
  public_pool.test.ts
  private_pool.test.ts
  invite_codes.test.ts
  edge_cases.test.ts
/sdk/                       TypeScript client SDK
  /src/
    client.ts               High-level wrapper
    merkle.ts               Off-chain code generation + tree building
    pdas.ts                 PDA derivation helpers
/scripts/
  deploy.ts                 Devnet/mainnet deployment
  init_public_pools.ts      Day-0 launch script
Anchor.toml
Cargo.toml
package.json
README.md
```

## Build sequence (suggested order)

1. **Scaffold:** `anchor init raffle`, set up workspace, configure Anchor.toml for devnet.
2. **State + protocol init:** Define accounts, write `initialize_protocol` and `initialize_public_pool`. Test deployment to localnet.
3. **Public pool — buy ticket flow:** Implement `buy_ticket_public` with `TicketBatch` PDAs. Test with multiple buyers, verify pot accumulates and ticket IDs are sequential.
4. **VRF integration:** Wire up Switchboard On-Demand on devnet. Implement `request_draw_public` and `fulfill_draw_public`. Test the full draw cycle end-to-end.
5. **Reopen logic:** Implement `reopen_public_pool` and verify per-pool-type round counter increments correctly.
6. **Edge cases for public pools:** Zero-ticket round, VRF retry, simultaneous buyers in last block.
7. **Merkle module:** Implement and unit-test the Merkle proof verification in Rust. Implement matching tree construction in the TS SDK.
8. **Private pool creation:** `create_private_pool` with parameter validation (creator fee ≤ 500 bps, duration in bounds).
9. **Code redemption:** `redeem_invite_code` for both access modes. Test invalid proofs, replayed codes, wrong pool.
10. **Private buy + fulfill:** `buy_ticket_private` + `fulfill_draw_private` with three-way payout split.
11. **SDK + scripts:** Client SDK, deployment script, day-0 launch script that initializes all four public pools with correctly staggered close times.
12. **Audit prep:** Full test coverage report, fuzz tests on Merkle verification and ticket ID arithmetic, documentation pass.

## What is explicitly OUT of scope for v1

- USDC or any SPL token support (SOL only)
- Frontend (built separately)
- Rollover jackpots
- Wallet purchase limits
- Identity verification for private pool creators
- Squads multisig integration on the program side (treasury is just a Pubkey)
- Multi-winner draws (one winner per round, always)
- Refund mechanisms (parimutuel structure means there's nothing to refund)
- Governance, staking, or any token issued by the protocol

## Open items the developer should flag, not silently decide

- Exact hash function for Merkle codes (`keccak256` vs `sha256` — pick one, document, stick with it).
- Min/max bounds for private pool duration.
- VRF cost estimate per draw, used to verify the 0.5% fee covers it at low pot sizes.
- Whether `request_draw_*` is fully permissionless or rate-limited.
- Exact ticket-batch lookup mechanism if a pool sells very large numbers of tickets (>10k batches).

## Testing requirements

- 100% line coverage on instruction handlers and Merkle module.
- Integration tests covering: full happy path public pool, full happy path private pool both modes, every error case in `errors.rs`, the staggered launch script.
- Fuzz testing on Merkle proof verification (random valid + invalid proofs).
- Stress test: simulate a pool with 10,000 ticket purchases and verify draw resolution.

## Deliverable

A deployable Anchor program with full test suite, TypeScript SDK, and deployment scripts. Devnet deployment should be functional end-to-end before any mainnet consideration.
