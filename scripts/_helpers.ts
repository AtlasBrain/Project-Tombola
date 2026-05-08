// Shared script helpers: cluster selection, keypair loading, RPC factory.
//
// The scripts intentionally accept the cluster as the first CLI arg
// (devnet | mainnet | localnet) and never default to mainnet.

import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { resolve } from "node:path";

import {
  type Address,
  address,
  createKeyPairSignerFromBytes,
  createSolanaRpc,
  type KeyPairSigner,
} from "@solana/kit";

export type Cluster = "devnet" | "mainnet" | "localnet";

export function parseCluster(arg: string | undefined): Cluster {
  if (arg === "devnet" || arg === "mainnet" || arg === "localnet") return arg;
  throw new Error(
    `expected cluster as first arg (devnet | mainnet | localnet), got: ${arg ?? "(none)"}`,
  );
}

export function rpcUrlFor(cluster: Cluster): string {
  if (process.env.RAFFLE_RPC_URL) return process.env.RAFFLE_RPC_URL;
  switch (cluster) {
    case "devnet":
      return "https://api.devnet.solana.com";
    case "mainnet":
      return "https://api.mainnet-beta.solana.com";
    case "localnet":
      return "http://127.0.0.1:8899";
  }
}

/** Load a Solana keypair JSON file (the standard `[u8; 64]` format).
 *
 * TS-MEDIUM-5: errors include the path so an operator running the script at
 * 4am sees `at /Users/.../id.json` and not just `Unexpected token in JSON`.
 */
export async function loadKeypairSigner(path?: string): Promise<KeyPairSigner> {
  const fallback = resolve(homedir(), ".config", "solana", "id.json");
  const target = path ?? fallback;
  let raw: string;
  try {
    raw = readFileSync(target, "utf-8");
  } catch (e) {
    throw new Error(
      `loadKeypairSigner: cannot read keypair at ${target}: ${(e as Error).message}`,
    );
  }
  let arr: unknown;
  try {
    arr = JSON.parse(raw);
  } catch (e) {
    throw new Error(
      `loadKeypairSigner: invalid JSON in ${target}: ${(e as Error).message}`,
    );
  }
  if (
    !Array.isArray(arr) ||
    arr.length !== 64 ||
    arr.some(
      (b) => typeof b !== "number" || !Number.isInteger(b) || b < 0 || b > 255,
    )
  ) {
    throw new Error(
      `loadKeypairSigner: expected JSON array of 64 bytes (0..255) at ${target}`,
    );
  }
  return createKeyPairSignerFromBytes(Uint8Array.from(arr as number[]));
}

export function makeRpc(cluster: Cluster) {
  return createSolanaRpc(rpcUrlFor(cluster));
}

/** Required env or fail with a useful message. */
export function envAddr(name: string): Address {
  const v = process.env[name];
  if (!v) throw new Error(`env ${name} is required (a base58 Solana address)`);
  return address(v);
}

/** Hard-stop if cluster is mainnet without an explicit override. */
export function assertMainnetExplicit(cluster: Cluster): void {
  if (cluster === "mainnet" && process.env.RAFFLE_MAINNET_OK !== "1") {
    throw new Error(
      "mainnet target requires RAFFLE_MAINNET_OK=1 to be set explicitly. Refusing to proceed.",
    );
  }
}
