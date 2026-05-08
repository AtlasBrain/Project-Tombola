# Tombola — Solana Raffle Protocol

A trustless on-chain parimutuel raffle (lottery) protocol on Solana. Users buy
tickets in SOL; at scheduled close times, Switchboard On-Demand randomness
selects one ticket as winner; the pot is paid out atomically minus a 0.5%
protocol fee. Four perpetual public pools (Weekly, Biweekly, Triweekly,
Monthly) plus permissionless private pools with invite-code access control.

> **Status: feature-complete, audit-ready.** All 12 steps of the build
> sequence are done. The codebase is ready for external audit; mainnet
> launch is gated on audit results + treasury multisig rotation (D-009).

## Documents

- [PROTOCOL_SPEC.md](./PROTOCOL_SPEC.md) — functional spec (source of truth, never modify).
- [DESIGN_DECISIONS.md](./DESIGN_DECISIONS.md) — D-001 → D-065, every non-obvious implementation choice with WHY + alternatives rejected.
- [THREAT_MODEL.md](./THREAT_MODEL.md) — audit-facing matrix mapping every spec § Security item to its on-chain control + tests.
- [coverage/SUMMARY.md](./coverage/SUMMARY.md) — coverage report with per-handler test mapping (note the SBF instrumentation caveat).
- [SESSION_HANDOFF.md](./SESSION_HANDOFF.md) — resume entry point if picking up mid-stream.

## Layout

```
programs/raffle/                Anchor program (Rust)
  src/
    lib.rs                      Entry + instruction routing
    state.rs                    7 account structs
    instructions/               1 file per instruction (14 total)
    errors.rs                   Custom error enum (codes 6000+, append-only)
    constants.rs                Seed strings, fee bps, durations
    merkle.rs                   keccak256 + OZ-style proof verification
    vrf.rs                      Inlined Switchboard parser
  tests/                        Rust LiteSVM tests (17 binaries, 70 tests)
    test_merkle_fuzz.rs         proptest, 5 properties × 256 cases
    test_ticket_id_arithmetic_fuzz.rs   proptest, 7 properties × 512 cases
    test_10k_stress.rs          #[ignore]'d audit-prep stress test
sdk/src/                        @solana/kit-based TypeScript SDK
  generated/                    Codama output (regen via `yarn codegen`)
  client.ts                     RaffleClient facade
  merkle.ts, codes.ts, pdas.ts  Domain helpers
  switchboard.ts                web3.js boundary for Switchboard SDK
scripts/                        Deployment + day-0 launch
tests/                          Devnet smoke test (env-gated)
coverage/SUMMARY.md             cargo-llvm-cov report + caveats
THREAT_MODEL.md                 Audit-facing security matrix
Anchor.toml, Cargo.toml         Workspace configs
package.json, vitest.config.ts  Node tooling
rust-toolchain.toml             Pinned to Rust 1.89.0
```

## Toolchain (required)

- Rust (rustup; pinned to 1.89.0 via `rust-toolchain.toml`)
- Solana CLI (Agave) 3.1.x — `solana --version`
- Anchor CLI 1.0.2 — `cargo install --git https://github.com/coral-xyz/anchor avm` then `avm install 1.0.2 && avm use 1.0.2`
- Node 20+, Yarn (via `corepack enable yarn`)

Devnet wallet:

```bash
solana-keygen new --outfile ~/.config/solana/id.json
solana config set --url devnet
solana airdrop 2
```

## Build & test

```bash
# Build the program
NO_DNA=1 anchor build                  # → target/deploy/raffle.so + target/idl/raffle.json

# Rust tests (70 across 17 binaries; ~30s)
cargo test
cargo clippy --all-targets             # 0 warnings expected
cargo fmt --check

# TypeScript tests (36 vitest unit tests, <1s)
yarn install
yarn codegen                           # regenerate sdk/src/generated/ from IDL
yarn test:unit                         # vitest unit
yarn build:ts                          # tsc --noEmit
yarn lint                              # prettier check

# Audit-prep extras
cargo test --release --test test_10k_stress -- --ignored --nocapture
cargo install cargo-llvm-cov --locked  # one-time
cargo llvm-cov --html --output-dir coverage --ignore-filename-regex '/(tests|target)/'
```

## Deploy to devnet

```bash
# 1. Upload the binary
anchor deploy --provider.cluster devnet

# 2. Initialize ProtocolConfig (required env: RAFFLE_TREASURY, RAFFLE_VRF_ORACLE)
RAFFLE_TREASURY=<base58>          \
RAFFLE_VRF_ORACLE=<base58>        \
yarn deploy:devnet

# 3. Open all four public pools with staggered close times
yarn init:devnet                       # uses next Monday 00:00 UTC as Day-0 anchor
# or:
yarn init:devnet --day0 2026-05-11     # explicit Monday anchor

# 4. (Optional) Smoke-test against a real Switchboard reveal
RAFFLE_KEYPAIR=~/.config/solana/id.json   \
RAFFLE_TEST_POOL_TYPE=0                   \
RAFFLE_TEST_ROUND=1                       \
RAFFLE_DEVNET_SMOKE=1                     \
yarn test:smoke
```

The program ID is committed at `target/deploy/raffle-keypair.json`; rotate via
`solana program set-upgrade-authority` to a multisig **before mainnet**
(D-009).

## SDK quickstart

```ts
import {
  RaffleClient,
  PoolType,
  generateInviteCode,
  buildCodeTree,
} from "tombola/sdk";
import { createSolanaRpc, devnet } from "@solana/kit";

const rpc = createSolanaRpc(devnet("https://api.devnet.solana.com"));
const client = new RaffleClient({ rpc });

// Read the current weekly pool
const pool = await client.getPublicPool(PoolType.Weekly, 1n);
console.log({
  state: pool.state,           // 0 Open / 1 AwaitingVrf / 2 Resolved
  totalTickets: pool.totalTickets,
  totalPot: pool.totalPot,
  closeTime: pool.closeTime,
});

// Buy tickets
const buy = await client.buyTicketPublic({
  buyer: mySigner,
  poolType: PoolType.Weekly,
  round: 1n,
  quantity: 5n,
});
// buy.instruction → drop into a Kit transaction message and send.

// Create a private pool with invite codes
const codes = Array.from({ length: 50 }, () => generateInviteCode());
const tree = buildCodeTree(codes);
const createIx = await client.createPrivatePool({
  creator: mySigner,
  poolId: 1n,
  ticketPrice: 10_000_000n,
  duration: 86_400n,                   // 1 day
  creatorFeeBps: 200,                  // 2%
  accessMode: { __kind: "WhitelistMode" },
  merkleRoot: tree.root,
});
// Distribute `codes[i]` + `tree.proofs[codes[i]]` to your N invitees.
```

See `sdk/src/index.ts` for the full public surface.

## Spec compliance

12-step build sequence (PROTOCOL_SPEC.md § Build sequence) — all complete:

| step | what |
|---|---|
| 1 | Anchor v1 scaffold |
| 2 | State + protocol init |
| 3 | `buy_ticket_public` + `TicketBatch` |
| 4 | VRF commit/settle/retry (Switchboard On-Demand) |
| 5 | `reopen_public_pool` |
| 6 | Public-pool E2E lifecycle |
| 7 | Merkle proof verification |
| 8 | `create_private_pool` |
| 9 | `redeem_invite_code` (whitelist + one-ticket) |
| 10 | Private buy + draw + close (3-way payout) |
| 11 | TS SDK + deploy scripts + devnet smoke |
| 12 | Audit prep — fuzz + stress + coverage + threat model |

## Pre-mainnet checklist

1. ⏳ External audit (Halborn / Neodyme / OtterSec, ~4–6 week engagement).
2. ⏳ Run `yarn test:smoke` against devnet at least once (validates D-035 byte-offset against real Switchboard).
3. ⏳ Rotate program upgrade authority to a 2-of-3 Squads multisig (D-009).
4. ⏳ `RAFFLE_TREASURY` set to that multisig before calling `initialize_protocol` on mainnet.
5. ⏳ Frontend built (out of scope for this repo; see [PROTOCOL_SPEC.md § "What is explicitly OUT of scope for v1"](./PROTOCOL_SPEC.md)).

## License

ISC (matches Anchor scaffold default; revisit before mainnet).
