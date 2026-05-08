// Day-0 launch script — initializes all four public pools with correctly
// staggered close times.
//
// Spec line 44: "All four pools are initialized on Day 0 (a Monday).
// First closes land on Day 7 (Sunday weekly), Day 10 (Wednesday biweekly),
// Day 12 (Friday triweekly), Day 13 (Saturday monthly), at 20:00 UTC."
//
// Usage:
//   yarn init:devnet                   # immediately, treats now as Day 0 anchor
//   tsx scripts/init_public_pools.ts devnet --day0 2026-05-11
//
// Env (optional):
//   RAFFLE_KEYPAIR     payer for pool init rents (default ~/.config/solana/id.json)
//   RAFFLE_RPC_URL     override the default RPC for the chosen cluster
//   RAFFLE_DAY0        ISO date (yyyy-mm-dd) anchoring "Day 0" (a Monday) for first
//                      close-time math. Otherwise uses the current local time but
//                      rounds the first weekly close to the next Sunday 20:00 UTC.

import {
  appendTransactionMessageInstruction,
  assertIsTransactionWithBlockhashLifetime,
  createSolanaRpcSubscriptions,
  createTransactionMessage,
  pipe,
  sendAndConfirmTransactionFactory,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
} from "@solana/kit";

import {
  PoolType,
  type PoolTypeValue,
  RaffleClient,
} from "../sdk/src/index.js";
import {
  assertMainnetExplicit,
  loadKeypairSigner,
  makeRpc,
  parseCluster,
  rpcUrlFor,
} from "./_helpers.js";

const cluster = parseCluster(process.argv[2]);
assertMainnetExplicit(cluster);

const dayZeroIso = pickArg("--day0", process.argv) ?? process.env.RAFFLE_DAY0;
const dayZero = dayZeroIso ? parseDay0(dayZeroIso) : nextMonday00UtcFromNow();

const wsUrl = rpcUrlFor(cluster).replace(/^http/, "ws");
const rpc = makeRpc(cluster);
const rpcSubscriptions = createSolanaRpcSubscriptions(wsUrl);

const payer = await loadKeypairSigner(process.env.RAFFLE_KEYPAIR);
const client = new RaffleClient({ rpc });

console.log(`init: cluster=${cluster} payer=${payer.address}`);
console.log(
  `init: Day 0 anchor (Monday 00:00 UTC) = ${new Date(Number(dayZero) * 1000).toISOString()}`,
);

// Spec line 44:  Sun Day 7, Wed Day 10, Fri Day 12, Sat Day 13. All 20:00 UTC.
const FIRST_CLOSE_DAY: Record<PoolTypeValue, number> = {
  [PoolType.Weekly]: 7,
  [PoolType.Biweekly]: 10,
  [PoolType.Triweekly]: 12,
  [PoolType.Monthly]: 13,
};
const TWENTY_HOURS = 20n * 3600n;
const DAY = 86_400n;

const sendAndConfirm = sendAndConfirmTransactionFactory({
  rpc,
  rpcSubscriptions,
});

for (const poolType of [
  PoolType.Weekly,
  PoolType.Biweekly,
  PoolType.Triweekly,
  PoolType.Monthly,
] as const) {
  const dayOffset = BigInt(FIRST_CLOSE_DAY[poolType]);
  const firstCloseTime = dayZero + dayOffset * DAY + TWENTY_HOURS;

  // TS-MEDIUM-6: validate firstCloseTime is comfortably in the future before
  // sending a tx that the on-chain handler can't recover from. The handler
  // checks `> now`, but a stale `RAFFLE_DAY0` (yesterday's Monday) plus
  // small dayOffsets could land a firstCloseTime ~hours in the past.
  const nowSec = BigInt(Math.floor(Date.now() / 1000));
  if (firstCloseTime <= nowSec + 3600n) {
    throw new Error(
      `init: pool_type=${poolType} firstCloseTime=${firstCloseTime} is ` +
        `≤ 1h in the future (now=${nowSec}). Refusing to initialize a pool ` +
        `that's about to auto-close. Pick a future RAFFLE_DAY0.`,
    );
  }

  const ix = await client.initializePublicPool({
    payer,
    poolType,
    firstCloseTime,
  });

  const { value: latestBlockhash } = await rpc.getLatestBlockhash().send();
  const tx = pipe(
    createTransactionMessage({ version: 0 }),
    (m) => setTransactionMessageFeePayerSigner(payer, m),
    (m) => setTransactionMessageLifetimeUsingBlockhash(latestBlockhash, m),
    (m) => appendTransactionMessageInstruction(ix, m),
  );
  const signed = await signTransactionMessageWithSigners(tx);
  assertIsTransactionWithBlockhashLifetime(signed);
  await sendAndConfirm(signed, { commitment: "confirmed" });

  const closeIso = new Date(Number(firstCloseTime) * 1000).toISOString();
  const [pool] = await client.publicPoolPda(poolType, 1n);
  console.log(
    `init: pool_type=${poolType} pool=${pool} first_close=${closeIso}`,
  );
}

console.log("init: all four public pools opened.");

// ---------- helpers ----------

function pickArg(flag: string, argv: readonly string[]): string | undefined {
  const i = argv.indexOf(flag);
  return i >= 0 && i + 1 < argv.length ? argv[i + 1] : undefined;
}

/** Parse `yyyy-mm-dd` as the Monday at 00:00 UTC. Throws if not actually a Monday. */
function parseDay0(iso: string): bigint {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(iso)) {
    throw new Error(`--day0 must be yyyy-mm-dd, got ${iso}`);
  }
  const d = new Date(`${iso}T00:00:00Z`);
  if (Number.isNaN(d.getTime())) throw new Error(`invalid --day0: ${iso}`);
  if (d.getUTCDay() !== 1) {
    throw new Error(
      `--day0 ${iso} is not a Monday (UTC weekday=${d.getUTCDay()})`,
    );
  }
  return BigInt(Math.floor(d.getTime() / 1000));
}

/** Round forward to the next Monday at 00:00 UTC from now (or stay if today is Monday 00:00 UTC). */
function nextMonday00UtcFromNow(): bigint {
  const now = new Date();
  const d = new Date(
    Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate()),
  );
  const weekday = d.getUTCDay();
  const daysUntilMonday = weekday === 1 ? 0 : (8 - weekday) % 7 || 7;
  d.setUTCDate(d.getUTCDate() + daysUntilMonday);
  return BigInt(Math.floor(d.getTime() / 1000));
}
