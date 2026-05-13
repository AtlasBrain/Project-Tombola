# On-Ramp + Swap Implementation Plan (RaaS Plan 2.5)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> ## ⚠️ Amendment (2026-05-13 late session) — READ BEFORE EXECUTING
>
> **Phase A (Privy) is SUPERSEDED.** Phantom Connect replaces Privy as the embedded-wallet provider. Reason: Phantom Connect is free (zero cost vs Privy's $0.05/MAU after 1k), Solana-native, supports Google/Apple/Phantom Login, built-in tx-simulation security. See D-078 in `DESIGN_DECISIONS.md`. The revised Phase A is in the **Amendment** section at the bottom of this file — execute that instead of the original Phase A.
>
> **New Phase E added: Smart Routing across 4 buy paths.** The original plan only covered the "no wallet → card → USDC → swap → buy" path (Path D). Real buyers arrive in four states:
> - **Path A:** Has wallet + has SOL → direct buy (Plan 2 already does this; just routed here)
> - **Path B:** Has wallet + has USDC/USDT → Jupiter swap in-wallet → buy (uses Phase C bundle-tx)
> - **Path C:** Has wallet + zero balance + has SOL elsewhere → "Deposit SOL to this address" panel (no chain interaction)
> - **Path D:** No wallet at all → Phantom Connect + card flow (original plan, now with Phantom Connect instead of Privy)
>
> A `WalletStateDetector` hook + `SmartBuyPanel` orchestrator pick the right path. Spec'd in Phase E in the **Amendment** section.
>
> **Phases B, C, D (Stripe, Jupiter, Bundle tx) are UNCHANGED.** Their wallet-signer integration is provider-agnostic — switching from Privy to Phantom Connect only affects Phase A's connection code.
>
> The original Phase A (Privy) text is **preserved below for traceability**; do NOT execute it.

**Goal:** Add a "Buy ticket with card" flow to the RaaS pool detail page. User taps a button, pays with Apple Pay or card via Stripe Crypto Onramp (USDC output), then signs ONE wallet transaction that atomically swaps USDC→SOL via Jupiter and calls `buy_ticket_public_mode` on the v2 program. Two user-facing steps total: Stripe interaction + one wallet signature.

**Note:** the original plan body below says `buy_ticket_private`. That's pre-Plan-1.5 wording. The on-chain instruction we actually call from this plan is `buy_ticket_public_mode` (added in Plan 1.5 for PublicMode pools). Mental substitution applies throughout.

**Architecture:** Three building blocks layered on top of Plan 2's MVP:
1. **Privy** as the embedded-wallet layer so non-crypto users get a Solana wallet via Google/Apple/email sign-in. Existing wallet-adapter (Phantom) flow remains as a parallel path for crypto-native users.
2. **Stripe Crypto Onramp** widget mounted on the pool detail buy surface. Outputs USDC to the user's wallet (Privy or existing).
3. **Jupiter Swap API** composed with `buy_ticket_private` in a single transaction. USDC→SOL swap and ticket buy atomic; user signs once.

**Tech Stack additions:** `@privy-io/react-auth` (Solana SDK), Stripe Crypto Onramp (web SDK + a Next.js API route for session creation), Jupiter Swap API v6 (free public endpoint for low volume).

**Spec reference:** [docs/superpowers/specs/2026-05-13-raffle-as-a-service-design.md](../specs/2026-05-13-raffle-as-a-service-design.md) — friction-reduction was implied by §9.1 (onboarding wizard for non-crypto users) but on-ramp/swap were not in the original spec. This plan extends the spec; treat it as a v1.5 addition between Plan 2 and Plan 3.

**Prerequisites:**
- Plan 2 substantially complete: at minimum the pool detail page (`/r/[tenant]/pool/[pubkey]`) exists, BuyTicketPrivateButton works for existing wallet users, and v2 program is deployed somewhere reachable.
- A Stripe account with Crypto Onramp enabled (apply via Stripe dashboard; takes 1-3 business days for approval).
- A Privy app ID (sign up at privy.io; free tier covers first 1k MAU).

---

## What this plan does NOT do

- Build the existing Plan 2 features (they're prerequisite, not in scope here).
- Replace the existing wallet-adapter flow. Phantom users keep working unchanged.
- Add fiat off-ramp (winners cashing out winnings to card). Winners still receive SOL on-chain.
- Add multi-currency raffle pools. Pools stay SOL-denominated on-chain.
- Add support for paying with arbitrary tokens (USDT, BONK, etc.). Card → USDC → SOL only. Arbitrary-token swap is Plan 3.
- Handle the case where Stripe sends USDC but the user closes the tab before signing. (Out of scope for v1; user's USDC stays in their wallet, they can buy later or swap to SOL manually.)

---

## File Structure

### Created (new files in `tombola-frontend/`)

```
src/
├── app/
│   ├── api/
│   │   └── r/
│   │       └── stripe/
│   │           ├── session/
│   │           │   └── route.ts                # POST: create Stripe Crypto Onramp session
│   │           └── webhook/
│   │               └── route.ts                # POST: Stripe webhook receiver (optional, for analytics)
│   └── r/
│       └── [tenant]/
│           └── pool/
│               └── [pubkey]/
│                   └── BuyWithCardClient.tsx   # Client component: orchestrates Stripe → swap+buy
├── components/
│   └── raas/
│       ├── BuyWithCardButton.tsx               # The big CTA on the pool page
│       ├── StripeOnrampDialog.tsx              # Wraps Stripe's hosted widget
│       └── ConfirmSwapAndBuyModal.tsx          # The "sign to complete purchase" prompt
├── lib/
│   └── raas/
│       ├── privy.ts                            # Privy provider + helpers
│       ├── stripe-onramp.ts                    # Server-side Stripe Onramp session helpers
│       ├── stripe-onramp.test.ts
│       ├── jupiter-swap.ts                     # Compose Jupiter swap instruction
│       ├── jupiter-swap.test.ts
│       ├── bundle-tx.ts                        # Compose swap + buy into one VersionedTransaction
│       ├── bundle-tx.test.ts
│       └── usdc-mint.ts                        # Constants: USDC mint addresses for mainnet/devnet
└── components/
    └── raas/
        └── WalletWrapper.tsx                   # Wraps Privy + existing wallet-adapter
```

### Modified (additive only)

```
package.json                                    # ADD @privy-io/react-auth + dependencies
.env.local.example                              # ADD STRIPE_SECRET_KEY, STRIPE_ONRAMP_PUBLISHABLE_KEY, NEXT_PUBLIC_PRIVY_APP_ID
src/app/r/[tenant]/pool/[pubkey]/page.tsx       # ADD <BuyWithCardButton /> next to existing buy button (built in Plan 2)
src/components/WalletProviders.tsx              # CONDITIONAL: wrap with PrivyProvider if env var set
```

**Hard constraint preserved:** still zero edits to `src/app/page.tsx`, `src/app/layout.tsx`, other existing Tombola routes, or `vendor/sdk/`. Only Plan-2-created files and `WalletProviders.tsx` get touched.

---

## Phase A — Embedded wallet (Privy)

### Task 1: Install Privy + base configuration

**Files:**
- Modify: `package.json` (add deps)
- Create: `src/lib/raas/privy.ts`

- [ ] **Step 1: Install Privy SDK**

```bash
cd /Users/marwanchahboun/Desktop/tombola-frontend  # or your worktree path
npm install @privy-io/react-auth
```

- [ ] **Step 2: Add env vars**

Add to `.env.local.example`:
```bash
# Privy — get app ID from https://dashboard.privy.io
NEXT_PUBLIC_PRIVY_APP_ID=

# Stripe Crypto Onramp — get keys from https://dashboard.stripe.com
STRIPE_SECRET_KEY=
NEXT_PUBLIC_STRIPE_ONRAMP_PUBLISHABLE_KEY=
```

Tell the engineer: copy `.env.local.example` to `.env.local` and fill in actual keys before testing.

- [ ] **Step 3: Privy helper module**

Create `src/lib/raas/privy.ts`:

```ts
"use client";

import { PrivyProvider as RawPrivyProvider } from "@privy-io/react-auth";
import { toSolanaWalletConnectors } from "@privy-io/react-auth/solana";
import type { ReactNode } from "react";

const APP_ID = process.env.NEXT_PUBLIC_PRIVY_APP_ID ?? "";
const PRIVY_ENABLED = APP_ID.length > 0;

export function PrivyProvider({ children }: { children: ReactNode }) {
  if (!PRIVY_ENABLED) {
    // Privy not configured — fall through to existing wallet-adapter flow.
    return <>{children}</>;
  }

  return (
    <RawPrivyProvider
      appId={APP_ID}
      config={{
        loginMethods: ["email", "google", "apple", "wallet"],
        appearance: {
          theme: "dark",
          accentColor: "#88cfc4",
        },
        solanaClusters: [
          {
            name: "mainnet-beta",
            rpcUrl:
              process.env.NEXT_PUBLIC_SOLANA_RPC_URL ??
              "https://api.mainnet-beta.solana.com",
          },
          {
            name: "devnet",
            rpcUrl: "https://api.devnet.solana.com",
          },
        ],
        externalWallets: {
          solana: { connectors: toSolanaWalletConnectors() },
        },
        embeddedWallets: {
          solana: { createOnLogin: "users-without-wallets" },
        },
      }}
    >
      {children}
    </RawPrivyProvider>
  );
}

export { PRIVY_ENABLED };
```

- [ ] **Step 4: Commit**

```bash
git add package.json package-lock.json src/lib/raas/privy.ts .env.local.example
git commit -m "feat(raas): install Privy + provider config (embedded Solana wallets)"
```

### Task 2: Wrap providers conditionally

**Files:**
- Modify: `src/components/WalletProviders.tsx`

This is the ONE existing-file edit this plan permits. The wrap is conditional: if `NEXT_PUBLIC_PRIVY_APP_ID` is unset, behavior is identical to before (existing flow). If set, Privy wraps the existing wallet-adapter so both work.

- [ ] **Step 1: Read existing structure**

```bash
cat src/components/WalletProviders.tsx | head -50
```

- [ ] **Step 2: Add the conditional Privy wrap**

At the top of the file, after existing imports:
```tsx
import { PrivyProvider } from "@/lib/raas/privy";
```

Wrap the existing `<ConnectionProvider>` ... `</ConnectionProvider>` tree in `<PrivyProvider>`:
```tsx
return (
  <PrivyProvider>
    {/* ...existing ConnectionProvider / WalletProvider / etc. */}
  </PrivyProvider>
);
```

The `PrivyProvider` from `src/lib/raas/privy.ts` is a no-op if `NEXT_PUBLIC_PRIVY_APP_ID` is unset. Existing users see zero behavior change until you set the env var.

- [ ] **Step 3: Verify TS + lint still clean**

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run lint 2>&1 | tail -5
```

- [ ] **Step 4: Smoke test (without Privy env)**

```bash
npm run dev
# Visit existing /pool/[type]/[round] (a normal Tombola pool, not RaaS)
# Verify wallet-adapter modal still appears for Phantom etc.
# No behavior should differ from main.
```

- [ ] **Step 5: Smoke test (with Privy env)**

Add `NEXT_PUBLIC_PRIVY_APP_ID=<your-id>` to `.env.local`. Restart dev server. Visit any page.
- Verify a Privy "Connect with Google/Apple/email/wallet" option appears (either via Privy's own modal trigger or alongside the existing wallet button).

- [ ] **Step 6: Commit**

```bash
git add src/components/WalletProviders.tsx
git commit -m "feat(raas): conditionally wrap providers with Privy (no-op if env unset)"
```

---

## Phase B — Stripe Crypto Onramp

### Task 3: USDC mint constants

**Files:**
- Create: `src/lib/raas/usdc-mint.ts`

- [ ] **Step 1: Write**

```ts
// USDC SPL mint addresses on Solana.
// https://developers.circle.com/stablecoins/docs/usdc-on-main-networks

export const USDC_MINT_MAINNET = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
export const USDC_MINT_DEVNET = "4zMMC9srt5Ri5X14GAgXhaHii3GnPAEERYPJgZJDncDU";

export function usdcMintFor(rpcUrl: string): string {
  if (rpcUrl.includes("devnet")) return USDC_MINT_DEVNET;
  return USDC_MINT_MAINNET;
}
```

- [ ] **Step 2: Commit**

```bash
git add src/lib/raas/usdc-mint.ts
git commit -m "feat(raas): USDC mint constants (mainnet + devnet)"
```

### Task 4: Stripe Onramp session API (TDD)

**Files:**
- Create: `src/lib/raas/stripe-onramp.ts`
- Create: `src/lib/raas/stripe-onramp.test.ts`
- Create: `src/app/api/r/stripe/session/route.ts`

Stripe Crypto Onramp requires a server-side session creation step (using your secret key) before the client can mount the widget. The session ties the upcoming payment to a destination wallet and amount.

Stripe Crypto Onramp docs: https://docs.stripe.com/crypto/onramp

- [ ] **Step 1: Failing test for server helper**

```ts
// src/lib/raas/stripe-onramp.test.ts
import { describe, it, expect, vi, beforeEach } from "vitest";
import { createOnrampSession } from "./stripe-onramp.js";

const mockCreate = vi.fn();
vi.mock("stripe", () => {
  return {
    default: vi.fn().mockImplementation(() => ({
      crypto: {
        onrampSessions: {
          create: mockCreate,
        },
      },
    })),
  };
});

beforeEach(() => {
  mockCreate.mockReset();
});

describe("createOnrampSession", () => {
  it("creates a session with USDC + Solana destination", async () => {
    mockCreate.mockResolvedValueOnce({
      id: "cos_test_123",
      client_secret: "cos_secret_xyz",
      transaction_details: { destination_currency: "usdc", destination_network: "solana" },
    });
    const session = await createOnrampSession({
      walletAddress: "11111111111111111111111111111111",
      amountUsd: 10,
      cluster: "mainnet-beta",
    });
    expect(session.id).toBe("cos_test_123");
    expect(session.client_secret).toBe("cos_secret_xyz");
    expect(mockCreate).toHaveBeenCalledWith(
      expect.objectContaining({
        wallet_addresses: expect.objectContaining({ solana: "11111111111111111111111111111111" }),
        source_currency: "usd",
        destination_currencies: ["usdc"],
        destination_networks: ["solana"],
        source_amount: "10",
      }),
    );
  });

  it("rejects invalid Solana addresses early", async () => {
    await expect(
      createOnrampSession({
        walletAddress: "not-a-base58-address",
        amountUsd: 10,
        cluster: "mainnet-beta",
      }),
    ).rejects.toThrow(/invalid wallet/i);
  });
});
```

- [ ] **Step 2: Run — FAIL**

```bash
npx vitest run src/lib/raas/stripe-onramp.test.ts 2>&1 | tail -10
```

- [ ] **Step 3: Implement**

First install Stripe Node SDK:
```bash
npm install stripe
```

Then `src/lib/raas/stripe-onramp.ts`:

```ts
import "server-only";
import Stripe from "stripe";

const stripeKey = process.env.STRIPE_SECRET_KEY;
if (!stripeKey) {
  // Lazy-throw: only crash when actually called, so dev builds without the key still compile.
}

function getStripe(): Stripe {
  if (!stripeKey) throw new Error("STRIPE_SECRET_KEY not set");
  return new Stripe(stripeKey, { apiVersion: "2024-12-18.acacia" as Stripe.LatestApiVersion });
}

// Base58 charset, 32-44 chars typical for Solana addresses.
const SOLANA_ADDR_RE = /^[1-9A-HJ-NP-Za-km-z]{32,44}$/;

export interface CreateOnrampInput {
  walletAddress: string;
  amountUsd: number;
  cluster: "mainnet-beta" | "devnet";
}

export interface OnrampSession {
  id: string;
  client_secret: string;
}

export async function createOnrampSession(input: CreateOnrampInput): Promise<OnrampSession> {
  if (!SOLANA_ADDR_RE.test(input.walletAddress)) {
    throw new Error(`invalid wallet address: ${input.walletAddress}`);
  }
  if (input.amountUsd < 1 || input.amountUsd > 10_000) {
    throw new Error(`amount out of range: ${input.amountUsd}`);
  }

  const stripe = getStripe();
  const session = await (stripe as unknown as {
    crypto: {
      onrampSessions: {
        create: (params: Record<string, unknown>) => Promise<{ id: string; client_secret: string }>;
      };
    };
  }).crypto.onrampSessions.create({
    wallet_addresses: { solana: input.walletAddress },
    source_currency: "usd",
    destination_currencies: ["usdc"],
    destination_networks: ["solana"],
    source_amount: String(input.amountUsd),
    // Note: Stripe Crypto Onramp does NOT support specifying devnet vs mainnet
    // directly via API — the network is "solana" and Stripe routes to
    // mainnet for real transactions. For dev/test, use Stripe test mode
    // (test-mode keys); transactions remain simulated and won't actually
    // settle on-chain. Devnet testing requires their separate Test Mode flow.
  });

  return {
    id: session.id,
    client_secret: session.client_secret,
  };
}
```

Note: the `crypto.onrampSessions` API surface has been stable in Stripe's Crypto Onramp public release. If the type definitions in `stripe` Node SDK lag behind, cast as above. Verify the exact API at the time of implementation; Stripe may update the typed surface.

- [ ] **Step 4: Run tests — GREEN**

```bash
npx vitest run src/lib/raas/stripe-onramp.test.ts 2>&1 | tail -10
```

- [ ] **Step 5: API route**

`src/app/api/r/stripe/session/route.ts`:

```ts
import { NextResponse } from "next/server";
import { createOnrampSession } from "@/lib/raas/stripe-onramp";

export async function POST(request: Request) {
  let body: Record<string, unknown>;
  try {
    body = await request.json();
  } catch {
    return NextResponse.json({ error: "invalid_json" }, { status: 400 });
  }

  const walletAddress = body.walletAddress;
  const amountUsd = body.amountUsd;
  const cluster = body.cluster ?? "mainnet-beta";

  if (typeof walletAddress !== "string" || typeof amountUsd !== "number") {
    return NextResponse.json({ error: "missing_fields" }, { status: 400 });
  }
  if (cluster !== "mainnet-beta" && cluster !== "devnet") {
    return NextResponse.json({ error: "invalid_cluster" }, { status: 400 });
  }

  try {
    const session = await createOnrampSession({
      walletAddress,
      amountUsd,
      cluster,
    });
    return NextResponse.json({ session });
  } catch (e) {
    const msg = e instanceof Error ? e.message : String(e);
    return NextResponse.json({ error: "stripe_error", detail: msg }, { status: 500 });
  }
}
```

- [ ] **Step 6: Commit**

```bash
git add src/lib/raas/stripe-onramp.ts src/lib/raas/stripe-onramp.test.ts src/app/api/r/stripe/session/route.ts package.json package-lock.json
git commit -m "feat(raas): Stripe Crypto Onramp session creation + API route"
```

### Task 5: Stripe Onramp dialog UI

**Files:**
- Create: `src/components/raas/StripeOnrampDialog.tsx`

Stripe Crypto Onramp provides a JS SDK for mounting the widget. Two approaches:
- **Hosted page** — redirect to Stripe's URL, return via callback. Simpler, but breaks the in-page flow.
- **Embedded modal** — mount Stripe's iframe in your page. More integrated UX.

Use the embedded modal.

- [ ] **Step 1: Install Stripe JS**

```bash
npm install @stripe/crypto @stripe/stripe-js
```

(`@stripe/crypto` is the Crypto Onramp module; loads on top of `@stripe/stripe-js`.)

- [ ] **Step 2: Component**

```tsx
// src/components/raas/StripeOnrampDialog.tsx
"use client";

import { useEffect, useRef, useState } from "react";
import { loadStripeOnramp } from "@stripe/crypto";

const PUBLISHABLE_KEY = process.env.NEXT_PUBLIC_STRIPE_ONRAMP_PUBLISHABLE_KEY ?? "";

export interface StripeOnrampDialogProps {
  open: boolean;
  walletAddress: string;
  amountUsd: number;
  cluster: "mainnet-beta" | "devnet";
  onComplete: () => void;
  onCancel: () => void;
  onError: (err: string) => void;
}

export function StripeOnrampDialog({
  open,
  walletAddress,
  amountUsd,
  cluster,
  onComplete,
  onCancel,
  onError,
}: StripeOnrampDialogProps) {
  const mountRef = useRef<HTMLDivElement | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!open) return;
    if (!PUBLISHABLE_KEY) {
      onError("Stripe Onramp not configured (NEXT_PUBLIC_STRIPE_ONRAMP_PUBLISHABLE_KEY missing)");
      return;
    }
    let cancelled = false;

    (async () => {
      setLoading(true);
      try {
        // 1) Get a session secret from our API.
        const res = await fetch("/api/r/stripe/session", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ walletAddress, amountUsd, cluster }),
        });
        if (!res.ok) {
          const body = await res.json().catch(() => ({}));
          throw new Error(body.detail ?? body.error ?? "session_create_failed");
        }
        const { session } = (await res.json()) as {
          session: { id: string; client_secret: string };
        };

        if (cancelled) return;

        // 2) Mount the Stripe Onramp UI.
        const stripeOnramp = await loadStripeOnramp(PUBLISHABLE_KEY);
        if (!stripeOnramp) throw new Error("Stripe Onramp SDK failed to load");

        const onramp = stripeOnramp.createSession({ clientSecret: session.client_secret });
        if (mountRef.current) {
          onramp.mount(mountRef.current);
          onramp.addEventListener("onramp_session_updated", (event) => {
            // Stripe's session status: 'initialized' | 'rejected' | 'requires_payment' | 'fulfillment_processing' | 'fulfillment_complete'
            const status = (event as unknown as { payload: { session: { status: string } } }).payload.session.status;
            if (status === "fulfillment_complete") {
              onComplete();
            } else if (status === "rejected") {
              onCancel();
            }
          });
        }
      } catch (e) {
        const msg = e instanceof Error ? e.message : String(e);
        if (!cancelled) onError(msg);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();

    return () => {
      cancelled = true;
      if (mountRef.current) mountRef.current.innerHTML = "";
    };
  }, [open, walletAddress, amountUsd, cluster, onComplete, onCancel, onError]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 bg-black/70 backdrop-blur-sm flex items-center justify-center z-50"
      onClick={onCancel}
    >
      <div
        className="bg-neutral-900 rounded-xl border border-white/10 p-6 max-w-md w-full mx-4"
        onClick={(e) => e.stopPropagation()}
      >
        <h3 className="text-lg font-semibold mb-4">Pay with card</h3>
        {loading && <p className="text-sm opacity-60">Loading payment widget…</p>}
        <div ref={mountRef} className="min-h-[400px]" />
        <button
          onClick={onCancel}
          className="mt-4 text-sm opacity-70 hover:opacity-100 underline"
        >
          Cancel
        </button>
      </div>
    </div>
  );
}
```

- [ ] **Step 3: Commit**

```bash
git add src/components/raas/StripeOnrampDialog.tsx package.json package-lock.json
git commit -m "feat(raas): Stripe Onramp dialog component (embedded widget)"
```

---

## Phase C — Jupiter swap

### Task 6: Jupiter swap helper (TDD)

**Files:**
- Create: `src/lib/raas/jupiter-swap.ts`
- Create: `src/lib/raas/jupiter-swap.test.ts`

Jupiter Swap API v6 docs: https://station.jup.ag/docs/swap-api/get-quote

Two endpoints used:
- `GET /quote` — returns a quote for a swap (in/out amounts, route, price impact)
- `POST /swap-instructions` — returns Solana instructions to execute the swap (so we can compose them with our `buy_ticket_private` ix)

We use the instructions endpoint (not the full-tx endpoint) so we can bundle.

- [ ] **Step 1: Failing test**

```ts
// src/lib/raas/jupiter-swap.test.ts
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { getSwapQuote, getSwapInstructions } from "./jupiter-swap.js";

const fetchMock = vi.fn();

beforeEach(() => {
  vi.stubGlobal("fetch", fetchMock);
});
afterEach(() => {
  fetchMock.mockReset();
  vi.unstubAllGlobals();
});

describe("getSwapQuote", () => {
  it("calls Jupiter v6 /quote with correct params", async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      json: async () => ({
        inputMint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
        outputMint: "So11111111111111111111111111111111111111112",
        inAmount: "10000000",
        outAmount: "70000000",
        otherAmountThreshold: "69300000",
        swapMode: "ExactIn",
        slippageBps: 100,
        priceImpactPct: "0.05",
        routePlan: [],
      }),
    });

    const quote = await getSwapQuote({
      inputMint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
      outputMint: "So11111111111111111111111111111111111111112",
      amount: "10000000",
      slippageBps: 100,
    });

    expect(quote.outAmount).toBe("70000000");
    expect(fetchMock).toHaveBeenCalledWith(
      expect.stringMatching(/quote\?/),
      expect.anything(),
    );
  });

  it("throws on non-200 response", async () => {
    fetchMock.mockResolvedValueOnce({
      ok: false,
      status: 500,
      text: async () => "internal",
    });
    await expect(
      getSwapQuote({
        inputMint: "x",
        outputMint: "y",
        amount: "1",
        slippageBps: 50,
      }),
    ).rejects.toThrow(/quote failed/i);
  });
});

describe("getSwapInstructions", () => {
  it("posts to /swap-instructions with quote + user", async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      json: async () => ({
        computeBudgetInstructions: [],
        setupInstructions: [],
        swapInstruction: {
          programId: "JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4",
          accounts: [],
          data: "base64data",
        },
        cleanupInstruction: null,
        addressLookupTableAddresses: [],
      }),
    });

    const ixs = await getSwapInstructions({
      quote: { outAmount: "70000000" } as unknown as Awaited<ReturnType<typeof getSwapQuote>>,
      userPublicKey: "11111111111111111111111111111111",
    });

    expect(ixs.swapInstruction).toBeDefined();
    expect(ixs.swapInstruction?.programId).toMatch(/JUP/);
  });
});
```

- [ ] **Step 2: Run — FAIL**

```bash
npx vitest run src/lib/raas/jupiter-swap.test.ts 2>&1 | tail -10
```

- [ ] **Step 3: Implement**

```ts
// src/lib/raas/jupiter-swap.ts
// Wrappers around Jupiter Swap API v6 public endpoint.
// Docs: https://station.jup.ag/docs/swap-api/get-quote

const JUPITER_BASE = "https://quote-api.jup.ag/v6";

export interface QuoteInput {
  inputMint: string;
  outputMint: string;
  amount: string;          // raw amount in smallest units
  slippageBps: number;     // e.g. 100 = 1%
}

export interface SwapQuote {
  inputMint: string;
  outputMint: string;
  inAmount: string;
  outAmount: string;
  otherAmountThreshold: string;
  swapMode: "ExactIn" | "ExactOut";
  slippageBps: number;
  priceImpactPct: string;
  routePlan: unknown[];
  contextSlot?: number;
}

export async function getSwapQuote(input: QuoteInput): Promise<SwapQuote> {
  const url = new URL(`${JUPITER_BASE}/quote`);
  url.searchParams.set("inputMint", input.inputMint);
  url.searchParams.set("outputMint", input.outputMint);
  url.searchParams.set("amount", input.amount);
  url.searchParams.set("slippageBps", String(input.slippageBps));

  const res = await fetch(url.toString(), { cache: "no-store" });
  if (!res.ok) {
    throw new Error(`quote failed: ${res.status} ${await res.text()}`);
  }
  return (await res.json()) as SwapQuote;
}

export interface SwapInstructionsInput {
  quote: SwapQuote;
  userPublicKey: string;
}

export interface RawIx {
  programId: string;
  accounts: Array<{ pubkey: string; isSigner: boolean; isWritable: boolean }>;
  data: string;            // base64
}

export interface SwapInstructionsResponse {
  computeBudgetInstructions: RawIx[];
  setupInstructions: RawIx[];
  swapInstruction: RawIx;
  cleanupInstruction: RawIx | null;
  addressLookupTableAddresses: string[];
}

export async function getSwapInstructions(input: SwapInstructionsInput): Promise<SwapInstructionsResponse> {
  const res = await fetch(`${JUPITER_BASE}/swap-instructions`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      quoteResponse: input.quote,
      userPublicKey: input.userPublicKey,
      wrapAndUnwrapSol: true,
      asLegacyTransaction: false,
      useSharedAccounts: true,
    }),
    cache: "no-store",
  });
  if (!res.ok) {
    throw new Error(`swap-instructions failed: ${res.status} ${await res.text()}`);
  }
  return (await res.json()) as SwapInstructionsResponse;
}
```

- [ ] **Step 4: Run tests — GREEN**

```bash
npx vitest run src/lib/raas/jupiter-swap.test.ts 2>&1 | tail -10
```

- [ ] **Step 5: Commit**

```bash
git add src/lib/raas/jupiter-swap.ts src/lib/raas/jupiter-swap.test.ts
git commit -m "feat(raas): Jupiter v6 swap quote + instructions helpers"
```

### Task 7: Bundle swap + buy into single transaction (TDD)

**Files:**
- Create: `src/lib/raas/bundle-tx.ts`
- Create: `src/lib/raas/bundle-tx.test.ts`

The critical compose step. We turn the raw Jupiter instructions into web3.js `TransactionInstruction`s, prepend them to the `buy_ticket_private` instruction, build a `VersionedTransaction` with the Jupiter-supplied address lookup tables, and return it signed-but-not-submitted (the caller does the wallet prompt + submit).

- [ ] **Step 1: Failing test**

```ts
// src/lib/raas/bundle-tx.test.ts
import { describe, it, expect } from "vitest";
import { rawIxToWeb3 } from "./bundle-tx.js";

describe("rawIxToWeb3", () => {
  it("decodes a Jupiter raw ix to a TransactionInstruction", () => {
    const raw = {
      programId: "JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4",
      accounts: [
        {
          pubkey: "11111111111111111111111111111111",
          isSigner: false,
          isWritable: false,
        },
      ],
      data: Buffer.from([1, 2, 3, 4]).toString("base64"),
    };
    const ix = rawIxToWeb3(raw);
    expect(ix.programId.toBase58()).toBe("JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4");
    expect(ix.keys).toHaveLength(1);
    expect(ix.data).toEqual(Buffer.from([1, 2, 3, 4]));
  });
});
```

- [ ] **Step 2: Run — FAIL**

```bash
npx vitest run src/lib/raas/bundle-tx.test.ts 2>&1 | tail -10
```

- [ ] **Step 3: Implement**

```ts
// src/lib/raas/bundle-tx.ts
import {
  Connection,
  PublicKey,
  TransactionInstruction,
  TransactionMessage,
  VersionedTransaction,
  AddressLookupTableAccount,
} from "@solana/web3.js";
import type { RawIx, SwapInstructionsResponse } from "./jupiter-swap.js";

export function rawIxToWeb3(raw: RawIx): TransactionInstruction {
  return new TransactionInstruction({
    programId: new PublicKey(raw.programId),
    keys: raw.accounts.map((a) => ({
      pubkey: new PublicKey(a.pubkey),
      isSigner: a.isSigner,
      isWritable: a.isWritable,
    })),
    data: Buffer.from(raw.data, "base64"),
  });
}

export interface BuildBundleInput {
  connection: Connection;
  payer: PublicKey;
  swapInstructions: SwapInstructionsResponse;
  buyInstruction: TransactionInstruction;
}

/**
 * Builds a VersionedTransaction containing:
 *   [compute budget ixs] + [setup ixs] + [swap ix] + [cleanup ix?] + [buy_ticket_private]
 *
 * Uses Jupiter's recommended address lookup tables to keep tx size under
 * Solana's 1232-byte cap.
 */
export async function buildSwapAndBuyTx({
  connection,
  payer,
  swapInstructions,
  buyInstruction,
}: BuildBundleInput): Promise<VersionedTransaction> {
  const allIxs: TransactionInstruction[] = [];

  for (const ix of swapInstructions.computeBudgetInstructions) allIxs.push(rawIxToWeb3(ix));
  for (const ix of swapInstructions.setupInstructions) allIxs.push(rawIxToWeb3(ix));
  allIxs.push(rawIxToWeb3(swapInstructions.swapInstruction));
  if (swapInstructions.cleanupInstruction) {
    allIxs.push(rawIxToWeb3(swapInstructions.cleanupInstruction));
  }
  allIxs.push(buyInstruction);

  // Fetch ALTs Jupiter recommended.
  const altKeys = swapInstructions.addressLookupTableAddresses.map((s) => new PublicKey(s));
  const altAccounts: AddressLookupTableAccount[] = [];
  for (const key of altKeys) {
    const info = await connection.getAddressLookupTable(key);
    if (info.value) altAccounts.push(info.value);
  }

  const { blockhash } = await connection.getLatestBlockhash();
  const messageV0 = new TransactionMessage({
    payerKey: payer,
    recentBlockhash: blockhash,
    instructions: allIxs,
  }).compileToV0Message(altAccounts);

  return new VersionedTransaction(messageV0);
}
```

- [ ] **Step 4: Run tests — GREEN**

```bash
npx vitest run src/lib/raas/bundle-tx.test.ts 2>&1 | tail -10
```

- [ ] **Step 5: Commit**

```bash
git add src/lib/raas/bundle-tx.ts src/lib/raas/bundle-tx.test.ts
git commit -m "feat(raas): bundle Jupiter swap + buy_ticket_private into one VersionedTransaction"
```

---

## Phase D — Orchestration UI

### Task 8: BuyWithCardButton + orchestrator client component

**Files:**
- Create: `src/components/raas/BuyWithCardButton.tsx`
- Create: `src/components/raas/ConfirmSwapAndBuyModal.tsx`

The full user flow lives in the BuyWithCardButton. Internal state machine:
```
idle → input_amount → stripe_open → waiting_for_usdc → ready_to_sign → submitting → done
                                                     ↑                          ↓
                                                     └── error ────────────────┘
```

- [ ] **Step 1: BuyWithCardButton component**

```tsx
// src/components/raas/BuyWithCardButton.tsx
"use client";

import { useState, useCallback } from "react";
import { useWallet } from "@solana/wallet-adapter-react";
import { Connection, PublicKey, type TransactionInstruction } from "@solana/web3.js";
import { StripeOnrampDialog } from "./StripeOnrampDialog";
import { ConfirmSwapAndBuyModal } from "./ConfirmSwapAndBuyModal";
import { getSwapQuote, getSwapInstructions } from "@/lib/raas/jupiter-swap";
import { buildSwapAndBuyTx } from "@/lib/raas/bundle-tx";
import { USDC_MINT_MAINNET, USDC_MINT_DEVNET, usdcMintFor } from "@/lib/raas/usdc-mint";

const SOL_MINT = "So11111111111111111111111111111111111111112";
const LAMPORTS_PER_SOL = 1_000_000_000n;
const USDC_DECIMALS = 6;

type Phase =
  | "idle"
  | "stripe_open"
  | "waiting_for_usdc"
  | "ready_to_sign"
  | "submitting"
  | "done"
  | "error";

interface Props {
  poolPubkey: string;
  ticketPriceLamports: bigint;
  quantity: number;
  tenantPrimaryColor: string;
  /**
   * Pre-built buy_ticket_private instruction for the given (pool, buyer, quantity).
   * Caller provides this; component doesn't construct it — keeps the wallet-bridge
   * details out of this component.
   */
  buildBuyInstruction: (signer: PublicKey) => Promise<TransactionInstruction>;
}

export function BuyWithCardButton({
  poolPubkey,
  ticketPriceLamports,
  quantity,
  tenantPrimaryColor,
  buildBuyInstruction,
}: Props) {
  const { publicKey, signTransaction } = useWallet();
  const [phase, setPhase] = useState<Phase>("idle");
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  // Calculate USDC needed: convert ticket price to USD, then over-fund by 5%
  // to absorb swap slippage. Need a SOL/USD price feed for accuracy; for now
  // we hard-code an estimate slot. Production: pull from CoinGecko or Pyth.
  const totalCostLamports = ticketPriceLamports * BigInt(quantity);
  const totalCostSol = Number(totalCostLamports) / Number(LAMPORTS_PER_SOL);
  const SOL_USD_ESTIMATE = 200; // overridable via a server-side price fetch (Task 9)
  const usdcNeeded = Math.ceil(totalCostSol * SOL_USD_ESTIMATE * 1.05); // +5% slippage buffer
  const usdcAtomic = BigInt(usdcNeeded) * 10n ** BigInt(USDC_DECIMALS);

  const cluster = (process.env.NEXT_PUBLIC_SOLANA_RPC_URL ?? "").includes("devnet")
    ? "devnet"
    : "mainnet-beta";

  const handleStripeComplete = useCallback(() => {
    setPhase("waiting_for_usdc");
  }, []);

  const handleStripeCancel = useCallback(() => {
    setPhase("idle");
  }, []);

  const handleStripeError = useCallback((msg: string) => {
    setErrorMsg(msg);
    setPhase("error");
  }, []);

  // After Stripe confirms, poll for USDC arrival in user's wallet.
  // Detection: getTokenAccountBalance for USDC ATA of user's wallet.
  // (Implementation: see step "USDC arrival polling" below — moved into ConfirmSwapAndBuyModal.)

  const onClick = () => {
    setErrorMsg(null);
    if (!publicKey) {
      setErrorMsg("Connect a wallet first (or sign in with Google/Apple if Privy is configured).");
      setPhase("error");
      return;
    }
    setPhase("stripe_open");
  };

  return (
    <>
      <button
        onClick={onClick}
        disabled={!publicKey || phase !== "idle"}
        className="w-full px-4 py-3 rounded-md font-semibold disabled:opacity-30"
        style={{ background: tenantPrimaryColor, color: "#000" }}
      >
        {phase === "idle" && `Buy with card (≈ $${usdcNeeded})`}
        {phase === "stripe_open" && "Paying with card…"}
        {phase === "waiting_for_usdc" && "Waiting for funds…"}
        {phase === "ready_to_sign" && "Sign to confirm purchase"}
        {phase === "submitting" && "Confirming on-chain…"}
        {phase === "done" && "✓ Ticket purchased"}
        {phase === "error" && "Try again"}
      </button>

      {errorMsg && (
        <p className="mt-2 text-sm text-red-300">{errorMsg}</p>
      )}

      <StripeOnrampDialog
        open={phase === "stripe_open"}
        walletAddress={publicKey?.toBase58() ?? ""}
        amountUsd={usdcNeeded}
        cluster={cluster}
        onComplete={handleStripeComplete}
        onCancel={handleStripeCancel}
        onError={handleStripeError}
      />

      {(phase === "waiting_for_usdc" || phase === "ready_to_sign" || phase === "submitting") && publicKey && signTransaction && (
        <ConfirmSwapAndBuyModal
          phase={phase}
          setPhase={setPhase}
          setError={(m) => { setErrorMsg(m); setPhase("error"); }}
          buyer={publicKey}
          signTransaction={signTransaction}
          usdcAtomicNeeded={usdcAtomic}
          totalCostLamports={totalCostLamports}
          buildBuyInstruction={buildBuyInstruction}
          cluster={cluster}
        />
      )}
    </>
  );
}
```

- [ ] **Step 2: ConfirmSwapAndBuyModal**

```tsx
// src/components/raas/ConfirmSwapAndBuyModal.tsx
"use client";

import { useEffect, useRef, useState } from "react";
import {
  Connection,
  PublicKey,
  type Transaction,
  type TransactionInstruction,
  type VersionedTransaction,
} from "@solana/web3.js";
import { getSwapQuote, getSwapInstructions } from "@/lib/raas/jupiter-swap";
import { buildSwapAndBuyTx } from "@/lib/raas/bundle-tx";
import { USDC_MINT_MAINNET, USDC_MINT_DEVNET } from "@/lib/raas/usdc-mint";
import {
  getAssociatedTokenAddressSync,
  getAccount as getTokenAccount,
} from "@solana/spl-token"; // if not installed: `npm install @solana/spl-token`

const SOL_MINT = "So11111111111111111111111111111111111111112";

type Phase = "waiting_for_usdc" | "ready_to_sign" | "submitting";

interface Props {
  phase: Phase;
  setPhase: (p: "idle" | "waiting_for_usdc" | "ready_to_sign" | "submitting" | "done") => void;
  setError: (msg: string) => void;
  buyer: PublicKey;
  signTransaction: <T extends Transaction | VersionedTransaction>(tx: T) => Promise<T>;
  usdcAtomicNeeded: bigint;
  totalCostLamports: bigint;
  buildBuyInstruction: (signer: PublicKey) => Promise<TransactionInstruction>;
  cluster: "mainnet-beta" | "devnet";
}

export function ConfirmSwapAndBuyModal({
  phase,
  setPhase,
  setError,
  buyer,
  signTransaction,
  usdcAtomicNeeded,
  totalCostLamports,
  buildBuyInstruction,
  cluster,
}: Props) {
  const rpcUrl =
    process.env.NEXT_PUBLIC_SOLANA_RPC_URL ??
    (cluster === "devnet"
      ? "https://api.devnet.solana.com"
      : "https://api.mainnet-beta.solana.com");
  const usdcMint = cluster === "devnet" ? USDC_MINT_DEVNET : USDC_MINT_MAINNET;
  const conn = useRef(new Connection(rpcUrl, "confirmed"));

  // Poll for USDC arrival.
  useEffect(() => {
    if (phase !== "waiting_for_usdc") return;
    let cancelled = false;
    const usdcAta = getAssociatedTokenAddressSync(new PublicKey(usdcMint), buyer);

    const poll = async () => {
      if (cancelled) return;
      try {
        const acc = await getTokenAccount(conn.current, usdcAta);
        if (acc.amount >= usdcAtomicNeeded) {
          setPhase("ready_to_sign");
          return;
        }
      } catch {
        // ATA may not exist yet — keep polling.
      }
      setTimeout(poll, 3000);
    };
    poll();

    return () => {
      cancelled = true;
    };
  }, [phase, buyer, usdcMint, usdcAtomicNeeded, setPhase]);

  // When phase becomes ready_to_sign, build + sign + submit.
  useEffect(() => {
    if (phase !== "ready_to_sign") return;
    let cancelled = false;

    (async () => {
      try {
        setPhase("submitting");

        // 1) Get a Jupiter quote: USDC → SOL, ExactOut so we receive exactly totalCostLamports.
        // Jupiter ExactOut: set swapMode=ExactOut, amount=outputAmount.
        // BUT: ExactOut requires Pro tier on some routes. Safer: ExactIn with a
        // computed input amount + a slippage tolerance, and budget the buffer.
        // For MVP we use ExactIn on usdcAtomicNeeded and accept that we'll end
        // up with slightly more SOL than needed; the excess stays in the user's
        // wallet.
        const quote = await getSwapQuote({
          inputMint: usdcMint,
          outputMint: SOL_MINT,
          amount: usdcAtomicNeeded.toString(),
          slippageBps: 100, // 1% — generous for liquid SOL/USDC market
        });

        // 2) Get swap instructions.
        const swapIxs = await getSwapInstructions({
          quote,
          userPublicKey: buyer.toBase58(),
        });

        // 3) Build the buy instruction.
        const buyIx = await buildBuyInstruction(buyer);

        // 4) Bundle everything into one VersionedTransaction.
        const tx = await buildSwapAndBuyTx({
          connection: conn.current,
          payer: buyer,
          swapInstructions: swapIxs,
          buyInstruction: buyIx,
        });

        // 5) Sign + submit.
        const signed = await signTransaction(tx);
        const sig = await conn.current.sendRawTransaction((signed as VersionedTransaction).serialize(), {
          skipPreflight: false,
          maxRetries: 3,
        });
        await conn.current.confirmTransaction(sig, "confirmed");

        if (!cancelled) {
          setPhase("done");
        }
      } catch (e) {
        if (!cancelled) {
          setError(e instanceof Error ? e.message : String(e));
        }
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [phase, buyer, signTransaction, setPhase, setError, usdcAtomicNeeded, usdcMint, buildBuyInstruction]);

  return (
    <div className="fixed inset-0 bg-black/70 backdrop-blur-sm flex items-center justify-center z-50">
      <div className="bg-neutral-900 rounded-xl border border-white/10 p-6 max-w-md w-full mx-4 space-y-4">
        <h3 className="text-lg font-semibold">
          {phase === "waiting_for_usdc" && "Waiting for funds…"}
          {phase === "ready_to_sign" && "Confirming purchase"}
          {phase === "submitting" && "Confirming on-chain…"}
        </h3>
        <p className="text-sm opacity-70">
          {phase === "waiting_for_usdc" &&
            "Stripe is processing your payment. Funds should arrive within 30 seconds."}
          {phase === "ready_to_sign" &&
            "Sign in your wallet to swap USDC → SOL and buy your ticket. One signature for both."}
          {phase === "submitting" && "Submitting the transaction…"}
        </p>
      </div>
    </div>
  );
}
```

- [ ] **Step 3: Install spl-token if missing**

```bash
npm install @solana/spl-token
```

- [ ] **Step 4: Commit**

```bash
git add src/components/raas/BuyWithCardButton.tsx src/components/raas/ConfirmSwapAndBuyModal.tsx package.json package-lock.json
git commit -m "feat(raas): BuyWithCardButton + ConfirmSwapAndBuyModal — full orchestration"
```

### Task 9: Live SOL/USD price feed

**Files:**
- Modify: `src/lib/raas/sol-usd.ts` (created in Plan 2 Task 11)

If Plan 2 hasn't shipped yet, create this file. The Plan 2 version was server-only with `next: { revalidate: 60 }`. We need a client-accessible version for the buy button to compute USDC needed.

- [ ] **Step 1: Add a client-side API route**

Create `src/app/api/r/sol-usd/route.ts`:

```ts
import { NextResponse } from "next/server";
import { getSolUsd } from "@/lib/raas/sol-usd";

export const revalidate = 60;

export async function GET() {
  const price = await getSolUsd();
  return NextResponse.json({ price });
}
```

- [ ] **Step 2: Wire BuyWithCardButton to use it**

Replace the `SOL_USD_ESTIMATE = 200` hardcode with a fetch on mount:

```tsx
const [solUsd, setSolUsd] = useState<number | null>(null);
useEffect(() => {
  fetch("/api/r/sol-usd").then(r => r.json()).then(b => setSolUsd(b.price)).catch(() => setSolUsd(150));
}, []);

const usdcNeeded = solUsd ? Math.ceil(totalCostSol * solUsd * 1.05) : 0;
```

Disable the button while `solUsd === null`.

- [ ] **Step 3: Commit**

```bash
git add src/app/api/r/sol-usd/route.ts src/components/raas/BuyWithCardButton.tsx
git commit -m "feat(raas): live SOL/USD price for accurate USDC sizing"
```

---

## Phase E — Wire into pool page + integration test

### Task 10: Add BuyWithCardButton to pool detail page

**Files:**
- Modify: `src/app/r/[tenant]/pool/[pubkey]/page.tsx` (a Plan-2-created file — editable)

The pool page (built in Plan 2) currently has a `<BrandedBuyButton>` (regular wallet flow). Add the card option alongside it.

- [ ] **Step 1: Edit the pool page**

Inside the JSX where `<BrandedBuyButton>` is rendered, add the card alternative:

```tsx
{pool.state === "Open" && remainingMs > 0 && (
  <div className="space-y-3">
    <BrandedBuyButton
      poolPubkey={pubkey}
      ticketPriceLamports={pool.ticket_price_lamports}
      tenantPrimaryColor={tenant.branding.primary_color}
    />

    <div className="text-center text-xs opacity-50">— or —</div>

    <BuyWithCardButton
      poolPubkey={pubkey}
      ticketPriceLamports={BigInt(pool.ticket_price_lamports)}
      quantity={1}
      tenantPrimaryColor={tenant.branding.primary_color}
      buildBuyInstruction={async (signer) => {
        // Build the same web3.js TransactionInstruction the wallet-adapter path uses.
        // The implementer must extract this from BrandedBuyButton / kit-to-web3
        // into a reusable function. See Plan 2 Task 12 — same pattern.
        throw new Error("STUB: extract buy_ticket_private instruction builder into a shared helper");
      }}
    />
  </div>
)}
```

- [ ] **Step 2: Extract the buy-instruction builder into a shared helper**

The "STUB" above is a real piece of work. Refactor:
1. The on-chain instruction-building logic currently inside `BrandedBuyButton.tsx` (or wherever it lives — Plan 2's Task 12 wired it) extracts to `src/lib/raas/build-buy-ix.ts`.
2. Both `BrandedBuyButton` and `BuyWithCardButton` call it.

Don't edit the underlying `BuyTicketPrivateButton.tsx` (v1 component, frozen by hard constraint). The extraction lives in new raas/* files only.

`src/lib/raas/build-buy-ix.ts`:

```ts
import "client-only"; // kit-to-web3 bridge is client-only
import { type PublicKey, type TransactionInstruction } from "@solana/web3.js";
// import { RaffleClient } from "@tombola/sdk-v2";  // when ready
// import { kitInstructionToWeb3 } from "@/lib/kit-to-web3";

export interface BuildBuyIxInput {
  buyer: PublicKey;
  poolPubkey: string;
  quantity: number;
  rpcUrl: string;
}

/**
 * Builds the `buy_ticket_private` web3.js TransactionInstruction.
 *
 * Implementation: mirror the pattern already used inside Plan 2's
 * BrandedBuyButton / BuyTicketPrivateButton. The exact code depends on
 * the kit-to-web3 helper signature and how sdk-v2 exposes the instruction
 * builder. Extract that logic here so both wallet and card flows reuse it.
 */
export async function buildBuyTicketPrivateIx(_input: BuildBuyIxInput): Promise<TransactionInstruction> {
  throw new Error("Implement by extracting from BrandedBuyButton — see Plan 2 Task 12");
}
```

- [ ] **Step 3: Commit (stub + wiring)**

```bash
git add src/app/r/[tenant]/pool/[pubkey]/page.tsx src/lib/raas/build-buy-ix.ts
git commit -m "feat(raas): wire BuyWithCardButton into pool page (buy-ix builder stub)"
```

- [ ] **Step 4: Implement build-buy-ix and remove stubs**

Concrete:
1. Read `src/components/raas/BrandedBuyButton.tsx` to see how it calls the SDK + kit-to-web3.
2. Move that logic verbatim into `buildBuyTicketPrivateIx`.
3. In `BrandedBuyButton.tsx`, replace the inline construction with a call to `buildBuyTicketPrivateIx`. (Edit allowed because `BrandedBuyButton.tsx` is a Plan-2-created file.)
4. In `BuyWithCardButton`'s `buildBuyInstruction` prop callsite, replace `throw new Error("STUB:...")` with `buildBuyTicketPrivateIx({...})`.

- [ ] **Step 5: Commit (real impl)**

```bash
git add src/lib/raas/build-buy-ix.ts src/components/raas/BrandedBuyButton.tsx src/app/r/[tenant]/pool/[pubkey]/page.tsx
git commit -m "feat(raas): extract buy_ticket_private ix builder; reuse from card + wallet flows"
```

### Task 11: Manual integration test

**Prerequisites for full UAT:**
- Stripe Crypto Onramp approved on your Stripe account
- v2 program deployed to mainnet-beta OR devnet (Stripe test-mode pairs with mainnet by design; devnet requires Stripe sandbox configuration)
- Live SOL/USD price feed working
- Privy app configured

- [ ] **Step 1: Mainnet smoke**

Set up env:
```bash
STRIPE_SECRET_KEY=sk_test_...
NEXT_PUBLIC_STRIPE_ONRAMP_PUBLISHABLE_KEY=pk_test_...
NEXT_PUBLIC_PRIVY_APP_ID=...
NEXT_PUBLIC_SOLANA_RPC_URL=https://api.mainnet-beta.solana.com
```

Walk through:
1. Open `/r/[tenant]/pool/[pubkey]` in incognito
2. Click "Sign in with Google" via Privy → embedded wallet created
3. Click "Buy with card (≈ $5)" → Stripe widget opens
4. Use Stripe test card (`4242 4242 4242 4242`) → confirm
5. Wait for "Waiting for funds…" → frontend detects USDC
6. Wallet prompt: "Sign to confirm purchase" → approve
7. See "✓ Ticket purchased" → verify on-chain that `buy_ticket_private` ran on raffle_v2 and the user holds a `TicketBatch` PDA.

If steps 5-7 fail: log the failure mode. Most common issues:
- USDC poll never resolves → check Stripe webhook actually delivered USDC to the address
- Wallet sign fails with "tx too large" → swap+buy bundle exceeded 1232 bytes. Verify Jupiter `useSharedAccounts: true` is on and ALTs are included
- Swap fails with "0x1771 slippage tolerance exceeded" → bump `slippageBps` from 100 to 200

- [ ] **Step 2: Document UAT result**

If green: update `SESSION_HANDOFF.md` (in tombola-frontend) with the Plan 2.5 completion marker.

If red: log the failure mode, surface to the user, do not claim done.

---

## Phase F — Polish + acceptance

### Task 12: Final TypeScript + lint pass

- [ ] **Step 1: TS clean**

```bash
npx tsc --noEmit 2>&1 | tail -10
```

- [ ] **Step 2: Lint clean**

```bash
npm run lint 2>&1 | tail -10
```

- [ ] **Step 3: All unit tests pass**

```bash
npm run test 2>&1 | tail -10
```

Expected: existing tests + new raas tests (slug, tenant, pool-attribution, stripe-onramp, jupiter-swap, bundle-tx, FeeBreakdownPanel) all pass.

### Task 13: Frozen-source acceptance

- [ ] **Step 1: Verify no v1 edits beyond the WalletProviders.tsx wrap**

```bash
git diff --stat main..HEAD -- \
  src/app/page.tsx \
  src/app/layout.tsx \
  src/components/Hero.tsx \
  src/components/FAQ.tsx \
  src/components/BentoFooter.tsx \
  src/components/Header.tsx \
  src/components/BuyTicketPrivateButton.tsx \
  src/components/BuyTicketButton.tsx \
  src/lib/ \
  vendor/sdk/
```
Expected: empty. The only frozen-source edit this whole plan permits is `src/components/WalletProviders.tsx` (conditional Privy wrap), and that's a Plan 2.5 file by Task 2 — flag if you see anything else.

### Task 14: Update docs

- [ ] **Step 1: Update SESSION_HANDOFF.md in tombola-frontend**

Add a "Plan 2.5 — On-Ramp + Swap" section noting:
- Privy embedded wallet integrated (conditional on env var)
- Stripe Crypto Onramp wired (USD → USDC)
- Jupiter swap composer bundled with buy_ticket_private
- One signature for swap+buy
- Two user interactions total per purchase

---

## Risks specific to Plan 2.5

1. **Stripe Crypto Onramp account approval can be slow.** Plan calendar time for 1-3 business days minimum. If urgent, contact Stripe sales for expedited review. Mitigation: Onramper or MoonPay as fallback providers if Stripe approval blocks the launch.

2. **Stripe Test Mode does not actually deliver USDC on devnet.** Devnet smoke testing requires either (a) mocking the USDC arrival (manual mint via a script) or (b) testing exclusively on mainnet with small amounts using Stripe's test cards. This is a Stripe limitation, not ours.

3. **Jupiter swap + buy_ticket_private bundle may exceed Solana's 1232-byte transaction size cap.** Mitigations: `useSharedAccounts: true` in Jupiter request (already set), include all ALTs from Jupiter response (already done in bundle-tx.ts), prefer fewer Jupiter hops for the route (`onlyDirectRoutes: true` if needed — increases slippage). If still too large, fallback to two sequential txs (swap, then buy) — degraded UX (two signatures) but functional.

4. **Slippage tolerance.** Set to 100 bps (1%) by default. For very volatile market conditions, may need 200-300 bps. Tradeoff: higher slippage = more chance of overpaying, lower = more chance of swap failure. Make this configurable in a follow-up if customer feedback says either side.

5. **Privy's embedded wallet uses an MPC scheme.** Not literally non-custodial, but Privy doesn't have unilateral access to the key (the user's auth method is one share). Acceptable for v1 RaaS. Document in your ToS that users using social login have an MPC-managed wallet.

6. **First-time KYC.** Stripe Crypto Onramp triggers KYC for first-time users (~2 minutes, ID upload). Subsequent purchases skip KYC up to ~$2k/month per user. Set buyer expectations in the UI: "First-time payment requires a quick ID check (~2 min). Future purchases are instant."

7. **The user closes the tab between Stripe confirming and signing.** USDC stays in their wallet. Next visit can detect the USDC and offer a discounted "use existing balance" flow. Not in MVP scope but worth noting.

---

## Out of scope (deferred)

- Multi-currency input (pay with USDT, BONK, etc. via Jupiter — Plan 3)
- Crossmint-style fully-custodial flow (no wallet signature) — alternative architecture, separate plan
- Fiat off-ramp for winners
- Bulk ticket buys with card (single quantity in MVP — increase to N tickets is trivial extension)
- Provider fallback (auto-route to MoonPay if Stripe down) — add Onramper if needed
- Webhook-driven attribution (Stripe webhook for analytics on partial funnels)

---

**Estimated total Plan 2.5 build:** ~1.5-2 weeks single dev on top of Plan 2 MVP. Assuming Stripe approval doesn't block, ready to demo end-to-end in 10-14 calendar days.

---

# Amendment — Phantom Connect + Smart Routing (NEW, supersedes Phase A above)

## Background

Two changes to the original plan made post-authorship:

1. **Embedded wallet provider:** Plan body's Phase A used Privy. User pushed back on Privy's per-MAU cost ($0.05/MAU after first 1k). Phantom Connect (Phantom's own embedded-wallet SDK at `@phantom/react-sdk`) is **free** ("There's no cost to use Phantom Connect" — direct doc quote), Solana-native, and provides Google/Apple/Phantom social-login flows that produce non-custodial Solana wallets. Decision logged as **D-078**.

2. **Smart buy routing:** Real RaaS buyers don't all arrive in the same state. Some have wallets with SOL; some have wallets with USDC/USDT; some have wallets but zero balance and want to top up; some have no wallet at all. The original plan only addressed the last case (card → USDC → swap → buy). The buy surface needs to detect wallet state and present the right path with the least friction for each.

The new architecture: a **`WalletStateDetector`** hook that classifies the current visitor into one of four states, and a **`SmartBuyPanel`** orchestrator that renders the corresponding path. Each path's primitives already exist (Phantom Connect from revised Phase A, Stripe+Jupiter from Phases B+C+D, direct buy from Plan 2). The new code is the detection + routing layer + path C (deposit panel) and path B (in-wallet swap).

## File structure (additions on top of original Plan 2.5 file list)

```
src/
├── components/raas/
│   ├── PhantomProvider.tsx                # Replaces PrivyProvider (Task A1-revised)
│   ├── SmartBuyPanel.tsx                  # NEW — orchestrator
│   ├── PathA_DirectBuy.tsx                # NEW — Path A wrapper around existing BrandedBuyButton
│   ├── PathB_SwapAndBuy.tsx               # NEW — Path B (in-wallet USDC/USDT → SOL → buy)
│   ├── PathC_DepositPanel.tsx             # NEW — Path C (QR + address copy)
│   └── PathD_OnrampAndBuy.tsx             # NEW — Path D (Phantom Connect + Stripe + bundle tx)
├── lib/raas/
│   ├── phantom-connect.ts                 # REPLACES privy.ts (Task A1-revised)
│   ├── wallet-state-detector.ts           # NEW — classifies wallet state
│   ├── wallet-state-detector.test.ts
│   └── token-balance.ts                   # NEW — SPL balance fetcher (USDC/USDT detection)
└── app/api/r/
    └── deposit-listener/
        └── [pubkey]/
            └── route.ts                   # NEW — polls for incoming SOL on Path C
```

## Phase A-revised — Phantom Connect (supersedes original Phase A Privy)

### Task A1-revised: Install @phantom/react-sdk + provider config

**Files:**
- Modify: `package.json` (add deps)
- Create: `src/lib/raas/phantom-connect.ts`
- Create: `src/components/raas/PhantomProvider.tsx`
- Modify: `.env.local.example`

**Working directory:** `/Users/marwanchahboun/Desktop/tombola-frontend` (continue on `raas/plan-2-frontend-mvp` branch or create new `raas/plan-2.5-onramp` branch off it — your call)

- [ ] **Step 1: Install Phantom React SDK**

```bash
cd /Users/marwanchahboun/Desktop/tombola-frontend
npm install @phantom/react-sdk
```

(`@solana/web3.js` is already in dependencies from Plan 2.)

- [ ] **Step 2: Add env vars**

Append to `.env.local.example`:
```bash
# Phantom Connect — get app ID from https://phantom.com/portal
NEXT_PUBLIC_PHANTOM_APP_ID=

# Stripe Crypto Onramp — get keys from https://dashboard.stripe.com
STRIPE_SECRET_KEY=
NEXT_PUBLIC_STRIPE_ONRAMP_PUBLISHABLE_KEY=
```

(Remove the `NEXT_PUBLIC_PRIVY_APP_ID` line if it's already there.)

- [ ] **Step 3: Phantom helper module**

Create `src/lib/raas/phantom-connect.ts`:

```ts
"use client";

import {
  PhantomProvider as RawPhantomProvider,
  darkTheme,
} from "@phantom/react-sdk";
import { AddressType } from "@phantom/browser-sdk";
import type { ReactNode } from "react";

const APP_ID = process.env.NEXT_PUBLIC_PHANTOM_APP_ID ?? "";
export const PHANTOM_ENABLED = APP_ID.length > 0;

const REDIRECT_URL =
  typeof window !== "undefined"
    ? `${window.location.origin}/auth/phantom-callback`
    : "https://tombola.app/auth/phantom-callback";

export function PhantomConnectProvider({ children }: { children: ReactNode }) {
  if (!PHANTOM_ENABLED) {
    // Not configured — pass through; existing wallet-adapter flow still works.
    return <>{children}</>;
  }
  return (
    <RawPhantomProvider
      config={{
        appId: APP_ID,
        providers: ["google", "apple", "phantom", "injected"],
        addressTypes: [AddressType.solana],
        authOptions: { redirectUrl: REDIRECT_URL },
      }}
      theme={darkTheme}
      appName="Tombola"
      appIcon="https://tombola.app/icon.png"
    >
      {children}
    </RawPhantomProvider>
  );
}
```

Note: `@phantom/browser-sdk` is a transitive dep of `@phantom/react-sdk`; the `AddressType` enum comes from it. If TS can't resolve the import, install explicitly: `npm install @phantom/browser-sdk`.

- [ ] **Step 4: Create auth callback page**

Phantom Connect's OAuth flow (Google/Apple) requires a whitelisted redirect URL. Create the destination page:

`src/app/auth/phantom-callback/page.tsx`:
```tsx
import { Suspense } from "react";
import { PhantomAuthCallback } from "@/components/raas/PhantomAuthCallback";

export default function Page() {
  return (
    <Suspense fallback={<div className="p-8 text-center">Completing sign-in…</div>}>
      <PhantomAuthCallback />
    </Suspense>
  );
}
```

`src/components/raas/PhantomAuthCallback.tsx`:
```tsx
"use client";
import { useEffect } from "react";
import { useRouter, useSearchParams } from "next/navigation";
import { usePhantom } from "@phantom/react-sdk";

export function PhantomAuthCallback() {
  const router = useRouter();
  const params = useSearchParams();
  const { isConnected } = usePhantom();
  useEffect(() => {
    if (isConnected) {
      const next = params.get("next") ?? "/";
      router.replace(next);
    }
  }, [isConnected, params, router]);
  return <div className="p-8 text-center">Completing sign-in…</div>;
}
```

The Phantom React SDK handles the OAuth round-trip automatically; this page just waits for the resulting connected state and redirects back to where the buyer came from. Whitelist `https://tombola.app/auth/phantom-callback` (and `http://localhost:3000/auth/phantom-callback` for dev) in your Phantom Portal app settings.

- [ ] **Step 5: Commit**

```bash
git add package.json package-lock.json src/lib/raas/phantom-connect.ts src/components/raas/PhantomAuthCallback.tsx src/app/auth/phantom-callback/page.tsx .env.local.example
git commit -m "feat(raas): install Phantom Connect SDK + provider + OAuth callback page"
```

### Task A2-revised: Wrap providers conditionally

**Files:**
- Modify: `src/components/WalletProviders.tsx` (additive, conditional)

Same conditional-wrap pattern as the original Privy Phase A Task 2, but with `PhantomConnectProvider`.

- [ ] **Step 1: Add the conditional Phantom wrap**

At the top of `src/components/WalletProviders.tsx`, add import:
```tsx
import { PhantomConnectProvider } from "@/lib/raas/phantom-connect";
```

Wrap the existing `<ConnectionProvider>` ... `</ConnectionProvider>` tree in `<PhantomConnectProvider>`:
```tsx
return (
  <PhantomConnectProvider>
    {/* ...existing ConnectionProvider / WalletProvider / etc. */}
  </PhantomConnectProvider>
);
```

`PhantomConnectProvider` is a no-op if `NEXT_PUBLIC_PHANTOM_APP_ID` is unset.

- [ ] **Step 2: Verify TS clean + smoke test**

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run dev
# Visit existing Tombola routes (e.g. /pool/[type]/[round]) without NEXT_PUBLIC_PHANTOM_APP_ID set
# Verify wallet-adapter flow is unchanged
```

- [ ] **Step 3: Commit**

```bash
git add src/components/WalletProviders.tsx
git commit -m "feat(raas): conditionally wrap providers with Phantom Connect (no-op if env unset)"
```

### Task A3-revised: Phantom signer adapter for sdk-v2 buys

**Files:**
- Create: `src/lib/raas/phantom-signer.ts`

Phantom Connect exposes a Solana signer via `useSolana()` hook — different shape from `@solana/wallet-adapter-react`'s `useWallet()`. The existing `BrandedBuyButton` (from Plan 2) reads `useWallet()`; we need an adapter that returns a unified signer regardless of whether the user came via Phantom Connect (embedded/social) or wallet-adapter (Phantom extension, Solflare, etc.).

- [ ] **Step 1: Write the unified signer hook**

```ts
"use client";

import { useWallet } from "@solana/wallet-adapter-react";
import { usePhantom, useSolana } from "@phantom/react-sdk";
import type { PublicKey, Transaction, VersionedTransaction } from "@solana/web3.js";

export interface UnifiedSigner {
  publicKey: PublicKey | null;
  signTransaction:
    | (<T extends Transaction | VersionedTransaction>(tx: T) => Promise<T>)
    | null;
  source: "phantom-connect" | "wallet-adapter" | "none";
}

export function useUnifiedSigner(): UnifiedSigner {
  // Wallet-adapter path (existing)
  const wa = useWallet();
  // Phantom Connect path (new)
  const { isConnected: phantomConnected } = usePhantom();
  const { solana } = useSolana();

  if (phantomConnected && solana) {
    return {
      publicKey: solana.publicKey ?? null,
      signTransaction: solana.signTransaction
        ? (async (tx) => solana.signTransaction!(tx))
        : null,
      source: "phantom-connect",
    };
  }
  if (wa.connected && wa.publicKey) {
    return {
      publicKey: wa.publicKey,
      signTransaction: wa.signTransaction ?? null,
      source: "wallet-adapter",
    };
  }
  return { publicKey: null, signTransaction: null, source: "none" };
}
```

The exact `useSolana()` return shape comes from the Phantom React SDK — verify field names by reading `node_modules/@phantom/react-sdk/dist/...` after install, and adjust the adapter to match. The conceptual contract (publicKey + signTransaction) is what matters.

- [ ] **Step 2: Update BrandedBuyButton to use useUnifiedSigner**

Edit `src/components/raas/BrandedBuyButton.tsx` (this file is NEW in Plan 2 — not a frozen v1 file). Replace the `useWallet()` call with `useUnifiedSigner()`. Use `publicKey` and `signTransaction` the same way as before. The buy flow now works for both wallet-adapter users and Phantom Connect users with zero further code changes.

- [ ] **Step 3: TS + build clean**

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run build 2>&1 | tail -5
```

- [ ] **Step 4: Commit**

```bash
git add src/lib/raas/phantom-signer.ts src/components/raas/BrandedBuyButton.tsx
git commit -m "feat(raas): unified signer adapter — BrandedBuyButton works for both Phantom Connect + wallet-adapter"
```

## Phase E (NEW) — Smart Routing across 4 buy paths

Goal: when a visitor lands on `/r/[tenant]/pool/[pubkey]`, automatically classify their wallet state and render the lowest-friction buy path. No more "you need an invite code" type dead-ends.

### Task E1: Token balance + wallet-state detector (TDD)

**Files:**
- Create: `src/lib/raas/token-balance.ts`
- Create: `src/lib/raas/wallet-state-detector.ts`
- Create: `src/lib/raas/wallet-state-detector.test.ts`

The detector classifies the current visitor into one of four states based on wallet connection + on-chain balances:

- `none` — no wallet connected
- `has-wallet-zero-balance` — connected but SOL < ticket cost AND no USDC/USDT
- `has-wallet-stable-only` — connected, low SOL, but ≥ ticket-equivalent USDC or USDT
- `has-wallet-with-sol` — connected, SOL ≥ ticket cost + ~0.001 SOL fee margin

- [ ] **Step 1: Token balance fetcher**

```ts
// src/lib/raas/token-balance.ts
import "server-only";
import { Connection, PublicKey } from "@solana/web3.js";
import { USDC_MINT_MAINNET, USDC_MINT_DEVNET } from "./usdc-mint.js";

const USDT_MINT_MAINNET = "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB";

export interface WalletBalances {
  sol_lamports: bigint;
  usdc_atoms: bigint;   // 6 decimals
  usdt_atoms: bigint;   // 6 decimals
}

export async function fetchWalletBalances(
  walletAddress: string,
  rpcUrl: string,
): Promise<WalletBalances> {
  const conn = new Connection(rpcUrl, "confirmed");
  const wallet = new PublicKey(walletAddress);

  const usdc = rpcUrl.includes("devnet") ? USDC_MINT_DEVNET : USDC_MINT_MAINNET;
  const usdt = USDT_MINT_MAINNET;

  // Parallel: SOL balance + parsed token accounts.
  const [solLamports, tokenAccounts] = await Promise.all([
    conn.getBalance(wallet),
    conn.getParsedTokenAccountsByOwner(wallet, { programId: new PublicKey("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA") }),
  ]);

  let usdc_atoms = 0n;
  let usdt_atoms = 0n;
  for (const acc of tokenAccounts.value) {
    const mint = acc.account.data.parsed.info.mint as string;
    const amount = BigInt(acc.account.data.parsed.info.tokenAmount.amount);
    if (mint === usdc) usdc_atoms += amount;
    if (mint === usdt) usdt_atoms += amount;
  }

  return {
    sol_lamports: BigInt(solLamports),
    usdc_atoms,
    usdt_atoms,
  };
}
```

- [ ] **Step 2: Failing test for the detector**

```ts
// src/lib/raas/wallet-state-detector.test.ts
import { describe, it, expect } from "vitest";
import { classifyWalletState } from "./wallet-state-detector.js";

const TICKET_PRICE_SOL = 0.05;
const TICKET_PRICE_LAMPORTS = 50_000_000n;
const SOL_USD = 200; // fixture price

describe("classifyWalletState", () => {
  it("returns 'none' if no wallet address", () => {
    expect(classifyWalletState({
      walletAddress: null,
      balances: null,
      ticketPriceLamports: TICKET_PRICE_LAMPORTS,
      solUsd: SOL_USD,
    })).toBe("none");
  });

  it("returns 'has-wallet-with-sol' when SOL >= ticket + buffer", () => {
    expect(classifyWalletState({
      walletAddress: "Wallet1",
      balances: { sol_lamports: 100_000_000n, usdc_atoms: 0n, usdt_atoms: 0n },
      ticketPriceLamports: TICKET_PRICE_LAMPORTS,
      solUsd: SOL_USD,
    })).toBe("has-wallet-with-sol");
  });

  it("returns 'has-wallet-stable-only' when SOL low but USDC >= ticket equivalent", () => {
    // ticket = $10 (0.05 SOL × $200). USDC has 6 decimals → 10_000_000 atoms = $10.
    expect(classifyWalletState({
      walletAddress: "Wallet1",
      balances: { sol_lamports: 100_000n, usdc_atoms: 15_000_000n, usdt_atoms: 0n },
      ticketPriceLamports: TICKET_PRICE_LAMPORTS,
      solUsd: SOL_USD,
    })).toBe("has-wallet-stable-only");
  });

  it("returns 'has-wallet-stable-only' when USDT >= ticket equivalent", () => {
    expect(classifyWalletState({
      walletAddress: "Wallet1",
      balances: { sol_lamports: 100_000n, usdc_atoms: 0n, usdt_atoms: 15_000_000n },
      ticketPriceLamports: TICKET_PRICE_LAMPORTS,
      solUsd: SOL_USD,
    })).toBe("has-wallet-stable-only");
  });

  it("returns 'has-wallet-zero-balance' when nothing meets threshold", () => {
    expect(classifyWalletState({
      walletAddress: "Wallet1",
      balances: { sol_lamports: 100_000n, usdc_atoms: 0n, usdt_atoms: 0n },
      ticketPriceLamports: TICKET_PRICE_LAMPORTS,
      solUsd: SOL_USD,
    })).toBe("has-wallet-zero-balance");
  });

  it("treats balances=null (loading) as has-wallet-zero-balance for safe default", () => {
    // While balances are loading, show the deposit/buy options conservatively.
    expect(classifyWalletState({
      walletAddress: "Wallet1",
      balances: null,
      ticketPriceLamports: TICKET_PRICE_LAMPORTS,
      solUsd: SOL_USD,
    })).toBe("has-wallet-zero-balance");
  });
});
```

- [ ] **Step 3: Run — FAIL**

```bash
npx vitest run src/lib/raas/wallet-state-detector.test.ts 2>&1 | tail -10
```

- [ ] **Step 4: Implement detector**

```ts
// src/lib/raas/wallet-state-detector.ts
import type { WalletBalances } from "./token-balance.js";

export type WalletState =
  | "none"
  | "has-wallet-zero-balance"
  | "has-wallet-stable-only"
  | "has-wallet-with-sol";

const LAMPORTS_PER_SOL = 1_000_000_000n;
const TX_FEE_BUFFER_LAMPORTS = 5_000_000n; // ~0.005 SOL for tx fees + rent

export interface ClassifyInput {
  walletAddress: string | null;
  balances: WalletBalances | null;
  ticketPriceLamports: bigint;
  solUsd: number;          // price for USDC/USDT → SOL-equivalent comparison
}

export function classifyWalletState(input: ClassifyInput): WalletState {
  if (!input.walletAddress) return "none";
  if (!input.balances) return "has-wallet-zero-balance"; // conservative default

  const requiredLamports = input.ticketPriceLamports + TX_FEE_BUFFER_LAMPORTS;
  if (input.balances.sol_lamports >= requiredLamports) {
    return "has-wallet-with-sol";
  }

  // ticket cost in USD = (ticketPriceLamports / LAMPORTS_PER_SOL) * solUsd
  // stable threshold = 110% of ticket cost (slippage + swap fee margin)
  const ticketSol = Number(input.ticketPriceLamports) / Number(LAMPORTS_PER_SOL);
  const ticketUsdCents = Math.ceil(ticketSol * input.solUsd * 100 * 1.1);
  const stableThresholdAtoms = BigInt(ticketUsdCents * 10_000); // USD-cents → 6-decimal atoms

  if (
    input.balances.usdc_atoms >= stableThresholdAtoms ||
    input.balances.usdt_atoms >= stableThresholdAtoms
  ) {
    return "has-wallet-stable-only";
  }

  return "has-wallet-zero-balance";
}
```

- [ ] **Step 5: Run — GREEN**

```bash
npx vitest run src/lib/raas/wallet-state-detector.test.ts 2>&1 | tail -10
```

Expected: 6 tests PASS.

- [ ] **Step 6: TDD validation**

Temporarily break the threshold (e.g. change `* 1.1` to `* 10.0`). Re-run. The `has-wallet-stable-only` test must FAIL. Restore. Verify GREEN.

- [ ] **Step 7: Commit**

```bash
git add src/lib/raas/token-balance.ts src/lib/raas/wallet-state-detector.ts src/lib/raas/wallet-state-detector.test.ts
git commit -m "feat(raas): wallet-state detector + SPL token balance fetcher (4-path classification)"
```

### Task E2: SmartBuyPanel orchestrator + 4 path components

**Files:**
- Create: `src/components/raas/SmartBuyPanel.tsx` (orchestrator)
- Create: `src/components/raas/PathA_DirectBuy.tsx`
- Create: `src/components/raas/PathB_SwapAndBuy.tsx`
- Create: `src/components/raas/PathC_DepositPanel.tsx`
- Create: `src/components/raas/PathD_OnrampAndBuy.tsx`
- Modify: `src/app/r/[tenant]/pool/[pubkey]/page.tsx` (replace direct BrandedBuyButton with SmartBuyPanel)

- [ ] **Step 1: Orchestrator**

```tsx
// src/components/raas/SmartBuyPanel.tsx
"use client";

import { useEffect, useState } from "react";
import { useUnifiedSigner } from "@/lib/raas/phantom-signer";
import {
  classifyWalletState,
  type WalletState,
} from "@/lib/raas/wallet-state-detector";
import type { WalletBalances } from "@/lib/raas/token-balance";

import { PathA_DirectBuy } from "./PathA_DirectBuy";
import { PathB_SwapAndBuy } from "./PathB_SwapAndBuy";
import { PathC_DepositPanel } from "./PathC_DepositPanel";
import { PathD_OnrampAndBuy } from "./PathD_OnrampAndBuy";

interface Props {
  poolPubkey: string;
  ticketPriceLamports: string;
  totalTickets: number;
  tenantPrimaryColor: string;
  tenantDisplayName: string;
  solUsd: number;
}

export function SmartBuyPanel(props: Props) {
  const signer = useUnifiedSigner();
  const [balances, setBalances] = useState<WalletBalances | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!signer.publicKey) {
      setBalances(null);
      return;
    }
    let cancelled = false;
    setLoading(true);
    (async () => {
      const res = await fetch(
        `/api/r/wallet-balances/${signer.publicKey!.toBase58()}`,
      );
      if (cancelled) return;
      if (!res.ok) {
        setBalances(null);
      } else {
        const json = (await res.json()) as {
          sol_lamports: string;
          usdc_atoms: string;
          usdt_atoms: string;
        };
        setBalances({
          sol_lamports: BigInt(json.sol_lamports),
          usdc_atoms: BigInt(json.usdc_atoms),
          usdt_atoms: BigInt(json.usdt_atoms),
        });
      }
      setLoading(false);
    })();
    return () => { cancelled = true; };
  }, [signer.publicKey]);

  const state: WalletState = classifyWalletState({
    walletAddress: signer.publicKey?.toBase58() ?? null,
    balances,
    ticketPriceLamports: BigInt(props.ticketPriceLamports),
    solUsd: props.solUsd,
  });

  if (loading) {
    return <div className="text-sm opacity-60">Checking your wallet…</div>;
  }

  switch (state) {
    case "none":
      return <PathD_OnrampAndBuy {...props} />;
    case "has-wallet-with-sol":
      return <PathA_DirectBuy {...props} />;
    case "has-wallet-stable-only":
      return <PathB_SwapAndBuy {...props} balances={balances!} />;
    case "has-wallet-zero-balance":
      return <PathC_DepositPanel {...props} />;
  }
}
```

You'll need a small server route at `/api/r/wallet-balances/[pubkey]` that wraps `fetchWalletBalances` — Node-only (uses `@solana/web3.js`).

- [ ] **Step 2: Path A — Direct buy**

```tsx
// src/components/raas/PathA_DirectBuy.tsx
"use client";

import { BrandedBuyButton } from "./BrandedBuyButton";

interface Props {
  poolPubkey: string;
  ticketPriceLamports: string;
  totalTickets: number;
  tenantPrimaryColor: string;
}

export function PathA_DirectBuy(props: Props) {
  return (
    <div className="space-y-3">
      <div className="text-sm opacity-70">You're ready to buy with SOL.</div>
      <BrandedBuyButton {...props} />
    </div>
  );
}
```

- [ ] **Step 3: Path B — In-wallet swap + buy**

```tsx
// src/components/raas/PathB_SwapAndBuy.tsx
"use client";

import { useState } from "react";
import { useUnifiedSigner } from "@/lib/raas/phantom-signer";
import type { WalletBalances } from "@/lib/raas/token-balance";

interface Props {
  poolPubkey: string;
  ticketPriceLamports: string;
  totalTickets: number;
  tenantPrimaryColor: string;
  balances: WalletBalances;
}

export function PathB_SwapAndBuy(props: Props) {
  const signer = useUnifiedSigner();
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const useUsdc = props.balances.usdc_atoms >= props.balances.usdt_atoms;
  const stable = useUsdc ? "USDC" : "USDT";

  async function execute() {
    if (!signer.publicKey || !signer.signTransaction) {
      setError("Connect your wallet first.");
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      // Reuse the Jupiter-swap + buy bundle logic from Phase D's bundle-tx.ts.
      // Difference vs Path D: input source is the user's existing in-wallet
      // USDC/USDT balance (no Stripe step). Bundle = Jupiter swap (stable→SOL)
      // + buy_ticket_public_mode.
      const { buildSwapAndBuyBundle } = await import("@/lib/raas/bundle-tx");
      const tx = await buildSwapAndBuyBundle({
        buyer: signer.publicKey,
        poolPubkey: props.poolPubkey,
        ticketPriceLamports: BigInt(props.ticketPriceLamports),
        totalTickets: BigInt(props.totalTickets),
        inputMint: useUsdc ? "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v" : "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
      });

      const signed = await signer.signTransaction(tx);
      const { Connection } = await import("@solana/web3.js");
      const conn = new Connection(
        process.env.NEXT_PUBLIC_SOLANA_RPC_URL ?? "https://api.devnet.solana.com",
        "confirmed",
      );
      const sig = await conn.sendRawTransaction(signed.serialize());
      await conn.confirmTransaction(sig, "confirmed");
      window.location.reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="space-y-3">
      <div className="text-sm opacity-70">
        Pay with your {stable}. We'll swap to SOL and buy your ticket in one signature.
      </div>
      {error && (
        <div className="rounded-md bg-red-500/10 border border-red-500/30 p-3 text-red-200 text-sm">
          {error}
        </div>
      )}
      <button
        onClick={execute}
        disabled={submitting}
        className="w-full px-4 py-3 rounded-md font-semibold text-black disabled:opacity-30"
        style={{ background: props.tenantPrimaryColor }}
      >
        {submitting ? "Swapping + buying…" : `Buy ticket with ${stable}`}
      </button>
    </div>
  );
}
```

This depends on `buildSwapAndBuyBundle` from `src/lib/raas/bundle-tx.ts`. The original Plan 2.5 Phase D has a similar helper; this task should extend that helper to accept any `inputMint` (USDC or USDT, with potentially zero-step "swap" if the input is already SOL — handled by Jupiter API automatically).

- [ ] **Step 4: Path C — Deposit panel**

```tsx
// src/components/raas/PathC_DepositPanel.tsx
"use client";

import { useState } from "react";
import { useUnifiedSigner } from "@/lib/raas/phantom-signer";

interface Props {
  poolPubkey: string;
  ticketPriceLamports: string;
  totalTickets: number;
  tenantPrimaryColor: string;
}

export function PathC_DepositPanel(props: Props) {
  const signer = useUnifiedSigner();
  const [copied, setCopied] = useState(false);

  if (!signer.publicKey) return null; // shouldn't render in this state but safety check

  const address = signer.publicKey.toBase58();
  const ticketSol = Number(BigInt(props.ticketPriceLamports)) / 1e9;
  // Show what they'd need: ticket price + ~0.005 SOL margin
  const neededSol = (ticketSol + 0.005).toFixed(3);

  async function copy() {
    await navigator.clipboard.writeText(address);
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  }

  return (
    <div className="space-y-3">
      <div className="text-sm opacity-70">
        Your wallet doesn't have enough SOL or USDC yet. Send <strong>{neededSol} SOL</strong> (or {(ticketSol * 1.1).toFixed(2)} USDC) to your address below.
      </div>
      <div className="rounded-md border border-white/10 bg-neutral-900 p-3 font-mono text-sm break-all">
        {address}
      </div>
      <button
        onClick={copy}
        className="w-full px-4 py-2 rounded-md font-semibold text-black"
        style={{ background: props.tenantPrimaryColor }}
      >
        {copied ? "Copied!" : "Copy address"}
      </button>
      <div className="text-xs opacity-50">
        Once the deposit confirms, this page will refresh and you can buy. Don't see it? Send a small amount first to confirm the address — funds are non-refundable if sent to the wrong network.
      </div>
    </div>
  );
}
```

**Optional polish (defer to Plan 3):** add an actual QR code via a lightweight lib like `qrcode` (~12kb). MVP just shows the address + copy.

**Auto-refresh:** the panel can poll `/api/r/wallet-balances/[pubkey]` every 10s while open and trigger a page reload when SOL crosses the threshold. Stub now, polish in Plan 3.

- [ ] **Step 5: Path D — On-ramp + buy (Phantom Connect + Stripe + bundle tx)**

This is the original Plan 2.5 happy path, now using Phantom Connect for the wallet (Phase A-revised) and the existing Phase B + C + D for Stripe / Jupiter / bundle tx.

```tsx
// src/components/raas/PathD_OnrampAndBuy.tsx
"use client";

import { useState } from "react";
import { useModal, usePhantom } from "@phantom/react-sdk";
import { BuyWithCardButton } from "./BuyWithCardButton";

interface Props {
  poolPubkey: string;
  ticketPriceLamports: string;
  totalTickets: number;
  tenantPrimaryColor: string;
  tenantDisplayName: string;
  solUsd: number;
}

export function PathD_OnrampAndBuy(props: Props) {
  const { open } = useModal();
  const { isConnected } = usePhantom();
  const [step, setStep] = useState<"connect" | "card">(
    isConnected ? "card" : "connect",
  );

  if (step === "connect") {
    return (
      <div className="space-y-3">
        <div className="text-sm opacity-70">
          New here? Sign in with Google, Apple, or Phantom to create your wallet — no extension needed.
        </div>
        <button
          onClick={() => open()}
          className="w-full px-4 py-3 rounded-md font-semibold text-black"
          style={{ background: props.tenantPrimaryColor }}
        >
          Sign in to continue
        </button>
        <div className="text-xs opacity-50">
          A non-custodial Solana wallet is created in seconds. Powered by Phantom.
        </div>
      </div>
    );
  }

  // Connected → show card-buy CTA (from original Plan 2.5 Phase E).
  return <BuyWithCardButton {...props} />;
}
```

`BuyWithCardButton` is from the original Plan 2.5 (the existing on-ramp + swap + buy flow). It now uses `useUnifiedSigner()` internally (per Task A3-revised), so it works with whatever wallet the user connected through Phantom Connect.

- [ ] **Step 6: Wire SmartBuyPanel into the pool detail page**

Edit `src/app/r/[tenant]/pool/[pubkey]/page.tsx`. Replace:
```tsx
{pool.state === "Open" && remainingMs > 0 && pool.access_mode === "PublicMode" && (
  <BrandedBuyButton ... />
)}
```

With:
```tsx
{pool.state === "Open" && remainingMs > 0 && pool.access_mode === "PublicMode" && (
  <SmartBuyPanel
    poolPubkey={pubkey}
    ticketPriceLamports={pool.ticket_price_lamports}
    totalTickets={pool.total_tickets}
    tenantPrimaryColor={tenant.branding.primary_color}
    tenantDisplayName={tenant.display_name}
    solUsd={solUsd}
  />
)}
```

Pass `solUsd` from the server (fetched via `getSolUsd()` from Plan 2's `src/lib/raas/sol-usd.ts`).

- [ ] **Step 7: Create the wallet-balances API**

```ts
// src/app/api/r/wallet-balances/[pubkey]/route.ts
import { NextResponse } from "next/server";
import { fetchWalletBalances } from "@/lib/raas/token-balance";

export async function GET(
  _req: Request,
  { params }: { params: Promise<{ pubkey: string }> },
) {
  const { pubkey } = await params;
  const rpcUrl = process.env.NEXT_PUBLIC_SOLANA_RPC_URL ?? "https://api.devnet.solana.com";
  try {
    const bal = await fetchWalletBalances(pubkey, rpcUrl);
    return NextResponse.json({
      sol_lamports: bal.sol_lamports.toString(),
      usdc_atoms: bal.usdc_atoms.toString(),
      usdt_atoms: bal.usdt_atoms.toString(),
    });
  } catch (e) {
    return NextResponse.json(
      { error: e instanceof Error ? e.message : String(e) },
      { status: 500 },
    );
  }
}
```

- [ ] **Step 8: tsc + build**

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run build 2>&1 | tail -10
```

- [ ] **Step 9: Commit**

```bash
git add src/components/raas/SmartBuyPanel.tsx src/components/raas/PathA_DirectBuy.tsx src/components/raas/PathB_SwapAndBuy.tsx src/components/raas/PathC_DepositPanel.tsx src/components/raas/PathD_OnrampAndBuy.tsx src/app/api/r/wallet-balances src/app/r/[tenant]/pool/[pubkey]/page.tsx
git commit -m "feat(raas): SmartBuyPanel orchestrator + 4 buy paths (direct/swap/deposit/onramp)"
```

### Task E3: Manual UAT matrix

Once all phases done + v2.1 deployed to devnet:

| State | Test scenario | Expected path | Expected outcome |
|---|---|---|---|
| Has Phantom extension + SOL | Click Buy | Path A | Direct buy succeeds |
| Has Phantom extension + USDC, low SOL | Click Buy | Path B | Swap + buy in 1 sig succeeds |
| Has Phantom extension + 0 balance | Click Buy | Path C | Deposit panel shows; send SOL; refresh → Path A appears |
| Brand new user, no wallet | Click "Sign in" | Path D | Phantom Connect modal → Google/Apple sign in → embedded wallet → Stripe → swap → buy |

Capture screenshots + tx signatures for each path. Update SESSION_HANDOFF.md with results.

## Phase E acceptance gate

- 4 path tests pass on devnet
- `npx tsc --noEmit` clean
- `npm run test` all green (≥316 tests + the new wallet-state-detector test ≥6 cases = ≥322 total)
- `npm run build` clean, all 4 path components show up in build output
- Frozen-source check: only Phase A's `WalletProviders.tsx` edit + new `/api/r/wallet-balances/[pubkey]/route.ts` should appear in v1-area diff
- D-078 added to DESIGN_DECISIONS.md (Phantom Connect over Privy)

## Risks specific to the amendment

1. **`useSolana()` return shape.** The Phantom React SDK's `useSolana()` hook may return signer methods differently than `@solana/wallet-adapter-react`'s `useWallet()`. The `useUnifiedSigner()` adapter is the abstraction layer; if the Phantom hook returns a different transaction-signing API (e.g. callback-based vs method-based), the adapter needs to bridge. Read `node_modules/@phantom/react-sdk/dist/index.d.ts` after install and adjust accordingly.

2. **Phantom Portal app registration.** Phantom Connect requires a registered app + whitelisted redirect URL (set at https://phantom.com/portal). User needs to do this manually before Phase A executes successfully. Set up devnet and prod app IDs separately.

3. **`useSearchParams` in callback page suspense boundary.** Next 15 App Router requires `useSearchParams()` to be inside a `<Suspense>` boundary. The PhantomAuthCallback wrapping pattern above handles this; verify during smoke test.

4. **Token balance fetch latency.** `getParsedTokenAccountsByOwner` can be 200-800ms on devnet. SmartBuyPanel shows "Checking your wallet…" during this — make sure the loading state is not too jarring. Plan 3 can cache balances in component state across visits.

5. **Deposit panel race condition** (Path C). If the user deposits SOL but the page hasn't been refreshed yet, the next click might go through Path B (USDC) or stale Path C. The auto-refresh polling mitigates; the user can also manually refresh.

6. **Path B requires the bundle-tx helper to accept arbitrary input mints.** Original Plan 2.5 Phase C's `buildBundleTx` hardcodes USDC as the input. Extend it to accept `inputMint: string` and pass through to Jupiter's quote API. This is a 5-line change inside `bundle-tx.ts`.

## Out of scope for the amendment (deferred to Plan 3 or later)

- QR-code rendering on Path C (just address + copy in MVP)
- Auto-refresh polling on Path C (manual refresh in MVP)
- Path B for tokens other than USDC/USDT (BONK, etc. — Plan 3)
- Custom slippage settings for Path B
- Embedded wallet → wallet-adapter "graduation" flow (export to Phantom extension)
- Phantom Portal app provisioning automation (manual setup in MVP)
