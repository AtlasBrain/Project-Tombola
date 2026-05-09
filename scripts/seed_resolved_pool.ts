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
