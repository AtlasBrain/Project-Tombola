import { describe, it, expect } from "vitest";
import type { Address } from "@solana/kit";
import {
  decidePrivatePoolAction,
  type PrivatePoolDecisionInput,
} from "../scripts/lib/private_pool_action.js";

const VRF: Address = "VrFvrfvrfvrfvrfvrfvrfvrfvrfvrfvrfvrfvrfv1" as Address;

function input(
  over: Partial<PrivatePoolDecisionInput>,
): PrivatePoolDecisionInput {
  return {
    state: 0,
    closeTime: 1_000n,
    totalTickets: 0n,
    vrfRequest: null,
    revealedValue: null,
    nowSec: 500n,
    ...over,
  };
}

describe("decidePrivatePoolAction — Open", () => {
  it("waits when nowSec < closeTime", () => {
    const out = decidePrivatePoolAction(
      input({ state: 0, closeTime: 1_000n, nowSec: 700n }),
    );
    expect(out).toEqual({ kind: "wait", secsToClose: 300n });
  });

  it("skips empty pools (closeEmpty needs creator signer)", () => {
    const out = decidePrivatePoolAction(
      input({ state: 0, closeTime: 1_000n, nowSec: 1_001n, totalTickets: 0n }),
    );
    expect(out).toEqual({ kind: "skip-empty" });
  });

  it("commits when closed with tickets", () => {
    const out = decidePrivatePoolAction(
      input({ state: 0, closeTime: 1_000n, nowSec: 1_001n, totalTickets: 5n }),
    );
    expect(out).toEqual({ kind: "commit" });
  });

  it("waits exactly when nowSec == closeTime - 1", () => {
    const out = decidePrivatePoolAction(
      input({ state: 0, closeTime: 1_000n, nowSec: 999n }),
    );
    expect(out).toEqual({ kind: "wait", secsToClose: 1n });
  });

  it("commits exactly when nowSec == closeTime", () => {
    const out = decidePrivatePoolAction(
      input({ state: 0, closeTime: 1_000n, nowSec: 1_000n, totalTickets: 1n }),
    );
    expect(out).toEqual({ kind: "commit" });
  });
});

describe("decidePrivatePoolAction — AwaitingVrf", () => {
  it("settles when revealedValue is known", () => {
    const out = decidePrivatePoolAction(
      input({
        state: 1,
        totalTickets: 10n,
        vrfRequest: VRF,
        revealedValue: 137n,
      }),
    );
    expect(out).toEqual({ kind: "settle", winnerId: 7n }); // 137 % 10
  });

  it("computes winnerId via revealedValue % totalTickets", () => {
    const out = decidePrivatePoolAction(
      input({
        state: 1,
        totalTickets: 7n,
        vrfRequest: VRF,
        revealedValue: 100n,
      }),
    );
    expect(out).toEqual({ kind: "settle", winnerId: 100n % 7n }); // = 2
  });

  it("polls when no reveal and inside retry window", () => {
    const out = decidePrivatePoolAction(
      input({
        state: 1,
        closeTime: 1_000n,
        nowSec: 2_000n,
        vrfRequest: VRF,
        revealedValue: null,
      }),
    );
    expect(out).toEqual({
      kind: "poll",
      secsToTimeout: 2_600n, // (1000 + 3600) - 2000
      vrfReq: VRF,
    });
  });

  it("recommends retry after retry_timeout_secs elapsed (D-072/D-073)", () => {
    const out = decidePrivatePoolAction(
      input({
        state: 1,
        closeTime: 1_000n,
        nowSec: 5_000n, // > 1000 + 3600
        vrfRequest: VRF,
        revealedValue: null,
      }),
    );
    expect(out).toEqual({ kind: "retry" });
  });

  it("flags anomaly when AwaitingVrf but vrfRequest is None", () => {
    const out = decidePrivatePoolAction(
      input({
        state: 1,
        vrfRequest: null,
        revealedValue: 42n,
      }),
    );
    expect(out).toEqual({ kind: "anomaly-no-vrf" });
  });

  it("treats AwaitingVrf+revealed but zero-tickets as stuck (defensive)", () => {
    const out = decidePrivatePoolAction(
      input({
        state: 1,
        totalTickets: 0n,
        vrfRequest: VRF,
        revealedValue: 99n,
      }),
    );
    expect(out.kind).toBe("stuck");
    if (out.kind === "stuck") {
      expect(out.reason).toMatch(/total_tickets == 0/);
    }
  });

  it("respects custom retryTimeoutSecs override (then recommends retry)", () => {
    const out = decidePrivatePoolAction(
      input({
        state: 1,
        closeTime: 1_000n,
        nowSec: 1_500n,
        vrfRequest: VRF,
        revealedValue: null,
        retryTimeoutSecs: 100n,
      }),
    );
    expect(out).toEqual({ kind: "retry" }); // 1500 > 1000 + 100
  });
});

describe("decidePrivatePoolAction — Resolved", () => {
  it("skips resolved pools (one-shot, no reopen)", () => {
    const out = decidePrivatePoolAction(input({ state: 2 }));
    expect(out).toEqual({ kind: "skip-resolved" });
  });
});
