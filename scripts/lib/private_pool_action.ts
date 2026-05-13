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
  /** AwaitingVrf > retry_timeout_secs with no reveal — daemon calls
   *  `retry_draw_private` to reset state back to Open (D-072 / D-073).
   *  Pot stays in the pool PDA; the next sweep will recommit. */
  | { kind: "retry" }
  /** Anomalous AwaitingVrf state we cannot recover automatically. Reserved
   *  for "should not happen on chain" branches. Keeper emits a STUCK error
   *  and exits non-zero so GH Actions surfaces a red workflow run. */
  | { kind: "stuck"; reason: string }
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
          // A 0-ticket pool cannot legitimately reach AwaitingVrf —
          // commit_draw_private fast-paths zero-ticket pools straight to
          // Resolved. Hitting this branch implies on-chain corruption or
          // an indexing bug: alert.
          return {
            kind: "stuck",
            reason: "AwaitingVrf with revealed value but total_tickets == 0",
          };
        }
        const winnerId = input.revealedValue % input.totalTickets;
        return { kind: "settle", winnerId };
      }
      const closeTimeoutSec = input.closeTime + retryTimeoutSecs;
      if (input.nowSec >= closeTimeoutSec) {
        // D-072 / D-073: retry_draw_private is now on chain. After the
        // 1h window, anyone (including the keeper) can reset state →
        // Open and unstick the pot for the next commit attempt.
        return { kind: "retry" };
      }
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
