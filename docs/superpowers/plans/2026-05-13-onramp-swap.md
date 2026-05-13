# On-Ramp + Swap Implementation Plan (RaaS Plan 2.5)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a "Buy ticket with card" flow to the RaaS pool detail page. User taps a button, pays with Apple Pay or card via Stripe Crypto Onramp (USDC output), then signs ONE wallet transaction that atomically swaps USDC→SOL via Jupiter and calls `buy_ticket_private` on the v2 program. Two user-facing steps total: Stripe interaction + one wallet signature.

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
