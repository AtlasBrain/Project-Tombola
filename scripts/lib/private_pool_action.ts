// Pure decision function for the keeper's private-pool sweep (D-071).
// Takes the on-chain pool state + a freshly-read randomness value + current
// wall clock and returns what action the daemon should perform. Extracted from
// run_draw_devnet.ts so the state machine is unit-testable independent of
// Switchboard, Solana RPC, and the operator keypair.

import type { Address } from "@solana/kit";

export interface PrivatePoolDecisionInput {
  /** PoolState codec: 0 Open, 1 AwaitingVrf, 2 Resolved (state.rs lines 80-85). */
  state: 0 | 1 | 2;
  /** Unix seconds — pool's close_time field. */
  closeTime: bigint;
  /** TicketBatch count summed at buy time. */
  totalTickets: bigint;
  /** pool.vrf_request after Codama Option<Address> unwrap. null = None. */
  vrfRequest: Address | null;
  /** Reveal lower-8-bytes-as-u64. null when randomness account hasn't revealed yet. */
  revealedValue: bigint | null;
  /** Wall-clock unix seconds. Injected so tests are deterministic. */
  nowSec: bigint;
  /** Protocol's RETRY_TIMEOUT_SECS — when AwaitingVrf has been pending this
   *  long without a reveal we declare the round stuck. Default 3600 mirrors
   *  programs/raffle/src/constants.rs. */
  retryTimeoutSecs?: bigint;
}

export type PrivatePoolAction =
  /** Pool is open and not yet at its close time — daemon waits. */
  | { kind: "wait"; secsToClose: bigint }
  /** Closed Open pool with zero tickets. closeEmptyPrivatePool requires the
   *  creator's signature, so the daemon can only log and skip — recovery is
   *  the creator's responsibility. */
  | { kind: "skip-empty" }
  /** Closed Open pool with ≥ 1 ticket — kick off the commit cycle. */
  | { kind: "commit" }
  /** AwaitingVrf with the randomness value already on chain — settle now.
   *  winnerId mirrors the on-chain reduction (revealed_value % totalTickets). */
  | { kind: "settle"; winnerId: bigint }
  /** AwaitingVrf without a reveal yet, still inside the retry window. */
  | { kind: "poll"; secsToTimeout: bigint; vrfReq: Address }
  /** AwaitingVrf longer than retry_timeout_secs with no reveal — private
   *  pools have no on-chain retry path; daemon logs and pages a human. */
  | { kind: "stuck" }
  /** Pool resolved. Private pools are one-shot (no reopen). */
  | { kind: "skip-resolved" }
  /** AwaitingVrf but vrf_request = None — should not happen on chain;
   *  log loudly and wait for the retry-window to elapse. */
  | { kind: "anomaly-no-vrf" };

export function decidePrivatePoolAction(
  input: PrivatePoolDecisionInput,
): PrivatePoolAction {
  const retryTimeoutSecs = input.retryTimeoutSecs ?? 3_600n;

  switch (input.state) {
    case 0: {
      if (input.nowSec < input.closeTime) {
        return { kind: "wait", secsToClose: input.closeTime - input.nowSec };
      }
      if (input.totalTickets === 0n) return { kind: "skip-empty" };
      return { kind: "commit" };
    }

    case 1: {
      if (input.vrfRequest === null) return { kind: "anomaly-no-vrf" };
      if (input.revealedValue !== null) {
        if (input.totalTickets === 0n) {
          // Defensive: a 0-ticket pool can't be in AwaitingVrf — commit
          // skips Switchboard via the zero-ticket fast-path. Treat as stuck.
          return { kind: "stuck" };
        }
        const winnerId = input.revealedValue % input.totalTickets;
        return { kind: "settle", winnerId };
      }
      const closeTimeoutSec = input.closeTime + retryTimeoutSecs;
      if (input.nowSec >= closeTimeoutSec) return { kind: "stuck" };
      return {
        kind: "poll",
        secsToTimeout: closeTimeoutSec - input.nowSec,
        vrfReq: input.vrfRequest,
      };
    }

    case 2:
      return { kind: "skip-resolved" };
  }
}
