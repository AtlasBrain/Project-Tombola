// Devnet smoke test (D-060): public-pool full lifecycle against the live
// Switchboard On-Demand deployment. The filename keeps the spec scaffold's
// `surfpool_smoke` naming even though we run on devnet — Surfpool can fork
// Switchboard *programs* but not the off-chain *oracles*, so a forked node
// would never receive a reveal. See DESIGN_DECISIONS.md D-060.
//
// SKIPPED by default. To run:
//   1. anchor deploy --provider.cluster devnet  (binary upload)
//   2. yarn deploy:devnet                        (initialize_protocol)
//   3. yarn init:devnet --day0 <next-monday>     (initialize all four pools)
//   4. RAFFLE_DEVNET_SMOKE=1 yarn test:smoke
//
// Required env:
//   RAFFLE_DEVNET_SMOKE=1    enable this test (the smoke gate)
//   RAFFLE_KEYPAIR           path to a funded devnet keypair JSON
//                            (tx fees + rent — needs ~0.1 SOL on devnet)
//
// Optional env:
//   RAFFLE_RPC_URL           override devnet RPC endpoint
//   RAFFLE_TEST_POOL_TYPE    public pool_type to test (default: 0 = Weekly)
//   RAFFLE_TEST_ROUND        round number (default: 1)
//
// Pool prerequisite: the (poolType, round) must be Open with a close_time
// within the next ~10 minutes (so the test doesn't hang for days waiting for
// it). For convenience, init a fresh test program/pool with a near-future
// close_time before running.

import { readFileSync } from "node:fs";

import { describe, it, beforeAll, expect } from "vitest";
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
  appendTransactionMessageInstructions,
  assertIsTransactionWithBlockhashLifetime,
  createKeyPairSignerFromBytes,
  createSolanaRpc,
  createSolanaRpcSubscriptions,
  createTransactionMessage,
  devnet,
  pipe,
  sendAndConfirmTransactionFactory,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  type Address,
} from "@solana/kit";

import {
  type PoolTypeValue,
  RaffleClient,
  TICKET_PRICE_LAMPORTS,
} from "../sdk/src/index.js";
import {
  addressToPublicKey,
  publicKeyToAddress,
  web3InstructionToKit,
} from "../sdk/src/switchboard.js";

const SMOKE_ENABLED = process.env.RAFFLE_DEVNET_SMOKE === "1";
const dT = SMOKE_ENABLED ? describe : describe.skip;

const RPC_URL = process.env.RAFFLE_RPC_URL ?? "https://api.devnet.solana.com";
const POOL_TYPE = Number(
  process.env.RAFFLE_TEST_POOL_TYPE ?? 0,
) as PoolTypeValue;
const ROUND = BigInt(process.env.RAFFLE_TEST_ROUND ?? 1);
const QUANTITY = 3n;

dT(
  "devnet smoke: public-pool full lifecycle vs real Switchboard On-Demand",
  () => {
    let rpc: ReturnType<typeof createSolanaRpc>;
    let connection: Connection;
    let payerKp: Keypair;
    let payerSigner: Awaited<ReturnType<typeof createKeyPairSignerFromBytes>>;
    let client: RaffleClient;
    let queue: Queue;
    let queuePk: PublicKey;
    let switchboardProgram:
      | Awaited<ReturnType<typeof AnchorUtils.loadProgramFromConnection>>
      | undefined;

    beforeAll(async () => {
      const kpPath = process.env.RAFFLE_KEYPAIR;
      if (!kpPath) throw new Error("RAFFLE_KEYPAIR is required");
      const raw = readFileSync(kpPath, "utf-8");
      const arr = Uint8Array.from(JSON.parse(raw) as number[]);
      payerKp = Keypair.fromSecretKey(arr);
      payerSigner = await createKeyPairSignerFromBytes(arr);

      rpc = createSolanaRpc(devnet(RPC_URL));
      connection = new Connection(RPC_URL, "confirmed");
      client = new RaffleClient({ rpc });

      // No wallet arg — Switchboard's helper builds a stub provider; we sign and
      // send all txs ourselves, so the program is used purely for IDL + RPC.
      switchboardProgram =
        await AnchorUtils.loadProgramFromConnection(connection);

      queue = await getDefaultDevnetQueue(RPC_URL);
      queuePk = queue.pubkey;
    }, 60_000);

    it("buys, commits, settles, and pays out atomically", async () => {
      if (!switchboardProgram)
        throw new Error("Switchboard program not loaded");

      // ---- 1. Snapshot pre-state ----
      const poolBefore = await client.getPublicPool(POOL_TYPE, ROUND);
      expect(poolBefore.state).toBe(0); // PoolState::Open
      const closeTime = Number(poolBefore.closeTime);
      const nowSec = Math.floor(Date.now() / 1000);
      const secsToClose = closeTime - nowSec;
      if (secsToClose > 600) {
        throw new Error(
          `pool close_time is ${secsToClose}s in the future (>10min); set RAFFLE_TEST_POOL_TYPE/ROUND ` +
            `to a near-close pool, or initialize a test pool with close_time = now + 60s`,
        );
      }

      const treasury = (await client.getProtocolConfig()).treasury;

      // ---- 2. Buy QUANTITY tickets ----
      const buyResult = await client.buyTicketPublic({
        buyer: payerSigner,
        poolType: POOL_TYPE,
        round: ROUND,
        quantity: QUANTITY,
      });
      await sendKitTx([buyResult.instruction]);

      const poolAfterBuy = await client.getPublicPool(POOL_TYPE, ROUND);
      expect(poolAfterBuy.totalTickets).toBe(
        poolBefore.totalTickets + QUANTITY,
      );
      expect(poolAfterBuy.totalPot).toBe(
        poolBefore.totalPot + QUANTITY * TICKET_PRICE_LAMPORTS,
      );

      // ---- 3. Wait for close_time + a small buffer ----
      const waitMs =
        Math.max(0, (closeTime - Math.floor(Date.now() / 1000)) * 1000) + 5_000;
      if (waitMs > 0) await sleep(waitMs);

      // ---- 4. Create randomness account ----
      const randomnessKp = Keypair.generate();
      const [randomness, createIx] = await Randomness.create(
        switchboardProgram,
        randomnessKp,
        queuePk,
        payerKp.publicKey,
      );
      await sendWeb3Tx([createIx], [payerKp, randomnessKp]);

      // ---- 5. Bundle Switchboard.commitIx + raffle.commit_draw_public ----
      const sbCommitIx = await randomness.commitIx(
        queuePk,
        payerKp.publicKey,
        undefined,
      );
      const raffleCommitIx = await client.commitDrawPublic({
        caller: payerSigner,
        poolType: POOL_TYPE,
        round: ROUND,
        randomnessAccount: publicKeyToAddress(randomness.pubkey),
      });
      await sendKitTx([web3InstructionToKit(sbCommitIx), raffleCommitIx]);

      const poolAfterCommit = await client.getPublicPool(POOL_TYPE, ROUND);
      expect(poolAfterCommit.state).toBe(1); // PoolState::AwaitingVrf

      // ---- 6. Poll randomness account until oracle reveals ----
      const revealedValue = await waitForReveal(randomness, 120_000);
      expect(revealedValue).toBeDefined();

      // ---- 7. Compute the winning batch off-chain (same logic as on-chain) ----
      const winnerId = revealedValue % poolAfterCommit.totalTickets;
      const winningBatchAddr = await findWinningBatch(
        client,
        await client.publicPoolPda(POOL_TYPE, ROUND).then(([p]) => p),
        winnerId,
      );

      // ---- 8. settle_draw_public + Switchboard reveal ----
      const sbRevealIx = await randomness.revealIx(payerKp.publicKey);
      const winnerAccBefore = await rpc
        .getAccountInfo(payerSigner.address, { commitment: "confirmed" })
        .send();
      const treasuryBefore = await rpc
        .getAccountInfo(treasury, { commitment: "confirmed" })
        .send();

      const settleIx = await client.settleDrawPublic({
        caller: payerSigner,
        poolType: POOL_TYPE,
        round: ROUND,
        winningBatch: winningBatchAddr,
        winner: payerSigner.address,
        treasury,
        randomnessAccount: publicKeyToAddress(randomness.pubkey),
      });
      await sendKitTx([web3InstructionToKit(sbRevealIx), settleIx]);

      // ---- 9. Assert resolution ----
      const poolAfterSettle = await client.getPublicPool(POOL_TYPE, ROUND);
      expect(poolAfterSettle.state).toBe(2); // PoolState::Resolved
      expect(poolAfterSettle.winningTicket).toBe(winnerId);

      const expectedFee = (poolAfterCommit.totalPot * 50n) / 10_000n;
      const expectedWinner = poolAfterCommit.totalPot - expectedFee;
      const treasuryAfter = await rpc
        .getAccountInfo(treasury, { commitment: "confirmed" })
        .send();
      const treasuryDelta = lam(treasuryAfter) - lam(treasuryBefore);
      // Treasury delta = expectedFee - vrf_paid (D-036). vrf_paid was the refund to commit caller.
      expect(treasuryDelta).toBeGreaterThan(0n);
      expect(treasuryDelta).toBeLessThanOrEqual(expectedFee);

      // Sanity: winner pubkey matches
      expect(poolAfterSettle.winner).toBe(payerSigner.address);
      void expectedWinner;
      void winnerAccBefore;
    }, 600_000);

    // ---------- helpers (test-local) ----------

    async function sendKitTx(
      ixs: Awaited<ReturnType<typeof client.buyTicketPublic>>["instruction"][],
    ): Promise<void> {
      const wsUrl = RPC_URL.replace(/^http/, "ws");
      const subs = createSolanaRpcSubscriptions(devnet(wsUrl));
      // Factory wants a cluster-typed Rpc; we already used devnet() above, but
      // TS's union inference loses the brand. Cast through `unknown` is the
      // narrowest TS-safe escape and never hides a real shape mismatch.
      const sendAndConfirm = sendAndConfirmTransactionFactory({
        rpc: rpc as unknown as Parameters<
          typeof sendAndConfirmTransactionFactory
        >[0]["rpc"],
        rpcSubscriptions: subs as unknown as Parameters<
          typeof sendAndConfirmTransactionFactory
        >[0]["rpcSubscriptions"],
      });
      const { value: latestBlockhash } = await rpc
        .getLatestBlockhash({ commitment: "confirmed" })
        .send();
      const txMessage = pipe(
        createTransactionMessage({ version: 0 }),
        (m) => setTransactionMessageFeePayerSigner(payerSigner, m),
        (m) => setTransactionMessageLifetimeUsingBlockhash(latestBlockhash, m),
        (m) => appendTransactionMessageInstructions(ixs, m),
      );
      const signed = await signTransactionMessageWithSigners(txMessage);
      assertIsTransactionWithBlockhashLifetime(signed);
      await sendAndConfirm(signed, { commitment: "confirmed" });
    }

    async function sendWeb3Tx(
      ixs: TransactionInstruction[],
      signers: Keypair[],
    ): Promise<void> {
      const tx = new Transaction();
      for (const ix of ixs) tx.add(ix);
      tx.feePayer = signers[0].publicKey;
      tx.recentBlockhash = (
        await connection.getLatestBlockhash("confirmed")
      ).blockhash;
      await sendAndConfirmTransaction(connection, tx, signers, {
        commitment: "confirmed",
      });
    }
  },
);

/** Poll the randomness account until `value` is non-zero (oracle has revealed). */
async function waitForReveal(
  randomness: Randomness,
  timeoutMs: number,
): Promise<bigint> {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const data = await randomness.loadData();
      const value: number[] = data.value ?? [];
      // Switchboard sets `value` to a 32-byte array; non-zero bytes = revealed.
      const revealed = value.some((b: number) => b !== 0);
      if (revealed) {
        // Interpret first 8 bytes as a u64 LE, mirroring the on-chain reduction.
        let n = 0n;
        for (let i = 0; i < 8; i++)
          n |= BigInt(value[i] & 0xff) << (8n * BigInt(i));
        return n;
      }
    } catch {
      // account not yet readable / transient
    }
    await sleep(2_000);
  }
  throw new Error(`switchboard reveal did not land within ${timeoutMs}ms`);
}

/**
 * Walk the pool's TicketBatches looking for the one containing winnerId.
 * In production the SDK should index batches client-side; this brute-force
 * walk is fine for a test pool with O(10) batches.
 */
async function findWinningBatch(
  client: RaffleClient,
  pool: Address,
  winnerId: bigint,
): Promise<Address> {
  // TS-MEDIUM-7: distinguish "account does not exist" (legit walk-end) from
  // "transient RPC error" (rate limit / timeout / devnet flake). The original
  // catch-all reported misleading "no batch contains winner" errors when the
  // RPC blipped mid-walk on a tree that did contain the winner. Now: retry
  // transient errors a couple of times, surface terminal errors clearly.
  let firstTicketId = 0n;
  for (let i = 0; i < 32; i++) {
    let batch;
    let attempt = 0;
    // eslint-disable-next-line no-constant-condition
    while (true) {
      try {
        batch = await client.getTicketBatch(pool, firstTicketId);
        break;
      } catch (e) {
        const msg = (e as Error).message;
        if (/Account does not exist|not found|AccountNotFound/i.test(msg)) {
          throw new Error(
            `findWinningBatch: walked all batches, none contained winner_id=${winnerId} (last firstTicketId=${firstTicketId})`,
          );
        }
        if (attempt >= 2) {
          throw new Error(
            `findWinningBatch: RPC failed at firstTicketId=${firstTicketId} after 3 attempts: ${msg}`,
          );
        }
        attempt++;
        await sleep(500 * attempt);
      }
    }
    if (batch.firstTicketId <= winnerId && winnerId <= batch.lastTicketId) {
      const [pda] = await client.ticketBatchPda(pool, firstTicketId);
      return pda;
    }
    firstTicketId = batch.lastTicketId + 1n;
  }
  throw new Error(
    `findWinningBatch: gave up after 32 hops, last firstTicketId=${firstTicketId}`,
  );
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function lam(acc: { value: { lamports: bigint } | null }): bigint {
  return acc.value?.lamports ?? 0n;
}

// Suppress "unused" for helper exports referenced only when SMOKE_ENABLED.
void addressToPublicKey;
