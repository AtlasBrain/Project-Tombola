// Operator-side draw cycle for the four public pools on devnet.
//
// Each tick scans every public pool (or the subset selected via --pool-types)
// and drives any one that's eligible through the next state transition:
//
//   Open   ─ now ≥ close_time, total_tickets > 0  ─→ COMMIT
//                (Switchboard.commitIx + raffle.commit_draw_public, same tx)
//   Open   ─ now ≥ close_time, total_tickets == 0 ─→ COMMIT (zero-ticket fast-path)
//                (raffle.commit_draw_public alone; on-chain handler skips VRF
//                 and jumps to Resolved with winner = None — see
//                 commit_draw_public.rs lines 51–60)
//   AwaitingVrf ─ reveal landed                  ─→ SETTLE
//                (Switchboard.revealIx + raffle.settle_draw_public, same tx —
//                 the on-chain settle requires `clock_slot == reveal_slot`,
//                 see vrf.rs:read_revealed_value)
//   AwaitingVrf ─ now > close_time + 3600 (and no reveal) ─→ RETRY
//                (raffle.retry_draw_public; resets pool to Open. RETRY_TIMEOUT_SECS
//                 is constants.rs:59)
//   Resolved ─ always                            ─→ REOPEN
//                (raffle.reopen_public_pool; advances the round counter)
//
// Each transition is its own atomic tx; nothing here drives more than one
// state edge per pool per tick. The next tick re-reads on-chain state and
// continues from wherever we are. Per-pool errors are logged and skipped —
// the daemon never aborts because one pool's RPC blipped.
//
// Run mode: daemon by default (--interval ms, default 10_000); --once does one
// sweep and exits. Cluster is locked to devnet; the Switchboard On-Demand
// devnet queue is hardcoded by the bundled @switchboard-xyz/on-demand SDK.
// For mainnet, fork this script and swap to ON_DEMAND_MAINNET_QUEUE; mainnet
// requires a Squads-signed flow that's outside this devnet operator surface.
//
// Restart-tolerance: the script keeps an in-memory cache of Randomness
// instances per pool. On a fresh start with a pool already in AwaitingVrf,
// it reconstructs Randomness from `pool.vrfRequest` (the on-chain pubkey) so
// commit progress survives a script kill — no on-disk state needed.
//
// Usage:
//   yarn draw:devnet                       # daemon, 10s tick
//   yarn draw:devnet -- --interval 30000   # 30s tick (yarn → tsx arg passthrough)
//   yarn draw:devnet -- --once             # one sweep, exit (cron-friendly)
//   yarn draw:devnet -- --pool-types 0,1   # only Weekly + Biweekly
//   tsx scripts/run_draw_devnet.ts devnet  # raw invocation
//
// Env (required):
//   RAFFLE_KEYPAIR    path to operator keypair JSON. Pays tx fees + receives the
//                     commit-time refund (capped at VRF_COST_LAMPORTS).
//
// Env (optional):
//   RAFFLE_RPC_URL    override the default devnet RPC

import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { resolve } from "node:path";

import {
  appendTransactionMessageInstructions,
  assertIsTransactionWithBlockhashLifetime,
  address,
  createKeyPairSignerFromBytes,
  createSolanaRpcSubscriptions,
  createTransactionMessage,
  getSignatureFromTransaction,
  pipe,
  sendAndConfirmTransactionFactory,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  type Address,
  type Instruction,
  type KeyPairSigner,
} from "@solana/kit";
import {
  Connection,
  Keypair,
  PublicKey,
  Transaction,
  sendAndConfirmTransaction,
  type TransactionInstruction,
} from "@solana/web3.js";
import {
  Randomness,
  Queue,
  getDefaultDevnetQueue,
  AnchorUtils,
} from "@switchboard-xyz/on-demand";

import {
  PoolType,
  type PoolTypeValue,
  RaffleClient,
} from "../sdk/src/index.js";
import {
  publicKeyToAddress,
  web3InstructionToKit,
} from "../sdk/src/switchboard.js";
import { makeRpc, parseCluster, rpcUrlFor } from "./_helpers.js";

// ---------------------------------------------------------------------------
// CLI parsing
// ---------------------------------------------------------------------------

const cluster = parseCluster(process.argv[2]);
if (cluster !== "devnet") {
  throw new Error(
    `run_draw_devnet only supports cluster=devnet, got ${cluster}. ` +
      `Mainnet rotation is a separate script (Squads-signed).`,
  );
}

const intervalMs = Number(pickArg("--interval", process.argv) ?? 10_000);
if (!Number.isFinite(intervalMs) || intervalMs < 500) {
  throw new Error(`--interval must be >= 500 ms, got ${intervalMs}`);
}
const onceMode = process.argv.includes("--once");

const POOL_TYPE_FILTER: ReadonlySet<PoolTypeValue> | null = (() => {
  const arg = pickArg("--pool-types", process.argv);
  if (!arg) return null;
  const set = new Set<PoolTypeValue>();
  for (const tok of arg.split(",")) {
    const n = Number(tok.trim());
    if (!Number.isInteger(n) || n < 0 || n > 3) {
      throw new Error(`--pool-types token must be 0..3, got '${tok}'`);
    }
    set.add(n as PoolTypeValue);
  }
  if (set.size === 0) {
    throw new Error(`--pool-types must contain at least one entry`);
  }
  return set;
})();

// ---------------------------------------------------------------------------
// Operator keypair (loaded as both kit signer and web3.js Keypair so the same
// keypair signs both Kit-built and web3.js-built (Switchboard) instructions)
// ---------------------------------------------------------------------------

const kpPath =
  process.env.RAFFLE_KEYPAIR ??
  resolve(homedir(), ".config", "solana", "id.json");
const kpBytes = Uint8Array.from(
  JSON.parse(readFileSync(kpPath, "utf-8")) as number[],
);
if (kpBytes.length !== 64) {
  throw new Error(
    `RAFFLE_KEYPAIR at ${kpPath} is not a 64-byte secret key (got ${kpBytes.length})`,
  );
}
const operatorKp = Keypair.fromSecretKey(kpBytes);
const operatorSigner: KeyPairSigner =
  await createKeyPairSignerFromBytes(kpBytes);

// ---------------------------------------------------------------------------
// RPC + Switchboard wiring
// ---------------------------------------------------------------------------

const rpcUrl = rpcUrlFor(cluster);
const wsUrl = rpcUrl.replace(/^http/, "ws");
const rpc = makeRpc(cluster);
const rpcSubscriptions = createSolanaRpcSubscriptions(wsUrl);
const connection = new Connection(rpcUrl, "confirmed");

const sendAndConfirmKit = sendAndConfirmTransactionFactory({
  // Cluster-typed RPC is the same shape but TS loses the brand through `makeRpc`.
  rpc: rpc as unknown as Parameters<
    typeof sendAndConfirmTransactionFactory
  >[0]["rpc"],
  rpcSubscriptions: rpcSubscriptions as unknown as Parameters<
    typeof sendAndConfirmTransactionFactory
  >[0]["rpcSubscriptions"],
});

const client = new RaffleClient({ rpc });
const treasuryAddr = (await client.getProtocolConfig()).treasury;

const switchboardProgram =
  await AnchorUtils.loadProgramFromConnection(connection);
const queue: Queue = await getDefaultDevnetQueue(rpcUrl);
const queuePk = queue.pubkey;

// SystemProgram address — used as a placeholder for `randomness_account` in
// zero-ticket commits, where the on-chain handler ignores the field.
const SYSTEM_PROGRAM_ADDR = address("11111111111111111111111111111111");

// In-memory cache of Randomness instances keyed by `pool.vrfRequest` pubkey.
// Filled when we create a fresh randomness account (commit path) so the same
// instance can sign reveal. On script restart with AwaitingVrf already on
// chain, reconstructs from the pubkey via `new Randomness(...)`.
const randomnessCache = new Map<string, Randomness>();

const sleep = (ms: number): Promise<void> =>
  new Promise((r) => setTimeout(r, ms));

// ---------------------------------------------------------------------------
// Top-level loop
// ---------------------------------------------------------------------------

console.log(
  `[draw] cluster=${cluster} rpc=${rpcUrl} operator=${operatorSigner.address} ` +
    `interval=${intervalMs}ms once=${onceMode} ` +
    `poolTypes=${POOL_TYPE_FILTER ? [...POOL_TYPE_FILTER].join(",") : "all"}`,
);

for (;;) {
  const tickStart = Date.now();
  for (const poolType of [
    PoolType.Weekly,
    PoolType.Biweekly,
    PoolType.Triweekly,
    PoolType.Monthly,
  ] as const) {
    if (POOL_TYPE_FILTER && !POOL_TYPE_FILTER.has(poolType)) continue;
    try {
      await tickPool(poolType);
    } catch (e) {
      console.error(
        `[draw] poolType=${poolType} tick failed: ${(e as Error).message}`,
      );
    }
  }
  if (onceMode) break;
  const elapsed = Date.now() - tickStart;
  const sleepFor = Math.max(0, intervalMs - elapsed);
  await sleep(sleepFor);
}

// ---------------------------------------------------------------------------
// Per-pool tick
// ---------------------------------------------------------------------------

async function tickPool(poolType: PoolTypeValue): Promise<void> {
  const counter = await client.getPoolTypeCounter(poolType);
  const round = counter.currentRound;
  const pool = await client.getPublicPool(poolType, round);
  const [poolPda] = await client.publicPoolPda(poolType, round);

  const nowSec = BigInt(Math.floor(Date.now() / 1000));
  const tag = `${poolName(poolType)} r=${round}`;

  // PoolState codec values: Open=0, AwaitingVrf=1, Resolved=2 (state.rs lines 80-85).
  switch (pool.state as 0 | 1 | 2) {
    case 0: {
      // Open. Wait until close_time before doing anything.
      if (nowSec < pool.closeTime) {
        const secsToClose = pool.closeTime - nowSec;
        console.log(
          `[draw] ${tag} state=Open close=${isoOf(pool.closeTime)} ` +
            `tickets=${pool.totalTickets} → WAIT (${secsToClose}s to close)`,
        );
        return;
      }
      if (pool.totalTickets === 0n) {
        await commitZeroTicket(poolType, round, tag);
      } else {
        await commitWithSwitchboard(poolType, round, pool.totalTickets, tag);
      }
      return;
    }

    case 1: {
      // AwaitingVrf. Either the reveal landed (settle), or the timeout
      // elapsed (retry), or we keep waiting.
      const vrfReqOpt = pool.vrfRequest;
      // Codama Option<Address> decodes to a 1-tuple-ish object; when None it
      // serializes as { __option: 'None' } and when Some as { __option: 'Some', value: Address }.
      // Defensive: handle both shapes.
      const vrfReq = optionAddress(vrfReqOpt);
      if (!vrfReq) {
        // Shouldn't happen — commit always sets vrf_request when there are
        // tickets, and zero-ticket pools never enter AwaitingVrf. Log and
        // hope retry-after-1h cleans up.
        console.warn(
          `[draw] ${tag} state=AwaitingVrf but vrfRequest=None — anomalous; will retry after timeout`,
        );
      }

      const closeTimeoutSec = pool.closeTime + 3_600n; // RETRY_TIMEOUT_SECS = 3600
      if (vrfReq) {
        const ready = await tryReadRevealedValue(vrfReq);
        if (ready) {
          await settle(
            poolType,
            round,
            poolPda,
            pool.totalTickets,
            vrfReq,
            ready,
            tag,
          );
          return;
        }
      }
      if (nowSec >= closeTimeoutSec) {
        await retry(poolType, round, tag);
        return;
      }
      const secsToTimeout = closeTimeoutSec - nowSec;
      console.log(
        `[draw] ${tag} state=AwaitingVrf vrf=${vrfReq ? short(vrfReq) : "<none>"} → POLL ` +
          `(no reveal yet; ${secsToTimeout}s to retry-window)`,
      );
      return;
    }

    case 2: {
      // Resolved (either via settle or via zero-ticket fast-path).
      const winner = optionAddress(pool.winner);
      console.log(
        `[draw] ${tag} state=Resolved winner=${winner ? short(winner) : "<none>"} → REOPEN`,
      );
      await reopen(poolType, tag);
      return;
    }
  }
}

// ---------------------------------------------------------------------------
// State transitions
// ---------------------------------------------------------------------------

async function commitZeroTicket(
  poolType: PoolTypeValue,
  round: bigint,
  tag: string,
): Promise<void> {
  console.log(
    `[draw] ${tag} → COMMIT (zero-ticket fast-path; skips Switchboard)`,
  );
  const ix = await client.commitDrawPublic({
    caller: operatorSigner,
    poolType,
    round,
    randomnessAccount: SYSTEM_PROGRAM_ADDR,
  });
  const sig = await sendKitTx([ix]);
  console.log(`[draw] ${tag} commit_draw_public (zero-ticket) tx=${sig}`);
}

async function commitWithSwitchboard(
  poolType: PoolTypeValue,
  round: bigint,
  totalTickets: bigint,
  tag: string,
): Promise<void> {
  console.log(
    `[draw] ${tag} → COMMIT (tickets=${totalTickets}; Switchboard.commitIx bundled)`,
  );

  // Step 1: create randomness account in its own tx (web3.js, two signers).
  const randomnessKp = Keypair.generate();
  const [randomness, createIx] = await Randomness.create(
    switchboardProgram,
    randomnessKp,
    queuePk,
    operatorKp.publicKey,
  );
  const createSig = await sendWeb3Tx([createIx], [operatorKp, randomnessKp]);
  console.log(
    `[draw] ${tag} randomness=${short(publicKeyToAddress(randomness.pubkey))} create-tx=${createSig}`,
  );
  randomnessCache.set(randomness.pubkey.toBase58(), randomness);

  // Step 2: bundle Switchboard.commitIx + raffle.commit_draw_public.
  const sbCommitIx: TransactionInstruction = await randomness.commitIx(
    queuePk,
    operatorKp.publicKey,
    undefined,
  );
  const raffleCommitIx = await client.commitDrawPublic({
    caller: operatorSigner,
    poolType,
    round,
    randomnessAccount: publicKeyToAddress(randomness.pubkey),
  });
  const commitSig = await sendKitTx([
    web3InstructionToKit(sbCommitIx),
    raffleCommitIx,
  ]);
  console.log(`[draw] ${tag} commit-bundle tx=${commitSig}`);
}

async function settle(
  poolType: PoolTypeValue,
  round: bigint,
  poolPda: Address,
  totalTickets: bigint,
  randomnessAddr: Address,
  revealedValue: bigint,
  tag: string,
): Promise<void> {
  // winner_id mirrors the on-chain reduction: u64 from value[0..8] LE, then % total.
  const winnerId = revealedValue % totalTickets;
  const { batchPda, batchOwner } = await findWinningBatch(poolPda, winnerId);
  const randomness = await getRandomness(randomnessAddr);

  console.log(
    `[draw] ${tag} → SETTLE winner_id=${winnerId} winner=${short(batchOwner)} batch=${short(batchPda)}`,
  );
  const sbRevealIx: TransactionInstruction = await randomness.revealIx(
    operatorKp.publicKey,
  );
  const settleIx = await client.settleDrawPublic({
    caller: operatorSigner,
    poolType,
    round,
    winningBatch: batchPda,
    winner: batchOwner,
    treasury: treasuryAddr,
    randomnessAccount: randomnessAddr,
  });
  const sig = await sendKitTx([web3InstructionToKit(sbRevealIx), settleIx]);
  console.log(`[draw] ${tag} settle-bundle tx=${sig}`);

  randomnessCache.delete(addressToBase58(randomnessAddr));
}

async function retry(
  poolType: PoolTypeValue,
  round: bigint,
  tag: string,
): Promise<void> {
  console.log(
    `[draw] ${tag} → RETRY (1h elapsed, no reveal — resetting to Open)`,
  );
  const ix = await client.retryDrawPublic({
    caller: operatorSigner,
    poolType,
    round,
  });
  const sig = await sendKitTx([ix]);
  console.log(`[draw] ${tag} retry_draw_public tx=${sig}`);
}

async function reopen(poolType: PoolTypeValue, tag: string): Promise<void> {
  const ix = await client.reopenPublicPool({
    payer: operatorSigner,
    poolType,
  });
  const sig = await sendKitTx([ix]);
  console.log(`[draw] ${tag} reopen_public_pool tx=${sig}`);
}

// ---------------------------------------------------------------------------
// Switchboard polling
// ---------------------------------------------------------------------------

/**
 * Read the randomness account directly via web3.js. Returns the lower 8 bytes
 * of `value` as a u64 LE bigint if the account is revealed (any non-zero byte
 * in the 32-byte value array), else `null`. Mirrors the polling loop in
 * tests/surfpool_smoke.test.ts:waitForReveal.
 *
 * NOTE: this only signals that *some* reveal has been written. The on-chain
 * settle still enforces `clock_slot == reveal_slot` strictly (vrf.rs:60), so
 * we only have one slot to land the settle tx after the reveal lands. By
 * bundling Switchboard.revealIx with raffle.settle_draw_public in the same
 * tx, we collapse the freshness window into a single atomic execution.
 */
async function tryReadRevealedValue(
  randomnessAddr: Address,
): Promise<bigint | null> {
  try {
    const randomness = await getRandomness(randomnessAddr);
    const data = (await randomness.loadData()) as { value?: number[] };
    const value = data.value ?? [];
    if (!value.some((b) => b !== 0)) return null;
    let n = 0n;
    for (let i = 0; i < 8; i++) {
      n |= BigInt(value[i] & 0xff) << (8n * BigInt(i));
    }
    return n;
  } catch (e) {
    console.warn(
      `[draw] readRevealedValue(${short(randomnessAddr)}) errored: ${(e as Error).message}`,
    );
    return null;
  }
}

async function getRandomness(addr: Address): Promise<Randomness> {
  const key = addressToBase58(addr);
  const cached = randomnessCache.get(key);
  if (cached) return cached;
  // Reconstruct from pubkey. Switchboard's Randomness constructor stores a
  // program reference + pubkey; instance methods (commitIx/revealIx/loadData)
  // re-read account data each call, so a fresh instance is fine.
  const reconstructed = new Randomness(switchboardProgram, new PublicKey(key));
  randomnessCache.set(key, reconstructed);
  return reconstructed;
}

// ---------------------------------------------------------------------------
// Winning batch resolution
// ---------------------------------------------------------------------------

async function findWinningBatch(
  pool: Address,
  winnerId: bigint,
): Promise<{ batchPda: Address; batchOwner: Address }> {
  // Same brute-force walk as tests/surfpool_smoke.test.ts:findWinningBatch.
  // Sequential first_ticket_id hops; max 32 batches per pool.
  let firstTicketId = 0n;
  for (let i = 0; i < 32; i++) {
    const batch = await client.getTicketBatch(pool, firstTicketId);
    if (batch.firstTicketId <= winnerId && winnerId <= batch.lastTicketId) {
      const [pda] = await client.ticketBatchPda(pool, firstTicketId);
      return { batchPda: pda, batchOwner: batch.owner };
    }
    firstTicketId = batch.lastTicketId + 1n;
  }
  throw new Error(
    `findWinningBatch: scanned 32 batches without finding winner_id=${winnerId} ` +
      `in pool=${short(pool)} (last firstTicketId=${firstTicketId})`,
  );
}

// ---------------------------------------------------------------------------
// Tx senders
// ---------------------------------------------------------------------------

async function sendKitTx(ixs: Instruction[]): Promise<string> {
  const { value: latestBlockhash } = await rpc
    .getLatestBlockhash({ commitment: "confirmed" })
    .send();
  const txMessage = pipe(
    createTransactionMessage({ version: 0 }),
    (m) => setTransactionMessageFeePayerSigner(operatorSigner, m),
    (m) => setTransactionMessageLifetimeUsingBlockhash(latestBlockhash, m),
    (m) => appendTransactionMessageInstructions(ixs, m),
  );
  const signed = await signTransactionMessageWithSigners(txMessage);
  assertIsTransactionWithBlockhashLifetime(signed);
  await sendAndConfirmKit(signed, { commitment: "confirmed" });
  return getSignatureFromTransaction(signed);
}

async function sendWeb3Tx(
  ixs: TransactionInstruction[],
  signers: Keypair[],
): Promise<string> {
  const tx = new Transaction();
  for (const ix of ixs) tx.add(ix);
  tx.feePayer = signers[0].publicKey;
  tx.recentBlockhash = (
    await connection.getLatestBlockhash("confirmed")
  ).blockhash;
  return sendAndConfirmTransaction(connection, tx, signers, {
    commitment: "confirmed",
  });
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

function pickArg(flag: string, argv: readonly string[]): string | undefined {
  const i = argv.indexOf(flag);
  return i >= 0 && i + 1 < argv.length ? argv[i + 1] : undefined;
}

function poolName(t: PoolTypeValue): string {
  return ["Weekly", "Biweekly", "Triweekly", "Monthly"][t];
}

function isoOf(unixSec: bigint): string {
  return new Date(Number(unixSec) * 1000).toISOString();
}

function short(a: Address): string {
  const s = String(a);
  return s.length <= 12 ? s : `${s.slice(0, 6)}…${s.slice(-4)}`;
}

function addressToBase58(a: Address): string {
  return String(a);
}

/**
 * Codama Option<Address> decodes to either { __option: 'Some', value: Address }
 * or { __option: 'None' }. Returns the unwrapped address or undefined.
 */
function optionAddress(
  opt: { __option: "Some"; value: Address } | { __option: "None" } | undefined,
): Address | undefined {
  if (!opt) return undefined;
  return opt.__option === "Some" ? opt.value : undefined;
}
