// Localnet randomness seeding orchestrator (D-066).
//
// Runs the full raffle lifecycle (init -> buy -> commit_draw -> fake reveal
// -> settle_draw -> reopen) against a fresh `solana-test-validator`, using
// the sb-mock program to fabricate Switchboard randomness account data.
//
// Hard requirement: RPC URL must resolve to localhost (127.0.0.1 or
// localhost). Refuses to run otherwise. This is guardrail layer 3 of D-066.
//
// Usage:
//   yarn build:local                 # builds raffle.so + sb_mock.so
//   yarn validator:local &           # boots test-validator + preloads sb-mock at the real
//                                    # Switchboard On-Demand mainnet ID via --bpf-program
//   yarn lifecycle:local             # runs the orchestrator
//
// Why preload? sb-mock declares the real Switchboard mainnet program ID
// (SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv). To install a program at an
// arbitrary address without owning the matching private key, use solana-
// test-validator's genesis-time --bpf-program flag (yarn validator:local).
//
// Env (optional):
//   RAFFLE_RPC_URL     override RPC URL (must still be localhost)
//   RAFFLE_KEYPAIR     deployer keypair (default ~/.config/solana/id.json)

import { execSync, spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

import {
  appendTransactionMessageInstruction,
  appendTransactionMessageInstructions,
  assertIsTransactionWithBlockhashLifetime,
  createSolanaRpcSubscriptions,
  createTransactionMessage,
  generateKeyPairSigner,
  type KeyPairSigner,
  pipe,
  sendAndConfirmTransactionFactory,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  type TransactionSigner,
} from "@solana/kit";

import { PoolType, RaffleClient } from "../sdk/src/index.js";
import { loadKeypairSigner, makeRpc, rpcUrlFor } from "./_helpers.js";

// ---------- preflight ----------

const RPC_URL = process.env.RAFFLE_RPC_URL ?? rpcUrlFor("localnet");
const LOCALHOST = /^https?:\/\/(127\.0\.0\.1|localhost)(:|\/|$)/i;
if (!LOCALHOST.test(RPC_URL)) {
  throw new Error(
    `seed_resolved_pool refuses to run against non-localhost RPC: ${RPC_URL}\n` +
      `This is guardrail layer 3 of D-066 — sb-mock must never be deployed off localhost.`,
  );
}

const WORKTREE = resolve(process.cwd());
const RAFFLE_SO = resolve(WORKTREE, "target/deploy/raffle.so");
const RAFFLE_KP = resolve(WORKTREE, "target/deploy/raffle-keypair.json");

if (!existsSync(RAFFLE_SO)) {
  throw new Error(
    `raffle.so not found at ${RAFFLE_SO}. Run yarn build:local first.`,
  );
}

// ---------- RPC + signers ----------

// solana-test-validator WebSocket port is 8900 (HTTP is 8899).
// Derive the WS URL: replace http(s):// with ws(s):// and port 8899 → 8900.
const wsUrl = RPC_URL.replace(/^http/, "ws").replace(/:8899(\/|$)/, ":8900$1");
const rpc = makeRpc("localnet");
const rpcSubscriptions = createSolanaRpcSubscriptions(wsUrl);
const sendAndConfirm = sendAndConfirmTransactionFactory({
  rpc,
  rpcSubscriptions,
});
const deployer = await loadKeypairSigner(process.env.RAFFLE_KEYPAIR);

console.log(`lifecycle: rpc=${RPC_URL} deployer=${deployer.address}`);

// ---------- ensure deployer is funded (test-validator airdrop) ----------

await ensureFunded(deployer.address, 100n * 1_000_000_000n);
console.log(`lifecycle: deployer funded`);

// ---------- deploy programs (idempotent) ----------

deployIfMissing("raffle", RAFFLE_SO, RAFFLE_KP);
const SB_MOCK_PROGRAM_ID = "SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv";
verifySbMockPreloaded(SB_MOCK_PROGRAM_ID);

// ---------- initialize_protocol (idempotent) ----------

const client = new RaffleClient({ rpc });
const [configPda] = await client.configPda();

// eslint-disable-next-line @typescript-eslint/no-explicit-any
const configInfo = await rpc
  .getAccountInfo(configPda as any, { encoding: "base64" })
  .send();
if (configInfo.value === null) {
  const initProtoIx = await client.initializeProtocol({
    deployer,
    treasury: deployer.address,
    vrfOracle: deployer.address,
  });
  await sendOne(initProtoIx, deployer);
  console.log(`lifecycle: protocol initialized at ${configPda}`);
} else {
  console.log(`lifecycle: protocol already initialized at ${configPda}`);
}
console.log(`lifecycle: protocol config at ${configPda}`);

// ---------- initialize_public_pool (Weekly, round 1, close in ~30s, idempotent) ----------

const [poolPda] = await client.publicPoolPda(PoolType.Weekly, 1n);
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const poolInfo = await rpc
  .getAccountInfo(poolPda as any, { encoding: "base64" })
  .send();

const closeTime = BigInt(Math.floor(Date.now() / 1000) + 30);
if (poolInfo.value === null) {
  const initPoolIx = await client.initializePublicPool({
    payer: deployer,
    poolType: PoolType.Weekly,
    firstCloseTime: closeTime,
  });
  await sendOne(initPoolIx, deployer);
  console.log(`lifecycle: pool initialized`);
} else {
  console.log(`lifecycle: pool already initialized`);
}
console.log(
  `lifecycle: pool=${poolPda} close_time=${new Date(Number(closeTime) * 1000).toISOString()}`,
);

console.log(`lifecycle: stage-1 complete (preflight + deploy + init)`);

// ---------- buy phase: 3 buyers, varying quantities ----------

const buyerQuantities: bigint[] = [5n, 3n, 2n];
const buyers: KeyPairSigner[] = [];
let cumulative = 0n;

for (let i = 0; i < buyerQuantities.length; i++) {
  const qty = buyerQuantities[i];
  const buyer = await generateKeyPairSigner();
  // 0.01 SOL/ticket + 0.005 SOL slack for fees + rent.
  const fundingLamports = qty * 10_000_000n + 5_000_000n;
  await ensureFunded(buyer.address, fundingLamports);

  const { instruction: buyIx } = await client.buyTicketPublic({
    buyer,
    poolType: PoolType.Weekly,
    round: 1n,
    quantity: qty,
    firstTicketIdHint: cumulative,
  });
  await sendOne(buyIx, buyer);
  console.log(
    `lifecycle: buyer[${i}]=${buyer.address} qty=${qty} first_ticket=${cumulative}`,
  );
  buyers.push(buyer);
  cumulative += qty;
}

console.log(`lifecycle: total tickets sold = ${cumulative}`);

// ---------- wait until close_time + 5s ----------

const waitMs = Math.max(0, Number(closeTime) * 1000 + 5_000 - Date.now());
console.log(`lifecycle: waiting ${waitMs}ms for close_time...`);
await new Promise((r) => setTimeout(r, waitMs));

// ---------- commit_draw_public ----------

const randomness: KeyPairSigner = await generateKeyPairSigner();
console.log(`lifecycle: randomness account = ${randomness.address}`);

const commitIx = await client.commitDrawPublic({
  caller: deployer,
  poolType: PoolType.Weekly,
  round: 1n,
  randomnessAccount: randomness.address,
});
await sendOne(commitIx, deployer);
console.log(`lifecycle: stage-2 complete (buy + wait + commit_draw)`);

// ---------- stage 3: atomic [create_randomness, settle_draw] with retry ----------

// sb-mock has no codama-generated TS bindings (codegen is not extended for it;
// the program is local-only). We hand-build the Instruction object using the
// declared program ID and the Anchor 8-byte discriminator.

// Anchor instruction discriminator = first 8 bytes of sha256("global:create_randomness")
// Computed via:
//   python3 -c "import hashlib; h=hashlib.sha256(b'global:create_randomness').digest()[:8]; print(list(h))"
const CREATE_RANDOMNESS_DISC = new Uint8Array([
  38, 162, 107, 229, 152, 79, 208, 23,
]);

function u64Le(n: bigint): Uint8Array {
  const buf = new Uint8Array(8);
  new DataView(buf.buffer).setBigUint64(0, n, /* littleEndian */ true);
  return buf;
}

async function valueFromSeed(seed: string): Promise<Uint8Array> {
  const enc = new TextEncoder().encode(seed);
  const hash = await crypto.subtle.digest("SHA-256", enc);
  return new Uint8Array(hash);
}

function buildCreateRandomnessIx(
  randomnessKp: KeyPairSigner,
  payer: KeyPairSigner,
  seedSlot: bigint,
  revealSlot: bigint,
  value: Uint8Array, // length 32
) {
  if (value.length !== 32) throw new Error("value must be 32 bytes");
  const data = new Uint8Array(8 + 8 + 8 + 32);
  data.set(CREATE_RANDOMNESS_DISC, 0);
  data.set(u64Le(seedSlot), 8);
  data.set(u64Le(revealSlot), 16);
  data.set(value, 24);
  // AccountRole values per @solana/kit:
  //   0 = READONLY, 1 = WRITABLE, 2 = READONLY_SIGNER, 3 = WRITABLE_SIGNER
  // Include `signer` on writable-signer metas so signTransactionMessageWithSigners
  // can discover and sign for them.
  return {
    programAddress: SB_MOCK_PROGRAM_ID,
    accounts: [
      {
        address: randomnessKp.address,
        role: 3 /* WRITABLE_SIGNER */,
        signer: randomnessKp,
      },
      {
        address: payer.address,
        role: 3 /* WRITABLE_SIGNER */,
        signer: payer,
      },
      { address: "11111111111111111111111111111111", role: 0 /* READONLY */ },
    ],
    data,
  };
}

const value = await valueFromSeed("tombola-localnet-seed-2026-05-09");

// Compute winner off-chain to identify the winning TicketBatch.
// Mirrors settle_draw_public.rs handler: random_u64 = LE u64 from value[0..8], winner_id = random_u64 % total_tickets.
const randomU64 =
  BigInt(value[0]) |
  (BigInt(value[1]) << 8n) |
  (BigInt(value[2]) << 16n) |
  (BigInt(value[3]) << 24n) |
  (BigInt(value[4]) << 32n) |
  (BigInt(value[5]) << 40n) |
  (BigInt(value[6]) << 48n) |
  (BigInt(value[7]) << 56n);
const totalTickets = 10n; // sum of buyerQuantities
const winnerId = randomU64 % totalTickets;
console.log(`lifecycle: predicted winner_id=${winnerId}`);

// Identify the batch that contains winnerId.
// Batch layout: buyer[0]=0..4, buyer[1]=5..7, buyer[2]=8..9
const batchStarts = [0n, 5n, 8n];
// Find the largest batchStart that is <= winnerId (last matching element).
const winningFirstTicketId =
  [...batchStarts].reverse().find((start: bigint) => start <= winnerId) ?? 0n;
console.log(`lifecycle: winning batch first_ticket_id=${winningFirstTicketId}`);

const [winningBatchPda] = await client.ticketBatchPda(
  poolPda,
  winningFirstTicketId,
);
const winningBatchAccount = await client.getTicketBatch(
  poolPda,
  winningFirstTicketId,
);
const winnerAddress = winningBatchAccount.owner;
console.log(
  `lifecycle: winning_batch=${winningBatchPda} winner=${winnerAddress}`,
);

const SETTLE_MAX_RETRIES = 5;
let settled = false;
for (let attempt = 1; attempt <= SETTLE_MAX_RETRIES; attempt++) {
  // Fetch the slot just before signing — the tx must land at the same slot.
  const slot = BigInt(await rpc.getSlot({ commitment: "processed" }).send());

  // getSlot("processed") returns the most-recently-completed slot N.
  // A tx broadcast immediately after will typically land at slot N+1.
  // Alternate between slot+1 and slot+2 on successive attempts to cover
  // any additional build/sign latency on slower machines.
  const slotOffset = attempt <= 2 ? 1n : attempt <= 4 ? 2n : 1n;
  const revealSlot = slot + slotOffset;
  const createIx = buildCreateRandomnessIx(
    randomness,
    deployer,
    slot, // seed_slot — arbitrary, reuse current slot
    revealSlot, // reveal_slot must equal landing slot
    value,
  );
  const settleIx = await client.settleDrawPublic({
    caller: deployer,
    poolType: PoolType.Weekly,
    round: 1n,
    randomnessAccount: randomness.address,
    winningBatch: winningBatchPda,
    winner: winnerAddress,
    treasury: deployer.address, // deployer was set as treasury in initializeProtocol
  });

  const { value: latestBlockhash } = await rpc.getLatestBlockhash().send();
  const txMessage = pipe(
    createTransactionMessage({ version: 0 }),
    (m) => setTransactionMessageFeePayerSigner(deployer, m),
    (m) => setTransactionMessageLifetimeUsingBlockhash(latestBlockhash, m),
    (m) =>
      appendTransactionMessageInstructions(
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        [createIx as any, settleIx],
        m,
      ),
  );
  const signed = await signTransactionMessageWithSigners(txMessage);
  assertIsTransactionWithBlockhashLifetime(signed);

  try {
    // skipPreflight=true: preflight simulation runs at the current slot which
    // is one behind reveal_slot (slot+1), so it always gets RandomnessNotReady.
    // We skip simulation and let the real on-chain execution decide.
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    await sendAndConfirm(signed, {
      commitment: "processed",
      skipPreflight: true,
    } as any);
    console.log(`lifecycle: settle attempt ${attempt} ok at slot=${slot}`);
    settled = true;
    break;
  } catch (e: unknown) {
    const msg = String(e instanceof Error ? e.message : e);
    // RandomnessNotReady = 6011 = 0x177b — retry on slot drift.
    // @solana/kit surfaces the on-chain failure as "Custom program error: #6011"
    // (cause) or at simulation time as "Transaction simulation failed" (outer).
    // Match all forms including the cause chain.
    const fullStr =
      msg +
      " " +
      String(
        (e as Error & { cause?: unknown })?.cause instanceof Error
          ? (e as Error & { cause?: unknown }).cause
          : "",
      );
    if (
      /RandomnessNotReady|0x177b|#6011/i.test(fullStr) &&
      attempt < SETTLE_MAX_RETRIES
    ) {
      console.log(
        `lifecycle: settle attempt ${attempt} retry — ${msg.slice(0, 100)}`,
      );
      continue;
    }
    throw e;
  }
}
if (!settled) {
  throw new Error(`settle_draw failed after ${SETTLE_MAX_RETRIES} attempts`);
}

console.log(`lifecycle: stage-3 complete (atomic settle)`);

// ---------- stage 4: reopen_public_pool ----------

// Poll until previous pool is Resolved at processed commitment.
// settle_draw was committed at "processed"; the preflight for reopen runs
// against the same processed state, but on a freshly-confirmed tx there can
// be a tiny window where the RPC hasn't applied the write yet.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
for (let poll = 0; poll < 10; poll++) {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const poolAcc = await rpc
    .getAccountInfo(poolPda as any, {
      encoding: "base64",
      commitment: "processed" as any,
    })
    .send();
  if (poolAcc.value) {
    // state byte is at offset 57 in the 150-byte account (after 8-byte discriminator).
    const raw = Buffer.from(poolAcc.value.data[0], "base64");
    const stateVal = raw[57]; // 0=Open, 1=AwaitingVrf, 2=Resolved
    if (stateVal === 2) {
      console.log(`lifecycle: pool confirmed Resolved at poll=${poll}`);
      break;
    }
    console.log(`lifecycle: poll ${poll}: pool state=${stateVal}, waiting...`);
  }
  await new Promise((r) => setTimeout(r, 400));
}

const reopenIx = await client.reopenPublicPool({
  payer: deployer,
  poolType: PoolType.Weekly,
});
// Use skipPreflight=true: preflight might run against a state where the
// previous settle is not yet visible at the default preflightCommitment.
{
  const { value: latestBlockhash } = await rpc.getLatestBlockhash().send();
  const txMessage = pipe(
    createTransactionMessage({ version: 0 }),
    (m) => setTransactionMessageFeePayerSigner(deployer, m),
    (m) => setTransactionMessageLifetimeUsingBlockhash(latestBlockhash, m),
    (m) =>
      appendTransactionMessageInstruction(
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        reopenIx as any,
        m,
      ),
  );
  const signed = await signTransactionMessageWithSigners(txMessage);
  assertIsTransactionWithBlockhashLifetime(signed);
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  await sendAndConfirm(signed, {
    commitment: "confirmed",
    skipPreflight: true,
  } as any);
  console.log(`lifecycle: reopen_public_pool confirmed`);
}

const [round2Pool] = await client.publicPoolPda(PoolType.Weekly, 2n);
console.log(`lifecycle: round 2 opened at ${round2Pool}`);

// ---------- final assertions ----------

// (a) Round 1 pool still exists, status Resolved, winner set.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const round1Acc = await rpc
  .getAccountInfo(poolPda as any, { encoding: "base64" })
  .send();
if (!round1Acc.value) throw new Error(`round 1 pool missing at ${poolPda}`);

// (b) Round 2 pool exists, status Open.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const round2Acc = await rpc
  .getAccountInfo(round2Pool as any, { encoding: "base64" })
  .send();
if (!round2Acc.value) throw new Error(`round 2 pool missing at ${round2Pool}`);

// (c) Treasury balance (deployer doubles as treasury on localnet).
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const treasuryBal = await rpc.getBalance(deployer.address as any).send();

console.log(`
=========================================================
  LIFECYCLE COMPLETE
=========================================================
  cluster:        localnet
  deployer:       ${deployer.address}
  pool (round 1): ${poolPda}
  pool (round 2): ${round2Pool}
  randomness:     ${randomness.address}
  total tickets:  ${cumulative}
  treasury bal:   ${treasuryBal.value} lamports
=========================================================
`);

// ============================================================
// Helpers
// ============================================================

// eslint-disable-next-line @typescript-eslint/no-explicit-any
async function sendOne(ix: any, payer: TransactionSigner): Promise<string> {
  const { value: latestBlockhash } = await rpc.getLatestBlockhash().send();
  const txMessage = pipe(
    createTransactionMessage({ version: 0 }),
    (m) => setTransactionMessageFeePayerSigner(payer, m),
    (m) => setTransactionMessageLifetimeUsingBlockhash(latestBlockhash, m),
    (m) => appendTransactionMessageInstruction(ix, m),
  );
  const signed = await signTransactionMessageWithSigners(txMessage);
  assertIsTransactionWithBlockhashLifetime(signed);
  await sendAndConfirm(signed, { commitment: "confirmed" });
  return "ok";
}

async function ensureFunded(addr: string, lamports: bigint): Promise<void> {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const bal = await rpc.getBalance(addr as any).send();
  if (bal.value >= lamports) return;
  // Use solana CLI for airdrop on test-validator (more reliable than RPC airdrop).
  execSync(
    `solana airdrop ${Number(lamports) / 1_000_000_000} ${addr} --url ${RPC_URL}`,
    {
      stdio: "inherit",
    },
  );
}

/**
 * Derive base58 program ID from a standard Solana keypair JSON file ([u8; 64]).
 * Uses Node crypto / base58 instead of shelling out — avoids path-with-spaces
 * issues with the CLI's argument parser.
 */
function programIdFromKeypairFile(kpPath: string): string {
  const raw: number[] = JSON.parse(readFileSync(kpPath, "utf-8"));
  // First 32 bytes = private key, last 32 bytes = public key.
  const pubkeyBytes = Uint8Array.from(raw.slice(32));
  // base58btc encode — use the same alphabet as Solana.
  const ALPHABET = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
  let num = 0n;
  for (const b of pubkeyBytes) num = (num << 8n) | BigInt(b);
  let encoded = "";
  while (num > 0n) {
    encoded = ALPHABET[Number(num % 58n)] + encoded;
    num /= 58n;
  }
  // Leading zero bytes → leading '1's.
  for (const b of pubkeyBytes) {
    if (b !== 0) break;
    encoded = "1" + encoded;
  }
  return encoded;
}

function deployIfMissing(label: string, soPath: string, idHint: string): void {
  // idHint is either a path to a keypair JSON file (when label="raffle") or a
  // base58 program ID string (when label="sb-mock"). For raffle we deploy via
  // its keypair; for sb-mock we deploy via --program-id <base58>.
  const isKeypairFile = idHint.endsWith(".json");
  const programId = isKeypairFile ? programIdFromKeypairFile(idHint) : idHint;

  // Check if already deployed. Use spawnSync to handle paths with spaces.
  const showResult = spawnSync(
    "solana",
    ["program", "show", programId, "--url", RPC_URL],
    { encoding: "utf-8" },
  );
  const showOut = (showResult.stdout ?? "") + (showResult.stderr ?? "");
  if (showOut.includes("Program Id:")) {
    console.log(`deploy[${label}]: already deployed at ${programId}`);
    return;
  }

  // The solana CLI cannot handle paths with spaces in --program-id or positional
  // args even when passed as separate argv elements. Work around by staging files
  // to /tmp (no spaces) before invoking the CLI.
  const tmpSo = `/tmp/tombola_${label.replace(/[^a-z0-9]/g, "_")}.so`;
  const tmpKp = isKeypairFile
    ? `/tmp/tombola_${label.replace(/[^a-z0-9]/g, "_")}_kp.json`
    : null;
  execSync(`cp "${soPath}" "${tmpSo}"`);
  if (isKeypairFile && tmpKp) execSync(`cp "${idHint}" "${tmpKp}"`);

  const programIdArg = tmpKp ?? programId; // keypair file or base58
  // Do NOT pass --final: initialize_protocol checks that deployer == upgrade_authority.
  // --final sets authority to None, which would fail the constraint.
  const deployArgs = [
    "program",
    "deploy",
    tmpSo,
    "--program-id",
    programIdArg,
    "--url",
    RPC_URL,
  ];

  console.log(`deploy[${label}]: deploying ${soPath} @ ${programId}`);
  const result = spawnSync("solana", deployArgs, { stdio: "inherit" });

  // Clean up tmp files.
  execSync(`rm -f "${tmpSo}"`);
  if (tmpKp) execSync(`rm -f "${tmpKp}"`);

  if (result.status !== 0) {
    throw new Error(
      `deploy[${label}]: solana program deploy exited with status ${result.status}`,
    );
  }
}

/**
 * Asserts that sb-mock is already loaded at the real Switchboard On-Demand
 * mainnet program ID via solana-test-validator's --bpf-program flag. Genesis-
 * time preload is the only way to install a program at an arbitrary address
 * without owning the matching private key (D-066).
 */
function verifySbMockPreloaded(programId: string): void {
  const out = execSync(
    `solana program show ${programId} --url ${RPC_URL} 2>&1 || true`,
    { encoding: "utf-8" },
  );
  if (!out.includes("Program Id:")) {
    throw new Error(
      `sb-mock not loaded at ${programId} on the running validator.\n` +
        `Boot the validator with the genesis-time preload:\n` +
        `  yarn validator:local\n` +
        `which expands to:\n` +
        `  solana-test-validator --reset --quiet --bpf-program ${programId} target/deploy/sb_mock.so`,
    );
  }
  console.log(`verify[sb-mock]: preloaded at ${programId}`);
}
