// Tombola deployment script — initializes the on-chain ProtocolConfig singleton.
//
// Assumes the .so binary has already been deployed to the target cluster via
// `anchor deploy --provider.cluster <cluster>` (which uses the program keypair
// committed at target/deploy/raffle-keypair.json).
//
// Usage:
//   yarn deploy:devnet                 # devnet, treasury+vrf_oracle from env
//   tsx scripts/deploy.ts mainnet      # mainnet, requires RAFFLE_MAINNET_OK=1
//
// Env (required):
//   RAFFLE_TREASURY    base58 — wallet that receives 0.5% protocol fees
//   RAFFLE_VRF_ORACLE  base58 — Switchboard On-Demand queue address
// Env (optional):
//   RAFFLE_KEYPAIR     path to deployer keypair JSON (default ~/.config/solana/id.json).
//                      Must equal the program's upgrade authority.
//   RAFFLE_RPC_URL     override the default RPC for the chosen cluster

import {
  appendTransactionMessageInstruction,
  assertIsTransactionWithBlockhashLifetime,
  createTransactionMessage,
  pipe,
  sendAndConfirmTransactionFactory,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  createSolanaRpcSubscriptions,
} from "@solana/kit";

import { RaffleClient } from "../sdk-v2/src/index.js";
import {
  assertMainnetExplicit,
  envAddr,
  loadKeypairSigner,
  makeRpc,
  parseCluster,
  rpcUrlFor,
} from "./_helpers.js";

const cluster = parseCluster(process.argv[2]);
assertMainnetExplicit(cluster);

const wsUrl = rpcUrlFor(cluster).replace(/^http/, "ws");
const rpc = makeRpc(cluster);
const rpcSubscriptions = createSolanaRpcSubscriptions(wsUrl);

const deployer = await loadKeypairSigner(process.env.RAFFLE_KEYPAIR);
const treasury = envAddr("RAFFLE_TREASURY");
const vrfOracle = envAddr("RAFFLE_VRF_ORACLE");

console.log(`deploy-v2: cluster=${cluster} rpc=${rpcUrlFor(cluster)}`);
console.log(`deploy-v2: deployer=${deployer.address}`);
console.log(`deploy-v2: treasury=${treasury} vrf_oracle=${vrfOracle}`);

const client = new RaffleClient({ rpc });
const ix = await client.initializeProtocol({ deployer, treasury, vrfOracle });

const { value: latestBlockhash } = await rpc.getLatestBlockhash().send();

const txMessage = pipe(
  createTransactionMessage({ version: 0 }),
  (m) => setTransactionMessageFeePayerSigner(deployer, m),
  (m) => setTransactionMessageLifetimeUsingBlockhash(latestBlockhash, m),
  (m) => appendTransactionMessageInstruction(ix, m),
);

const signed = await signTransactionMessageWithSigners(txMessage);
assertIsTransactionWithBlockhashLifetime(signed);
const sendAndConfirm = sendAndConfirmTransactionFactory({
  rpc,
  rpcSubscriptions,
});
await sendAndConfirm(signed, { commitment: "confirmed" });

const [configPda] = await client.configPda();
console.log(`deploy-v2: ProtocolConfig initialized at ${configPda}`);
