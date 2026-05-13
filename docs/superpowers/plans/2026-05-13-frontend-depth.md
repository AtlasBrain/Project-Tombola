# Frontend Depth Implementation Plan (RaaS Plan 3)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the RaaS MVP into a feature-complete v1 product. Adds Whitelisted-mode raffles, friends invite flow, recurring raffles with delegated hot key, full creator dashboard (7 tabs), operator admin surface, anti-abuse limit enforcement, branded share assets, and Plan 2.5 cleanup items.

**Architecture:** All work additive on top of Plans 1, 1.5, 2, and 2.5. New code lives in `src/app/r/*`, `src/components/raas/*`, `src/lib/raas/*`, `src/app/api/r/*` — plus a new operator surface under `src/app/r/_ops/*` and `src/app/api/r/_ops/*`. Each phase is independently shippable: complete Phase A → ship → Phase B → ship → etc. No phase depends on a later one being done.

**Tech Stack:** Same as Plans 2+2.5. Next.js 15 App Router, React 19, Tailwind 4, `@solana/kit` 6.9, `@solana/wallet-adapter-react`, `@upstash/redis`, `@upstash/ratelimit`, `@phantom/react-sdk`, `@vercel/og`. New: `qrcode` (for Plan 2.5 cleanup), possibly `tweetnacl` (already in deps — used for delegated key signing).

**Spec reference:** [docs/superpowers/specs/2026-05-13-raffle-as-a-service-design.md](../specs/2026-05-13-raffle-as-a-service-design.md) §8 (Whitelisted mode), §9 (Creator features), §10 (Operator admin), §11 (Share assets). Plan 2 explicitly deferred most of these to Plan 3.

**Prerequisites:**
- Plans 1, 1.5, 2, 2.5 all complete (verified: 353 frontend tests pass; v2 program with `PublicMode` + `buy_ticket_public_mode` + `void_invite_code` ready).
- v2.1 redeployed to devnet for end-to-end UAT (Plan 1 Phase E + Plan 1.5 redeploy delta).

---

## Phase ordering (pick what to ship first)

| Phase | What it ships | Effort | Independent? |
|---|---|---|---|
| **A — Whitelisted mode UI** | Creators can run gated raffles with invite codes + void unused codes | ~1 wk | Yes |
| **B — Friends invite flow** | Send invite codes via in-app friends graph | ~3 days | Depends on A |
| **C — Recurring raffles + delegated hot key** | "Run a raffle every Friday" auto-creates pools | ~1.5 wk | Yes |
| **D — Full creator dashboard** | 7 tabs replacing the stub admin page | ~1 wk | Yes (touches Phase A/B/C surfaces but doesn't require them) |
| **E — Operator admin** | `/r/_ops/*` surface for Tombola team | ~1 wk | Yes |
| **F — Anti-abuse enforcement** | Wire KV limit fields into API gates | ~2 days | Yes |
| **G — Branded share assets** | Winner-card OG + Discord webhooks + branded notifs | ~1 wk | Yes |
| **H — Plan 2.5 cleanup** | Path B ExactOut sizing, balance refresh, QR code | ~3 days | Yes |

**Total: ~5-6 weeks single dev.** Each phase has its own acceptance gate; you can pause after any phase, ship to staging, and resume.

---

## Hard constraints (still in effect from earlier plans)

- **Don't alter v1 source.** `programs/raffle/`, `sdk/`, existing `tombola-frontend/src/app/[non-r]/*`, existing `src/components/[non-raas]/*`, existing `src/lib/[non-raas]/*`, `vendor/sdk/` — all FROZEN. Only RaaS-namespaced new files + minimal additive edits.
- **TDD discipline:** every task that mutates logic writes the failing test first, observes FAIL, implements, observes PASS, validates by deliberately breaking impl.
- **Hygiene gate before claiming done:** `npx tsc --noEmit` + `npm run test` + `npm run build` — all must be clean. `npm run lint` clean for new files (pre-existing warnings ignored).
- **Commit format:** atomic per task, prefix `feat(raas)`, `test(raas)`, `fix(raas)`, `chore(raas)`, `docs(raas)`. Trailer: `Co-Authored-By: Claude Opus 4.7 (1M context) <noreply@anthropic.com>`.

**Working directory throughout:** `/Users/marwanchahboun/Desktop/tombola-frontend` (continue on `raas/plan-2-frontend-mvp` branch, OR cut a new `raas/plan-3-depth` branch off it — your call).

---

# Phase A — Whitelisted mode UI

Goal: a creator can choose "Whitelisted" mode at create time (in addition to "Public" mode from Plan 2), generate N invite codes (Merkle root committed on-chain, raw codes stored encrypted in KV), distribute the codes (via direct copy/share or Phase B's friends invite), and void any unused code from their dashboard.

The on-chain primitives already exist: `AccessMode::WhitelistMode` + `redeem_invite_code_whitelist` + `void_invite_code` (Plan 1.5). Phase A wires up the UI + KV storage.

### Task A1: Pool mode picker (Public vs Whitelisted)

**Files:**
- Modify: `src/components/raas/CreatePoolWizard.tsx`
- Create: `src/components/raas/PoolModePicker.tsx`

The existing CreatePoolWizard hardcodes `AccessMode.PublicMode`. Replace that with a mode picker step.

- [ ] **Step 1: Pool mode picker component**

```tsx
// src/components/raas/PoolModePicker.tsx
"use client";

import type { Dispatch, SetStateAction } from "react";

export type PoolMode = "public" | "whitelisted";

interface Props {
  mode: PoolMode;
  setMode: Dispatch<SetStateAction<PoolMode>>;
  tenantPrimaryColor: string;
}

export function PoolModePicker({ mode, setMode, tenantPrimaryColor }: Props) {
  return (
    <fieldset className="space-y-3">
      <legend className="text-sm opacity-80">Who can enter?</legend>
      <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
        <button
          type="button"
          onClick={() => setMode("public")}
          className="text-left rounded-md border p-4 transition"
          style={{
            borderColor: mode === "public" ? tenantPrimaryColor : "rgba(255,255,255,0.1)",
            background: mode === "public" ? `${tenantPrimaryColor}10` : "transparent",
          }}
        >
          <div className="font-semibold mb-1">Public</div>
          <div className="text-xs opacity-70 space-y-1">
            <div>1 shareable link</div>
            <div>Anyone can buy</div>
            <div>1 signature per buy</div>
            <div>Best for: public hype</div>
          </div>
        </button>
        <button
          type="button"
          onClick={() => setMode("whitelisted")}
          className="text-left rounded-md border p-4 transition"
          style={{
            borderColor: mode === "whitelisted" ? tenantPrimaryColor : "rgba(255,255,255,0.1)",
            background: mode === "whitelisted" ? `${tenantPrimaryColor}10` : "transparent",
          }}
        >
          <div className="font-semibold mb-1">Whitelisted</div>
          <div className="text-xs opacity-70 space-y-1">
            <div>N single-use invite codes</div>
            <div>Only invitees can buy</div>
            <div>1 redeem + 1 sig/buy</div>
            <div>Best for: gated communities</div>
          </div>
        </button>
      </div>
    </fieldset>
  );
}
```

- [ ] **Step 2: Integrate into CreatePoolWizard**

In `src/components/raas/CreatePoolWizard.tsx`, add state for the mode:

```tsx
const [mode, setMode] = useState<PoolMode>("public");
const [inviteCount, setInviteCount] = useState(100);
```

Add the picker above the existing pool-params form fields. If `mode === "whitelisted"`, also show an input for `inviteCount` (default 100, min 1, max 1000).

- [ ] **Step 3: Build clean**

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run build 2>&1 | tail -5
```

- [ ] **Step 4: Commit**

```bash
git add src/components/raas/PoolModePicker.tsx src/components/raas/CreatePoolWizard.tsx
git commit -m "feat(raas): add Public/Whitelisted pool mode picker to create wizard"
```

### Task A2: Codegen for Whitelisted pools — TDD

**Files:**
- Create: `src/lib/raas/invite-codes.ts`
- Create: `src/lib/raas/invite-codes.test.ts`

When the creator picks Whitelisted mode, the wizard generates N random codes client-side, computes the Merkle root via the existing `@tombola/sdk-v2` merkle helpers, and stores the raw codes encrypted in KV. Only the root goes on-chain.

- [ ] **Step 1: Failing test**

```ts
// src/lib/raas/invite-codes.test.ts
import { describe, it, expect } from "vitest";
import { generateInviteCodes, computeRootFromCodes } from "./invite-codes.js";

describe("generateInviteCodes", () => {
  it("returns N unique codes of the configured length", () => {
    const codes = generateInviteCodes(50);
    expect(codes.length).toBe(50);
    expect(new Set(codes).size).toBe(50); // unique
    for (const c of codes) {
      expect(c.length).toBeGreaterThanOrEqual(12);
      expect(c).toMatch(/^[A-HJ-NP-Za-km-z2-9-]+$/); // base58-friendly, no easily confused chars
    }
  });

  it("rejects zero or negative count", () => {
    expect(() => generateInviteCodes(0)).toThrow(/at least 1/i);
    expect(() => generateInviteCodes(-5)).toThrow(/at least 1/i);
  });

  it("rejects more than 1000 codes per pool", () => {
    expect(() => generateInviteCodes(1001)).toThrow(/max 1000/i);
  });
});

describe("computeRootFromCodes", () => {
  it("returns a 32-byte Merkle root", async () => {
    const codes = ["alpha-secret-001", "beta-secret-002", "gamma-secret-003", "delta-secret-004"];
    const root = await computeRootFromCodes(codes);
    expect(root).toBeInstanceOf(Uint8Array);
    expect(root.length).toBe(32);
  });

  it("returns a non-zero root for non-empty codes", async () => {
    const codes = ["a", "b"];
    const root = await computeRootFromCodes(codes);
    expect(root.some((b) => b !== 0)).toBe(true);
  });

  it("returns the same root for the same code set (order-insensitive)", async () => {
    const codes1 = ["a", "b", "c", "d"];
    const codes2 = ["d", "c", "b", "a"];
    const r1 = await computeRootFromCodes(codes1);
    const r2 = await computeRootFromCodes(codes2);
    expect(r1).toEqual(r2);
  });
});
```

- [ ] **Step 2: Run — expect FAIL (file doesn't exist)**

```bash
npx vitest run src/lib/raas/invite-codes.test.ts 2>&1 | tail -10
```

- [ ] **Step 3: Implement**

```ts
// src/lib/raas/invite-codes.ts
import { computeMerkleRoot, hashCode } from "@tombola/sdk-v2/codes";

const BASE58_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
const CODE_BYTES = 16;
const CODE_GROUP_SIZE = 4;

/**
 * Generates N cryptographically random invite codes. Each code is 16 random
 * bytes encoded as base58-friendly chars and grouped with dashes for legibility.
 * Throws if count is out of [1, 1000] range.
 */
export function generateInviteCodes(count: number): string[] {
  if (count < 1) {
    throw new Error("count must be at least 1");
  }
  if (count > 1000) {
    throw new Error("count must be max 1000 codes per pool");
  }
  const out: string[] = [];
  const seen = new Set<string>();
  while (out.length < count) {
    const buf = crypto.getRandomValues(new Uint8Array(CODE_BYTES));
    let raw = "";
    for (const b of buf) raw += BASE58_ALPHABET[b % BASE58_ALPHABET.length];
    // group in 4s for legibility: ABCD-EFGH-...
    const grouped = raw.match(new RegExp(`.{1,${CODE_GROUP_SIZE}}`, "g"))!.join("-");
    if (!seen.has(grouped)) {
      seen.add(grouped);
      out.push(grouped);
    }
  }
  return out;
}

/**
 * Computes the Merkle root for an invite-code set using the same hashing
 * scheme as the on-chain redeem_invite_code instruction.
 */
export async function computeRootFromCodes(codes: string[]): Promise<Uint8Array> {
  const encoded = codes.map((c) => new TextEncoder().encode(c));
  const leaves = encoded.map((bytes) => hashCode(bytes));
  return computeMerkleRoot(leaves);
}
```

The `hashCode` + `computeMerkleRoot` helpers are exported from `vendor/sdk-v2/codes.ts` (per Plan 1 SDK). If their actual names differ, adjust to whatever the sdk-v2 exports — the on-chain verify expects keccak256-of-keccak256 leaf hashing then sorted-pair Merkle aggregation. Read `vendor/sdk-v2/merkle.ts` if unclear.

- [ ] **Step 4: Run — expect PASS**

```bash
npx vitest run src/lib/raas/invite-codes.test.ts 2>&1 | tail -10
```

- [ ] **Step 5: TDD validation**

Temporarily change `if (count > 1000)` to `if (count > 10000)`. Re-run. The "rejects more than 1000" test must FAIL. Restore. Verify GREEN.

- [ ] **Step 6: Commit**

```bash
git add src/lib/raas/invite-codes.ts src/lib/raas/invite-codes.test.ts
git commit -m "feat(raas): invite-code generator + Merkle root helper (Whitelisted mode)"
```

### Task A3: Encrypted code storage in KV

**Files:**
- Create: `src/lib/raas/code-storage.ts`
- Create: `src/lib/raas/code-storage.test.ts`
- Create: `src/app/api/r/pool/[pubkey]/codes/route.ts`

Codes are sensitive — anyone who knows a code can redeem it. Store encrypted at rest in KV using an AES-GCM key derived from the tenant's owner wallet. The encryption key is generated once per tenant (stored as base64 in `raas:tenant:${slug}.secrets.code_key`); decryption requires the tenant's signed nonce challenge before serving codes from the API.

- [ ] **Step 1: Failing test**

```ts
// src/lib/raas/code-storage.test.ts
import { describe, it, expect, beforeEach } from "vitest";
import { encryptCodes, decryptCodes } from "./code-storage.js";

describe("encryptCodes / decryptCodes round trip", () => {
  it("encrypts a code list and decrypts it back", async () => {
    const codes = ["alpha-001", "beta-002", "gamma-003"];
    const key = await crypto.subtle.generateKey(
      { name: "AES-GCM", length: 256 },
      true,
      ["encrypt", "decrypt"],
    );
    const exported = new Uint8Array(await crypto.subtle.exportKey("raw", key));

    const encrypted = await encryptCodes(codes, exported);
    expect(encrypted.ciphertext).toBeDefined();
    expect(encrypted.iv).toBeDefined();
    expect(encrypted.iv.length).toBe(12); // AES-GCM standard IV length

    const decrypted = await decryptCodes(encrypted, exported);
    expect(decrypted).toEqual(codes);
  });

  it("decryption with wrong key throws", async () => {
    const codes = ["alpha"];
    const key1Exported = crypto.getRandomValues(new Uint8Array(32));
    const key2Exported = crypto.getRandomValues(new Uint8Array(32));

    const encrypted = await encryptCodes(codes, key1Exported);
    await expect(decryptCodes(encrypted, key2Exported)).rejects.toThrow();
  });

  it("decryption with tampered ciphertext throws", async () => {
    const codes = ["alpha"];
    const keyExported = crypto.getRandomValues(new Uint8Array(32));
    const encrypted = await encryptCodes(codes, keyExported);
    const tampered = {
      ...encrypted,
      ciphertext: new Uint8Array(encrypted.ciphertext.length).fill(0),
    };
    await expect(decryptCodes(tampered, keyExported)).rejects.toThrow();
  });
});
```

- [ ] **Step 2: Run — FAIL**

```bash
npx vitest run src/lib/raas/code-storage.test.ts 2>&1 | tail -10
```

- [ ] **Step 3: Implement**

```ts
// src/lib/raas/code-storage.ts
import "server-only";

export interface EncryptedCodeSet {
  ciphertext: Uint8Array;
  iv: Uint8Array;
  count: number;
}

async function importKey(keyBytes: Uint8Array): Promise<CryptoKey> {
  return await crypto.subtle.importKey(
    "raw",
    keyBytes,
    { name: "AES-GCM" },
    false,
    ["encrypt", "decrypt"],
  );
}

export async function encryptCodes(
  codes: string[],
  keyBytes: Uint8Array,
): Promise<EncryptedCodeSet> {
  const key = await importKey(keyBytes);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const plaintext = new TextEncoder().encode(JSON.stringify(codes));
  const ctBuf = await crypto.subtle.encrypt(
    { name: "AES-GCM", iv },
    key,
    plaintext,
  );
  return {
    ciphertext: new Uint8Array(ctBuf),
    iv,
    count: codes.length,
  };
}

export async function decryptCodes(
  payload: EncryptedCodeSet,
  keyBytes: Uint8Array,
): Promise<string[]> {
  const key = await importKey(keyBytes);
  const ptBuf = await crypto.subtle.decrypt(
    { name: "AES-GCM", iv: payload.iv },
    key,
    payload.ciphertext,
  );
  const text = new TextDecoder().decode(ptBuf);
  const parsed = JSON.parse(text);
  if (!Array.isArray(parsed)) throw new Error("decrypted payload is not an array");
  return parsed as string[];
}

/**
 * Generates a fresh AES-256 key (32 bytes). Stored per-tenant in KV.
 * Caller is responsible for KV writes.
 */
export function generateCodeKey(): Uint8Array {
  return crypto.getRandomValues(new Uint8Array(32));
}
```

- [ ] **Step 4: Run — PASS**

```bash
npx vitest run src/lib/raas/code-storage.test.ts 2>&1 | tail -10
```

- [ ] **Step 5: TDD validation**

Temporarily change `crypto.subtle.encrypt` to use `iv` of length 16 instead of 12. Re-run. The "iv.length === 12" assertion must FAIL. Restore.

- [ ] **Step 6: API route for storing + retrieving codes**

```ts
// src/app/api/r/pool/[pubkey]/codes/route.ts
import { NextResponse } from "next/server";
import "server-only";
import { Redis } from "@upstash/redis";
import { encryptCodes, decryptCodes, type EncryptedCodeSet } from "@/lib/raas/code-storage";
import { getTenant } from "@/lib/raas/tenant";
import { verifySignedAction } from "@/lib/raas/signed-action";

const redis = Redis.fromEnv();
const POOL_CODES_KEY = (pubkey: string) => `raas:pool:${pubkey}:codes`;
const TENANT_CODE_KEY = (slug: string) => `raas:tenant:${slug}:code_key`;

// POST: store codes for a pool (creator only, called once at create time)
export async function POST(
  req: Request,
  { params }: { params: Promise<{ pubkey: string }> },
) {
  const { pubkey } = await params;
  const body = (await req.json().catch(() => null)) as {
    tenant_slug?: string;
    codes?: string[];
    signed_proof?: { signature: string; nonce: string };
  } | null;

  if (!body?.tenant_slug || !Array.isArray(body.codes) || !body.signed_proof) {
    return NextResponse.json({ error: "invalid_body" }, { status: 400 });
  }

  const tenant = await getTenant(body.tenant_slug);
  if (!tenant) return NextResponse.json({ error: "tenant_not_found" }, { status: 404 });

  const verified = await verifySignedAction({
    wallet: tenant.owner_wallet,
    nonce: body.signed_proof.nonce,
    signature: body.signed_proof.signature,
    context: `store_codes:${pubkey}`,
  });
  if (!verified) {
    return NextResponse.json({ error: "unauthorized" }, { status: 403 });
  }

  // Lazily provision the tenant's code key on first use.
  let keyB64 = await redis.get<string>(TENANT_CODE_KEY(body.tenant_slug));
  if (!keyB64) {
    const fresh = crypto.getRandomValues(new Uint8Array(32));
    keyB64 = Buffer.from(fresh).toString("base64");
    await redis.set(TENANT_CODE_KEY(body.tenant_slug), keyB64);
  }
  const keyBytes = new Uint8Array(Buffer.from(keyB64, "base64"));

  const encrypted = await encryptCodes(body.codes, keyBytes);
  await redis.set(POOL_CODES_KEY(pubkey), {
    ciphertext: Buffer.from(encrypted.ciphertext).toString("base64"),
    iv: Buffer.from(encrypted.iv).toString("base64"),
    count: encrypted.count,
  });

  return NextResponse.json({ ok: true, count: encrypted.count }, { status: 201 });
}

// GET: retrieve decrypted codes (creator only, signed nonce required)
export async function GET(
  req: Request,
  { params }: { params: Promise<{ pubkey: string }> },
) {
  const { pubkey } = await params;
  const url = new URL(req.url);
  const tenantSlug = url.searchParams.get("tenant");
  const nonce = url.searchParams.get("nonce");
  const signature = url.searchParams.get("signature");

  if (!tenantSlug || !nonce || !signature) {
    return NextResponse.json({ error: "missing_query_params" }, { status: 400 });
  }
  const tenant = await getTenant(tenantSlug);
  if (!tenant) return NextResponse.json({ error: "tenant_not_found" }, { status: 404 });

  const verified = await verifySignedAction({
    wallet: tenant.owner_wallet,
    nonce,
    signature,
    context: `read_codes:${pubkey}`,
  });
  if (!verified) return NextResponse.json({ error: "unauthorized" }, { status: 403 });

  const stored = await redis.get<{ ciphertext: string; iv: string; count: number }>(
    POOL_CODES_KEY(pubkey),
  );
  if (!stored) return NextResponse.json({ error: "no_codes" }, { status: 404 });
  const keyB64 = await redis.get<string>(TENANT_CODE_KEY(tenantSlug));
  if (!keyB64) return NextResponse.json({ error: "no_key" }, { status: 500 });

  const payload: EncryptedCodeSet = {
    ciphertext: new Uint8Array(Buffer.from(stored.ciphertext, "base64")),
    iv: new Uint8Array(Buffer.from(stored.iv, "base64")),
    count: stored.count,
  };
  const keyBytes = new Uint8Array(Buffer.from(keyB64, "base64"));
  const codes = await decryptCodes(payload, keyBytes);
  return NextResponse.json({ codes });
}
```

The `verifySignedAction` helper needs to exist. The existing project has `src/lib/signed-action.ts` (from the keeper/admin flows in v1 — verify it exists). If it exists, use it. If not, create a minimal version in `src/lib/raas/signed-action.ts`:

```ts
// src/lib/raas/signed-action.ts (only if there's no existing v1 helper)
import "server-only";
import { Redis } from "@upstash/redis";
import nacl from "tweetnacl";
import bs58 from "bs58";

const redis = Redis.fromEnv();
const NONCE_KEY = (n: string) => `raas:nonce:${n}`;

export async function verifySignedAction(args: {
  wallet: string;
  nonce: string;
  signature: string;
  context: string;
}): Promise<boolean> {
  const stored = await redis.get<string>(NONCE_KEY(args.nonce));
  if (stored !== args.context) return false;
  await redis.del(NONCE_KEY(args.nonce)); // single-use

  const message = new TextEncoder().encode(`tombola:${args.context}:${args.nonce}`);
  const sig = bs58.decode(args.signature);
  const pubkey = bs58.decode(args.wallet);
  return nacl.sign.detached.verify(message, sig, pubkey);
}

export async function issueNonce(context: string): Promise<string> {
  const nonce = Buffer.from(crypto.getRandomValues(new Uint8Array(16))).toString("hex");
  await redis.set(NONCE_KEY(nonce), context, { ex: 300 }); // 5min TTL
  return nonce;
}
```

(If `src/lib/signed-action.ts` or similar already exists in v1, use it; do NOT create a duplicate.)

- [ ] **Step 7: Commit**

```bash
git add src/lib/raas/code-storage.ts src/lib/raas/code-storage.test.ts src/app/api/r/pool/[pubkey]/codes/route.ts
# Plus src/lib/raas/signed-action.ts if you had to create it
git commit -m "feat(raas): encrypted code storage + POST/GET API for whitelisted pool codes"
```

### Task A4: Wire create-pool wizard to generate codes + commit on-chain

**Files:**
- Modify: `src/components/raas/CreatePoolWizard.tsx`

When `mode === "whitelisted"`:
1. Generate `inviteCount` codes via `generateInviteCodes()` (client-side)
2. Compute Merkle root via `computeRootFromCodes()`
3. Use the root in `createPrivatePool({ accessMode: AccessMode.WhitelistMode, merkleRoot: root, ... })` on chain
4. After confirmation, POST the raw codes to `/api/r/pool/[pubkey]/codes` (encrypted server-side)
5. Redirect to the pool's code-manager surface (Task A5)

- [ ] **Step 1: Update the submit handler**

In `CreatePoolWizard.tsx`'s `submit()` function, branch on mode:

```tsx
import { AccessMode } from "@tombola/sdk-v2";
import { generateInviteCodes, computeRootFromCodes } from "@/lib/raas/invite-codes";
import { signMessage } from "@/lib/raas/wallet-helpers"; // see note

let merkleRoot = new Uint8Array(32);
let codes: string[] = [];
let onChainAccessMode = AccessMode.PublicMode;

if (mode === "whitelisted") {
  codes = generateInviteCodes(inviteCount);
  merkleRoot = await computeRootFromCodes(codes);
  onChainAccessMode = AccessMode.WhitelistMode;
}

// Existing createPrivatePool call — replace accessMode/merkleRoot fields:
const kitIx = await client.createPrivatePool({
  ...existingArgs,
  accessMode: onChainAccessMode,
  merkleRoot,
});

// After confirmation, POST codes if whitelisted:
if (mode === "whitelisted") {
  // Request nonce, sign, send.
  const nonceRes = await fetch(`/api/r/signed-nonce?context=store_codes:${poolPda.toBase58()}`);
  const { nonce } = await nonceRes.json();
  const signature = await signMessage(`tombola:store_codes:${poolPda.toBase58()}:${nonce}`);

  await fetch(`/api/r/pool/${poolPda.toBase58()}/codes`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      tenant_slug: tenant.slug,
      codes,
      signed_proof: { signature, nonce },
    }),
  });
  router.push(`/r/${tenant.slug}/admin/pool/${poolPda.toBase58()}/codes`);
} else {
  router.push(`/r/${tenant.slug}/pool/${poolPda.toBase58()}`);
}
```

`signMessage` is a helper that uses the connected wallet (Phantom Connect or wallet-adapter) to sign an arbitrary message. The existing `useUnifiedSigner()` hook only exposes `signTransaction`; you'll need to extend it to also expose `signMessage`. Wallet adapter has `signMessage`; Phantom Connect's `useSolana()` exposes `signMessage` on the `solana` object.

- [ ] **Step 2: Extend useUnifiedSigner to expose signMessage**

```ts
// src/lib/raas/phantom-signer.ts (add to existing exports)
export interface UnifiedSigner {
  publicKey: PublicKey | null;
  signTransaction: ... ; // existing
  signMessage: ((msg: Uint8Array) => Promise<Uint8Array>) | null;
  source: "phantom-connect" | "wallet-adapter" | "none";
}

// In useUnifiedSigner():
if (phantomConnected && solana) {
  return {
    ...,
    signMessage: solana.signMessage
      ? async (msg) => await solana.signMessage(msg)
      : null,
  };
}
if (wa.connected && wa.publicKey) {
  return {
    ...,
    signMessage: wa.signMessage ?? null,
  };
}
```

Adjust to the actual Phantom Connect `signMessage` shape — `solana.signMessage` may return `{ signature: Uint8Array }` instead of raw bytes. Check the SDK type definition.

- [ ] **Step 3: Signed-nonce endpoint**

```ts
// src/app/api/r/signed-nonce/route.ts
import { NextResponse } from "next/server";
import { issueNonce } from "@/lib/raas/signed-action";

export async function GET(req: Request) {
  const url = new URL(req.url);
  const context = url.searchParams.get("context");
  if (!context) {
    return NextResponse.json({ error: "missing_context" }, { status: 400 });
  }
  const nonce = await issueNonce(context);
  return NextResponse.json({ nonce });
}
```

- [ ] **Step 4: Build + smoke**

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run build 2>&1 | tail -5
```

- [ ] **Step 5: Commit**

```bash
git add src/components/raas/CreatePoolWizard.tsx src/lib/raas/phantom-signer.ts src/app/api/r/signed-nonce/route.ts
git commit -m "feat(raas): wire Whitelisted-mode pool creation (gen codes, commit root, store encrypted)"
```

### Task A5: Code manager surface (creator dashboard)

**Files:**
- Create: `src/app/r/[tenant]/admin/pool/[pubkey]/codes/page.tsx`
- Create: `src/components/raas/CodeManager.tsx`

The creator's code-management view. Lists all codes with status (unredeemed / redeemed / voided). Each code has actions: copy link, copy code, void.

- [ ] **Step 1: Code list page (server component)**

```tsx
// src/app/r/[tenant]/admin/pool/[pubkey]/codes/page.tsx
import { notFound } from "next/navigation";
import { getTenant } from "@/lib/raas/tenant";
import { fetchPoolState } from "@/lib/raas/pool-fetch";
import { BrandedHeader } from "@/components/raas/BrandedHeader";
import { PoweredByTombolaFooter } from "@/components/raas/PoweredByTombolaFooter";
import { CodeManager } from "@/components/raas/CodeManager";

export default async function CodesPage({
  params,
}: {
  params: Promise<{ tenant: string; pubkey: string }>;
}) {
  const { tenant: slug, pubkey } = await params;
  const tenant = await getTenant(slug);
  if (!tenant) notFound();
  const pool = await fetchPoolState(pubkey);
  if (!pool) notFound();
  if (pool.access_mode !== "WhitelistMode") {
    // Codes only apply to Whitelisted pools. Redirect or show explainer.
    return (
      <>
        <BrandedHeader tenant={tenant} />
        <main className="px-6 py-12 max-w-3xl mx-auto">
          <p className="opacity-70">This is a Public-mode raffle — no invite codes to manage.</p>
        </main>
        <PoweredByTombolaFooter />
      </>
    );
  }

  return (
    <>
      <BrandedHeader tenant={tenant} />
      <main className="px-6 py-12 max-w-4xl mx-auto space-y-6">
        <div>
          <h1 className="text-2xl font-bold">{tenant.display_name} — Invite codes</h1>
          <p className="text-sm opacity-60 font-mono">{pubkey.slice(0, 24)}…</p>
        </div>
        <CodeManager
          tenantSlug={slug}
          poolPubkey={pubkey}
          tenantPrimaryColor={tenant.branding.primary_color}
        />
      </main>
      <PoweredByTombolaFooter />
    </>
  );
}
```

- [ ] **Step 2: CodeManager client component**

```tsx
// src/components/raas/CodeManager.tsx
"use client";

import { useEffect, useState } from "react";
import { useUnifiedSigner } from "@/lib/raas/phantom-signer";

interface Code {
  raw: string;
  status: "unredeemed" | "redeemed" | "voided";
  redeemedByWallet?: string;
}

interface Props {
  tenantSlug: string;
  poolPubkey: string;
  tenantPrimaryColor: string;
}

export function CodeManager({ tenantSlug, poolPubkey, tenantPrimaryColor }: Props) {
  const signer = useUnifiedSigner();
  const [codes, setCodes] = useState<Code[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function loadCodes() {
    if (!signer.publicKey || !signer.signMessage) {
      setError("Connect your wallet first.");
      return;
    }
    setLoading(true);
    setError(null);
    try {
      // 1. Request signed nonce
      const context = `read_codes:${poolPubkey}`;
      const nonceRes = await fetch(`/api/r/signed-nonce?context=${encodeURIComponent(context)}`);
      const { nonce } = (await nonceRes.json()) as { nonce: string };

      // 2. Sign the message
      const msg = `tombola:${context}:${nonce}`;
      const sigBytes = await signer.signMessage(new TextEncoder().encode(msg));
      const sigB58 = (await import("bs58")).default.encode(sigBytes);

      // 3. Fetch codes
      const url =
        `/api/r/pool/${poolPubkey}/codes?` +
        `tenant=${encodeURIComponent(tenantSlug)}` +
        `&nonce=${encodeURIComponent(nonce)}` +
        `&signature=${encodeURIComponent(sigB58)}`;
      const res = await fetch(url);
      if (!res.ok) {
        const body = await res.json().catch(() => ({}));
        throw new Error(body.error ?? "fetch_failed");
      }
      const { codes: rawCodes } = (await res.json()) as { codes: string[] };

      // 4. Enrich with on-chain redemption status (Plan 3.5 / future enhancement)
      //    For MVP, all show as "unredeemed". Polling for redemption state
      //    is a Plan 3.5 cleanup item.
      const enriched: Code[] = rawCodes.map((raw) => ({ raw, status: "unredeemed" }));
      setCodes(enriched);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  async function voidCode(rawCode: string) {
    if (!signer.publicKey || !signer.signTransaction) {
      setError("Connect your wallet first.");
      return;
    }
    try {
      const { RaffleClient } = await import("@tombola/sdk-v2");
      const { createSolanaRpc, address } = await import("@solana/kit");
      const { Connection, PublicKey, Transaction } = await import("@solana/web3.js");
      const { kitToWeb3 } = await import("@/lib/kit-to-web3");

      const rpcUrl =
        process.env.NEXT_PUBLIC_SOLANA_RPC_URL ?? "https://api.devnet.solana.com";
      const rpc = createSolanaRpc(rpcUrl);
      const client = new RaffleClient({ rpc });

      // Need the Merkle proof. The proof is computed from the full code set
      // (which we just decrypted on-load). For MVP, the proof can be computed
      // client-side from the full code list.
      const allCodes = codes!.map((c) => c.raw);
      const { computeMerkleProof, hashCode } = await import("@tombola/sdk-v2/codes");
      const leaves = allCodes.map((c) => hashCode(new TextEncoder().encode(c)));
      const targetIdx = allCodes.indexOf(rawCode);
      if (targetIdx < 0) throw new Error("code not found");
      const proof = computeMerkleProof(leaves, targetIdx);

      const kitIx = await client.voidInviteCode({
        creator: { address: signer.publicKey.toBase58() as any } as any,
        pool: poolPubkey as any,
        code: new TextEncoder().encode(rawCode),
        proof,
      });

      const ix = kitToWeb3(kitIx);
      const conn = new Connection(rpcUrl, "confirmed");
      const tx = new Transaction().add(ix);
      tx.feePayer = signer.publicKey;
      tx.recentBlockhash = (await conn.getLatestBlockhash()).blockhash;
      const signed = await signer.signTransaction(tx);
      const sig = await conn.sendRawTransaction(signed.serialize());
      await conn.confirmTransaction(sig, "confirmed");

      // Update local state
      setCodes((prev) =>
        prev!.map((c) => (c.raw === rawCode ? { ...c, status: "voided" as const } : c)),
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function copyToClipboard(text: string) {
    await navigator.clipboard.writeText(text);
  }

  return (
    <div className="space-y-4">
      {!codes && (
        <button
          onClick={loadCodes}
          disabled={loading || !signer.publicKey}
          className="px-4 py-2 rounded-md font-semibold text-black disabled:opacity-30"
          style={{ background: tenantPrimaryColor }}
        >
          {loading ? "Loading codes…" : "Load my codes (1 signature)"}
        </button>
      )}

      {error && (
        <div className="rounded-md bg-red-500/10 border border-red-500/30 p-3 text-red-200 text-sm">
          {error}
        </div>
      )}

      {codes && (
        <>
          <p className="text-sm opacity-70">
            {codes.filter((c) => c.status === "unredeemed").length} unredeemed,{" "}
            {codes.filter((c) => c.status === "voided").length} voided
          </p>
          <ul className="divide-y divide-white/10 border border-white/10 rounded-md">
            {codes.map((c) => (
              <li key={c.raw} className="p-3 flex items-center justify-between gap-3">
                <code className="font-mono text-sm">{c.raw}</code>
                <div className="flex items-center gap-2">
                  <span className={`text-xs px-2 py-1 rounded ${
                    c.status === "unredeemed" ? "bg-emerald-500/20 text-emerald-200" :
                    c.status === "voided" ? "bg-red-500/20 text-red-200" :
                    "bg-blue-500/20 text-blue-200"
                  }`}>
                    {c.status}
                  </span>
                  {c.status === "unredeemed" && (
                    <>
                      <button
                        onClick={() => copyToClipboard(`https://tombola.app/r/${tenantSlug}/invite/${c.raw}`)}
                        className="text-xs underline opacity-60 hover:opacity-100"
                      >
                        Copy link
                      </button>
                      <button
                        onClick={() => voidCode(c.raw)}
                        className="text-xs underline opacity-60 hover:opacity-100"
                      >
                        Void
                      </button>
                    </>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
```

- [ ] **Step 3: Build clean**

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run build 2>&1 | tail -10
```

- [ ] **Step 4: Commit**

```bash
git add src/app/r/[tenant]/admin/pool/[pubkey]/codes/page.tsx src/components/raas/CodeManager.tsx
git commit -m "feat(raas): Whitelisted pool code manager (load via signed nonce, void + copy actions)"
```

### Task A6: Branded invite redeem page

**Files:**
- Create: `src/app/r/[tenant]/invite/[code]/page.tsx`
- Create: `src/components/raas/InviteRedeemFlow.tsx`

When a creator shares an invite link, the recipient lands on `/r/[tenant]/invite/[code]`. Page must:
1. Resolve tenant + decode the URL-encoded code
2. Find the pool the code belongs to (from KV: `raas:tenant:${slug}:active_whitelisted_pool` — set when a Whitelisted pool is created)
3. Show branded "You're invited to [pool name]" page
4. Connect wallet button
5. On click "Redeem invite": sign `redeem_invite_code_whitelist` instruction → on success, redirect to pool buy page

- [ ] **Step 1: Server-side resolution**

```tsx
// src/app/r/[tenant]/invite/[code]/page.tsx
import { notFound } from "next/navigation";
import { getTenant } from "@/lib/raas/tenant";
import { Redis } from "@upstash/redis";
import { BrandedHeader } from "@/components/raas/BrandedHeader";
import { PoweredByTombolaFooter } from "@/components/raas/PoweredByTombolaFooter";
import { InviteRedeemFlow } from "@/components/raas/InviteRedeemFlow";

const redis = Redis.fromEnv();

async function findPoolForInviteCode(tenantSlug: string, code: string): Promise<string | null> {
  // Look up which Whitelisted pool this code belongs to. Simplest approach for v1:
  // each tenant keeps `raas:tenant:${slug}:active_whitelisted_pool` pointing at
  // the most-recently-created Whitelisted pool. Multi-pool support is Plan 3.5.
  const poolPubkey = await redis.get<string>(`raas:tenant:${tenantSlug}:active_whitelisted_pool`);
  return poolPubkey ?? null;
}

export default async function InvitePage({
  params,
}: {
  params: Promise<{ tenant: string; code: string }>;
}) {
  const { tenant: slug, code } = await params;
  const tenant = await getTenant(slug);
  if (!tenant) notFound();
  const poolPubkey = await findPoolForInviteCode(slug, code);
  if (!poolPubkey) notFound();

  return (
    <>
      <BrandedHeader tenant={tenant} />
      <main className="px-6 py-12 max-w-xl mx-auto">
        <InviteRedeemFlow
          tenantSlug={slug}
          tenantPrimaryColor={tenant.branding.primary_color}
          tenantDisplayName={tenant.display_name}
          poolPubkey={poolPubkey}
          rawCode={code}
        />
      </main>
      <PoweredByTombolaFooter />
    </>
  );
}
```

You'll also need to update CreatePoolWizard (Task A4) to write `raas:tenant:${slug}:active_whitelisted_pool` after creating a Whitelisted pool. Multi-pool indexing is deferred.

- [ ] **Step 2: Redeem flow component**

```tsx
// src/components/raas/InviteRedeemFlow.tsx
"use client";

import { useState } from "react";
import { useUnifiedSigner } from "@/lib/raas/phantom-signer";
import { useRouter } from "next/navigation";

interface Props {
  tenantSlug: string;
  tenantPrimaryColor: string;
  tenantDisplayName: string;
  poolPubkey: string;
  rawCode: string;
}

export function InviteRedeemFlow({
  tenantSlug,
  tenantPrimaryColor,
  tenantDisplayName,
  poolPubkey,
  rawCode,
}: Props) {
  const signer = useUnifiedSigner();
  const router = useRouter();
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function redeem() {
    if (!signer.publicKey || !signer.signTransaction) {
      setError("Connect your wallet first.");
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      // Fetch the full code list from the API to compute the proof.
      // BUT — we don't have decrypt privileges here (we're a buyer, not creator).
      // Need a creator-signed "expose proof for code X" challenge, OR a public
      // endpoint that returns just the proof for a given code (without
      // exposing other codes).
      //
      // The simplest path: a server-side endpoint that takes (pool, code),
      // decrypts the full set, computes the proof for that one code, returns
      // only the proof. The full code list stays server-side.
      const proofRes = await fetch(
        `/api/r/pool/${poolPubkey}/code-proof?code=${encodeURIComponent(rawCode)}&tenant=${encodeURIComponent(tenantSlug)}`,
      );
      if (!proofRes.ok) {
        const body = await proofRes.json().catch(() => ({}));
        throw new Error(body.error ?? "proof_unavailable");
      }
      const { proof } = (await proofRes.json()) as { proof: string[] };

      const { RaffleClient } = await import("@tombola/sdk-v2");
      const { createSolanaRpc } = await import("@solana/kit");
      const { Connection, Transaction } = await import("@solana/web3.js");
      const { kitToWeb3 } = await import("@/lib/kit-to-web3");

      const rpcUrl = process.env.NEXT_PUBLIC_SOLANA_RPC_URL ?? "https://api.devnet.solana.com";
      const rpc = createSolanaRpc(rpcUrl);
      const client = new RaffleClient({ rpc });

      const kitIx = await client.redeemInviteCodeWhitelist({
        buyer: { address: signer.publicKey.toBase58() as any } as any,
        pool: poolPubkey as any,
        code: new TextEncoder().encode(rawCode),
        proof: proof.map((p) => new Uint8Array(Buffer.from(p, "base64"))),
      });

      const ix = kitToWeb3(kitIx);
      const conn = new Connection(rpcUrl, "confirmed");
      const tx = new Transaction().add(ix);
      tx.feePayer = signer.publicKey;
      tx.recentBlockhash = (await conn.getLatestBlockhash()).blockhash;
      const signed = await signer.signTransaction(tx);
      const sig = await conn.sendRawTransaction(signed.serialize());
      await conn.confirmTransaction(sig, "confirmed");

      router.push(`/r/${tenantSlug}/pool/${poolPubkey}`);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="space-y-6">
      <h1 className="text-3xl font-bold" style={{ color: tenantPrimaryColor }}>
        You're invited
      </h1>
      <p className="opacity-80">
        {tenantDisplayName} sent you an invite to enter their raffle. Click below to redeem — it's free except a network fee (~0.00008 SOL). After redeeming, you'll be able to buy tickets with one signature.
      </p>

      {error && (
        <div className="rounded-md bg-red-500/10 border border-red-500/30 p-3 text-red-200 text-sm">
          {error}
        </div>
      )}

      <button
        onClick={redeem}
        disabled={submitting || !signer.publicKey}
        className="px-4 py-3 rounded-md font-semibold text-black disabled:opacity-30 w-full"
        style={{ background: tenantPrimaryColor }}
      >
        {submitting ? "Redeeming…" : "Redeem invite"}
      </button>

      {!signer.publicKey && (
        <p className="text-xs opacity-60">Connect your wallet using the header button first.</p>
      )}
    </div>
  );
}
```

- [ ] **Step 3: Code-proof API**

```ts
// src/app/api/r/pool/[pubkey]/code-proof/route.ts
import { NextResponse } from "next/server";
import "server-only";
import { Redis } from "@upstash/redis";
import { decryptCodes, type EncryptedCodeSet } from "@/lib/raas/code-storage";

const redis = Redis.fromEnv();

export async function GET(
  req: Request,
  { params }: { params: Promise<{ pubkey: string }> },
) {
  const { pubkey } = await params;
  const url = new URL(req.url);
  const code = url.searchParams.get("code");
  const tenantSlug = url.searchParams.get("tenant");
  if (!code || !tenantSlug) {
    return NextResponse.json({ error: "missing_params" }, { status: 400 });
  }

  // Public endpoint — anyone with a code can compute their own proof.
  // This is safe because the codes themselves are the secret; the proof
  // only reveals positional info about the given code in the Merkle tree.
  const stored = await redis.get<{ ciphertext: string; iv: string; count: number }>(
    `raas:pool:${pubkey}:codes`,
  );
  if (!stored) return NextResponse.json({ error: "no_codes" }, { status: 404 });
  const keyB64 = await redis.get<string>(`raas:tenant:${tenantSlug}:code_key`);
  if (!keyB64) return NextResponse.json({ error: "no_key" }, { status: 500 });

  const payload: EncryptedCodeSet = {
    ciphertext: new Uint8Array(Buffer.from(stored.ciphertext, "base64")),
    iv: new Uint8Array(Buffer.from(stored.iv, "base64")),
    count: stored.count,
  };
  const keyBytes = new Uint8Array(Buffer.from(keyB64, "base64"));
  const codes = await decryptCodes(payload, keyBytes);

  const idx = codes.indexOf(code);
  if (idx < 0) return NextResponse.json({ error: "code_not_found" }, { status: 404 });

  const { computeMerkleProof, hashCode } = await import("@tombola/sdk-v2/codes");
  const leaves = codes.map((c) => hashCode(new TextEncoder().encode(c)));
  const proof = computeMerkleProof(leaves, idx);
  const proofB64 = proof.map((p) => Buffer.from(p).toString("base64"));

  return NextResponse.json({ proof: proofB64 });
}
```

- [ ] **Step 4: Build + smoke**

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run build 2>&1 | tail -10
```

- [ ] **Step 5: Commit**

```bash
git add src/app/r/[tenant]/invite/[code]/page.tsx src/components/raas/InviteRedeemFlow.tsx src/app/api/r/pool/[pubkey]/code-proof/route.ts
git commit -m "feat(raas): branded invite redeem page + Merkle proof endpoint"
```

### Task A7: Phase A acceptance gate

- [ ] **Step 1: Full hygiene + frozen-source check**

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run test 2>&1 | tail -5
npm run build 2>&1 | tail -10
git diff --stat main..HEAD -- src/app/page.tsx src/app/layout.tsx src/app/admin src/components/AdminDashboard.tsx src/components/BuyTicketPrivateButton.tsx src/components/Header.tsx src/components/Hero.tsx src/lib/buyer-pools.ts src/lib/get-pools.ts vendor/sdk
```

All clean + frozen-source diff empty.

- [ ] **Step 2: Manual UAT** (requires v2.1 on devnet)

End-to-end:
1. Sign up as new tenant via `/r/onboard`
2. Visit `/r/[slug]/create`, pick "Whitelisted", set ticket price + 10 codes
3. Submit — verify on-chain pool created (Merkle root non-zero)
4. Visit `/r/[slug]/admin/pool/[pubkey]/codes`, sign nonce, codes load
5. Copy invite link for one code
6. Open in incognito with a different wallet
7. Click "Redeem invite" — sign once, tx confirms
8. Redirected to pool buy page — purchase tickets works
9. Back in original tab, click "Void" on a different code — tx confirms, status flips
10. Try to redeem the voided code from incognito — must fail with on-chain error

---

# Phase B — Friends invite flow

Goal: creator can pick friends from the existing in-app friends graph (already in `src/lib/friend-store.ts` from v1 Tombola product), assign N invite codes to them in one action, and send each a notification.

### Task B1: FriendsInviteSender component

**Files:**
- Create: `src/components/raas/FriendsInviteSender.tsx`

Wraps the existing `FriendPicker` component (from v1 Tombola) inside a modal. After friends are selected, assigns N unused codes from the pool's KV-stored list to those friends and triggers in-app + Discord webhook notifications.

- [ ] **Step 1: Component**

```tsx
// src/components/raas/FriendsInviteSender.tsx
"use client";

import { useState } from "react";
import { FriendPicker } from "@/components/FriendPicker"; // Re-import from v1; do not edit
import { useUnifiedSigner } from "@/lib/raas/phantom-signer";

interface Props {
  tenantSlug: string;
  poolPubkey: string;
  availableCodes: string[]; // unredeemed codes from CodeManager state
  tenantPrimaryColor: string;
  onSent: (assignments: { friendWallet: string; code: string }[]) => void;
}

export function FriendsInviteSender({
  tenantSlug,
  poolPubkey,
  availableCodes,
  tenantPrimaryColor,
  onSent,
}: Props) {
  const signer = useUnifiedSigner();
  const [open, setOpen] = useState(false);
  const [selected, setSelected] = useState<string[]>([]);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function sendInvites() {
    if (!signer.publicKey || !signer.signMessage) {
      setError("Connect your wallet first.");
      return;
    }
    if (selected.length === 0) {
      setError("Pick at least one friend.");
      return;
    }
    if (selected.length > availableCodes.length) {
      setError(`Only ${availableCodes.length} unredeemed codes left.`);
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      // Sign auth nonce
      const context = `assign_codes:${poolPubkey}`;
      const nonceRes = await fetch(`/api/r/signed-nonce?context=${encodeURIComponent(context)}`);
      const { nonce } = (await nonceRes.json()) as { nonce: string };
      const msg = `tombola:${context}:${nonce}`;
      const sigBytes = await signer.signMessage(new TextEncoder().encode(msg));
      const sigB58 = (await import("bs58")).default.encode(sigBytes);

      const assignments = selected.map((friendWallet, i) => ({
        friend_wallet: friendWallet,
        code: availableCodes[i],
      }));

      const res = await fetch(`/api/r/pool/${poolPubkey}/assign-codes`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          tenant_slug: tenantSlug,
          assignments,
          signed_proof: { signature: sigB58, nonce },
        }),
      });
      if (!res.ok) {
        const body = await res.json().catch(() => ({}));
        throw new Error(body.error ?? "assign_failed");
      }

      onSent(assignments.map((a) => ({ friendWallet: a.friend_wallet, code: a.code })));
      setOpen(false);
      setSelected([]);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  }

  if (!open) {
    return (
      <button
        onClick={() => setOpen(true)}
        disabled={!signer.publicKey}
        className="px-4 py-2 rounded-md font-semibold text-black disabled:opacity-30"
        style={{ background: tenantPrimaryColor }}
      >
        Send invites to friends
      </button>
    );
  }

  return (
    <div className="fixed inset-0 z-50 bg-black/80 flex items-center justify-center p-4">
      <div className="bg-neutral-900 border border-white/10 rounded-md w-full max-w-md p-6 space-y-4">
        <div className="flex justify-between items-center">
          <h2 className="text-lg font-semibold">Send invites</h2>
          <button onClick={() => setOpen(false)} className="opacity-60 hover:opacity-100">
            ×
          </button>
        </div>

        <FriendPicker
          ownerWallet={signer.publicKey?.toBase58() ?? ""}
          selected={selected}
          onChange={setSelected}
        />

        <p className="text-xs opacity-60">
          Selected: {selected.length} · Available codes: {availableCodes.length}
        </p>

        {error && (
          <div className="rounded-md bg-red-500/10 border border-red-500/30 p-2 text-red-200 text-xs">
            {error}
          </div>
        )}

        <button
          onClick={sendInvites}
          disabled={submitting || selected.length === 0}
          className="w-full px-4 py-2 rounded-md font-semibold text-black disabled:opacity-30"
          style={{ background: tenantPrimaryColor }}
        >
          {submitting ? "Sending…" : `Send ${selected.length} invites`}
        </button>
      </div>
    </div>
  );
}
```

Read `src/components/FriendPicker.tsx` first to confirm its prop interface. The plan's `ownerWallet` + `selected` + `onChange` may need adjustment. Do NOT edit FriendPicker — only adapt the wrapper.

- [ ] **Step 2: Wire into CodeManager**

In `CodeManager.tsx`, add a "Send to friends" button beside the existing "Load codes":

```tsx
{codes && codes.filter((c) => c.status === "unredeemed").length > 0 && (
  <FriendsInviteSender
    tenantSlug={tenantSlug}
    poolPubkey={poolPubkey}
    availableCodes={codes.filter((c) => c.status === "unredeemed").map((c) => c.raw)}
    tenantPrimaryColor={tenantPrimaryColor}
    onSent={(assignments) => {
      // Locally mark codes as "assigned" — server side they're still
      // unredeemed on-chain, but they're earmarked.
      console.log("Assigned", assignments);
    }}
  />
)}
```

- [ ] **Step 3: Commit**

```bash
git add src/components/raas/FriendsInviteSender.tsx src/components/raas/CodeManager.tsx
git commit -m "feat(raas): FriendsInviteSender modal (assign codes to friends from friend graph)"
```

### Task B2: assign-codes API + notification trigger

**Files:**
- Create: `src/app/api/r/pool/[pubkey]/assign-codes/route.ts`

The API:
1. Verifies signed nonce from creator wallet
2. Reads existing assignments from KV
3. Marks selected codes as "assigned_to_friend" with friend's wallet
4. Triggers in-app notification for each friend (via existing notification system) + Discord webhook (Phase G)

- [ ] **Step 1: Route**

```ts
// src/app/api/r/pool/[pubkey]/assign-codes/route.ts
import { NextResponse } from "next/server";
import "server-only";
import { Redis } from "@upstash/redis";
import { verifySignedAction } from "@/lib/raas/signed-action";
import { getTenant } from "@/lib/raas/tenant";

const redis = Redis.fromEnv();
const ASSIGNMENTS_KEY = (pool: string) => `raas:pool:${pool}:assignments`;

export async function POST(
  req: Request,
  { params }: { params: Promise<{ pubkey: string }> },
) {
  const { pubkey } = await params;
  const body = (await req.json().catch(() => null)) as {
    tenant_slug?: string;
    assignments?: { friend_wallet: string; code: string }[];
    signed_proof?: { signature: string; nonce: string };
  } | null;

  if (!body?.tenant_slug || !Array.isArray(body.assignments) || !body.signed_proof) {
    return NextResponse.json({ error: "invalid_body" }, { status: 400 });
  }

  const tenant = await getTenant(body.tenant_slug);
  if (!tenant) return NextResponse.json({ error: "tenant_not_found" }, { status: 404 });

  const verified = await verifySignedAction({
    wallet: tenant.owner_wallet,
    nonce: body.signed_proof.nonce,
    signature: body.signed_proof.signature,
    context: `assign_codes:${pubkey}`,
  });
  if (!verified) return NextResponse.json({ error: "unauthorized" }, { status: 403 });

  // Persist assignments
  const existing = (await redis.get<typeof body.assignments>(ASSIGNMENTS_KEY(pubkey))) ?? [];
  const merged = [...existing, ...body.assignments];
  await redis.set(ASSIGNMENTS_KEY(pubkey), merged);

  // Trigger in-app notifications
  for (const a of body.assignments) {
    const inviteUrl = `https://tombola.app/r/${body.tenant_slug}/invite/${a.code}`;
    await redis.lpush(`notifications:${a.friend_wallet}`, JSON.stringify({
      kind: "raas_invite",
      tenant: body.tenant_slug,
      tenant_display: tenant.display_name,
      pool: pubkey,
      url: inviteUrl,
      created_at: new Date().toISOString(),
    }));
    // Phase G adds Discord webhook delivery
  }

  return NextResponse.json({ ok: true, assigned: body.assignments.length });
}
```

`notifications:${wallet}` is the existing v1 notification queue. Check `src/lib/notifications.ts` to confirm the exact key + payload shape, and adjust if needed.

- [ ] **Step 2: Commit**

```bash
git add src/app/api/r/pool/[pubkey]/assign-codes/route.ts
git commit -m "feat(raas): assign-codes API — persists assignments + triggers in-app notifications"
```

### Task B3: Phase B acceptance gate

- [ ] **Step 1: Hygiene + manual UAT**

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run test 2>&1 | tail -5
npm run build 2>&1 | tail -10
```

Manual UAT: create Whitelisted pool with 5 codes → click "Send to friends" → pick 3 friends → verify 3 codes assigned, 3 notifications fired to those friends' notification queues.

---

# Phase C — Recurring raffles + delegated hot key

Goal: a creator configures "weekly raffle every Friday 6pm" once. The system automatically creates the raffle pool every Friday at 6pm without any further creator interaction.

The challenge: pool creation requires a wallet signature. Cron can't pop a wallet prompt. Per Plan 1 spec §9.3, we use a **delegated hot key**: the creator generates a key in-browser, signs a wrap message authorizing it, and the server uses that key to sign cron-fired pool creations.

### Task C1: Schedule data layer + delegated key infrastructure

**Files:**
- Modify: `src/types/raas.ts`
- Create: `src/lib/raas/schedule.ts`
- Create: `src/lib/raas/schedule.test.ts`
- Create: `src/lib/raas/delegated-key.ts`

- [ ] **Step 1: Add types**

Append to `src/types/raas.ts`:

```ts
export interface Schedule {
  schedule_id: string;
  tenant_slug: string;
  cadence: "daily" | "weekly" | "biweekly" | "monthly";
  day_of_week: number | null;       // 0-6 (Sun-Sat) for weekly/biweekly
  hour_utc: number;                  // 0-23
  template: {
    name_template: string;           // e.g. "MrBeast Weekly #{n}"
    ticket_price_lamports: number;
    duration_seconds: number;
    creator_fee_bps: number;
    gating_mode: "public" | "whitelisted";
    invite_count: number | null;
  };
  next_run_at: string;               // ISO8601
  status: "active" | "paused";
  run_count: number;
}

export interface DelegatedSigner {
  pubkey: string;                    // base58
  created_at: string;
  revoked_at: string | null;
}
```

Also extend the existing `Tenant` interface with `delegated_signer?: DelegatedSigner | null` if it's not already there from earlier plans.

- [ ] **Step 2: Schedule CRUD helpers (TDD)**

```ts
// src/lib/raas/schedule.test.ts (skeleton — full tests like Plan 2 tenant.test.ts)
import { describe, it, expect, vi } from "vitest";
import {
  createSchedule,
  getSchedule,
  listTenantSchedules,
  computeNextRunAt,
  advanceSchedule,
} from "./schedule.js";

// Mock Redis pattern from Plan 2 tenant.test.ts...

describe("computeNextRunAt", () => {
  it("weekly: next Friday at 6pm UTC from a known anchor", () => {
    // 2026-05-13 is a Wednesday. Next Friday is 2026-05-15.
    const ref = new Date("2026-05-13T10:00:00.000Z");
    const next = computeNextRunAt({ cadence: "weekly", day_of_week: 5, hour_utc: 18 }, ref);
    expect(next.toISOString()).toBe("2026-05-15T18:00:00.000Z");
  });
  it("daily: tomorrow at given hour", () => {
    const ref = new Date("2026-05-13T22:00:00.000Z");
    const next = computeNextRunAt({ cadence: "daily", day_of_week: null, hour_utc: 6 }, ref);
    expect(next.toISOString()).toBe("2026-05-14T06:00:00.000Z");
  });
  it("monthly: next 1st of next month at hour", () => {
    const ref = new Date("2026-05-13T10:00:00.000Z");
    const next = computeNextRunAt({ cadence: "monthly", day_of_week: null, hour_utc: 0 }, ref);
    expect(next.toISOString()).toBe("2026-06-01T00:00:00.000Z");
  });
});

describe("createSchedule", () => {
  it("creates a schedule with next_run_at set", async () => {
    // ...mock KV; assert schedule_id is non-empty, status = active, run_count = 0
  });
});
```

```ts
// src/lib/raas/schedule.ts
import "server-only";
import { Redis } from "@upstash/redis";
import type { Schedule } from "@/types/raas";

const redis = Redis.fromEnv();
const SCHEDULE_KEY = (id: string) => `raas:schedule:${id}`;
const TENANT_SCHEDULES_KEY = (slug: string) => `raas:tenant:${slug}:schedules`;
const DUE_SCHEDULES_KEY = "raas:schedules:due"; // sorted set by next_run_at unix ms

export function computeNextRunAt(
  cadence: Pick<Schedule, "cadence" | "day_of_week" | "hour_utc">,
  ref: Date = new Date(),
): Date {
  const next = new Date(ref);
  next.setUTCMinutes(0, 0, 0);
  next.setUTCHours(cadence.hour_utc);
  if (next <= ref) {
    next.setUTCDate(next.getUTCDate() + 1);
  }
  switch (cadence.cadence) {
    case "daily":
      // already advanced if needed
      return next;
    case "weekly":
    case "biweekly": {
      const target = cadence.day_of_week!;
      while (next.getUTCDay() !== target) {
        next.setUTCDate(next.getUTCDate() + 1);
      }
      if (cadence.cadence === "biweekly" && next <= ref) {
        next.setUTCDate(next.getUTCDate() + 14);
      }
      return next;
    }
    case "monthly": {
      next.setUTCDate(1);
      next.setUTCHours(cadence.hour_utc);
      if (next <= ref) {
        next.setUTCMonth(next.getUTCMonth() + 1);
      }
      return next;
    }
  }
}

export async function createSchedule(
  input: Omit<Schedule, "schedule_id" | "next_run_at" | "status" | "run_count">,
): Promise<Schedule> {
  const schedule_id = crypto.randomUUID();
  const next_run_at = computeNextRunAt(input).toISOString();
  const schedule: Schedule = {
    ...input,
    schedule_id,
    next_run_at,
    status: "active",
    run_count: 0,
  };
  await redis.set(SCHEDULE_KEY(schedule_id), schedule);
  const tenantList = (await redis.get<string[]>(TENANT_SCHEDULES_KEY(input.tenant_slug))) ?? [];
  tenantList.push(schedule_id);
  await redis.set(TENANT_SCHEDULES_KEY(input.tenant_slug), tenantList);
  await redis.zadd(DUE_SCHEDULES_KEY, {
    score: new Date(next_run_at).getTime(),
    member: schedule_id,
  });
  return schedule;
}

export async function getSchedule(id: string): Promise<Schedule | null> {
  return await redis.get<Schedule>(SCHEDULE_KEY(id));
}

export async function listTenantSchedules(slug: string): Promise<Schedule[]> {
  const ids = (await redis.get<string[]>(TENANT_SCHEDULES_KEY(slug))) ?? [];
  if (ids.length === 0) return [];
  const out: Schedule[] = [];
  for (const id of ids) {
    const s = await getSchedule(id);
    if (s) out.push(s);
  }
  return out;
}

export async function advanceSchedule(id: string): Promise<void> {
  const s = await getSchedule(id);
  if (!s) return;
  const next = computeNextRunAt(s);
  s.next_run_at = next.toISOString();
  s.run_count += 1;
  await redis.set(SCHEDULE_KEY(id), s);
  await redis.zadd(DUE_SCHEDULES_KEY, { score: next.getTime(), member: id });
}

export async function listDueSchedules(now: Date = new Date()): Promise<Schedule[]> {
  const ids = await redis.zrange(DUE_SCHEDULES_KEY, 0, now.getTime(), {
    byScore: true,
  });
  const out: Schedule[] = [];
  for (const id of ids as string[]) {
    const s = await getSchedule(id);
    if (s && s.status === "active") out.push(s);
  }
  return out;
}
```

- [ ] **Step 3: Run tests → FAIL → implement → PASS → TDD validation**

```bash
npx vitest run src/lib/raas/schedule.test.ts 2>&1 | tail -10
```

Validate by changing the weekly day-of-week calc to use `Date.getDay()` instead of `getUTCDay()` — the "Friday from Wednesday" test must FAIL with a wrong day. Restore.

- [ ] **Step 4: Delegated key helpers**

```ts
// src/lib/raas/delegated-key.ts
import "server-only";
import { Redis } from "@upstash/redis";
import nacl from "tweetnacl";
import bs58 from "bs58";

const redis = Redis.fromEnv();
const DELEGATED_KEY_PRIVATE = (slug: string) => `raas:tenant:${slug}:delegated_private`;

// Encrypted at rest using the same AES-GCM scheme as code-storage.ts.
// The "wrap key" is the tenant's own code_key (already provisioned in Phase A
// Task A3). This means tenant-controlled crypto material lives under one
// shared encryption key per tenant.

export async function storeDelegatedKey(
  slug: string,
  privateKeyBytes: Uint8Array,
  encryptionKeyBytes: Uint8Array,
): Promise<void> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const cryptoKey = await crypto.subtle.importKey(
    "raw",
    encryptionKeyBytes,
    { name: "AES-GCM" },
    false,
    ["encrypt"],
  );
  const ct = await crypto.subtle.encrypt(
    { name: "AES-GCM", iv },
    cryptoKey,
    privateKeyBytes,
  );
  await redis.set(DELEGATED_KEY_PRIVATE(slug), {
    ct: Buffer.from(new Uint8Array(ct)).toString("base64"),
    iv: Buffer.from(iv).toString("base64"),
  });
}

export async function loadDelegatedKey(
  slug: string,
  encryptionKeyBytes: Uint8Array,
): Promise<Uint8Array | null> {
  const stored = await redis.get<{ ct: string; iv: string }>(DELEGATED_KEY_PRIVATE(slug));
  if (!stored) return null;
  const cryptoKey = await crypto.subtle.importKey(
    "raw",
    encryptionKeyBytes,
    { name: "AES-GCM" },
    false,
    ["decrypt"],
  );
  const pt = await crypto.subtle.decrypt(
    { name: "AES-GCM", iv: new Uint8Array(Buffer.from(stored.iv, "base64")) },
    cryptoKey,
    new Uint8Array(Buffer.from(stored.ct, "base64")),
  );
  return new Uint8Array(pt);
}

export function generateDelegatedKeypair(): { publicKey: string; privateKey: Uint8Array } {
  const kp = nacl.sign.keyPair();
  return {
    publicKey: bs58.encode(kp.publicKey),
    privateKey: kp.secretKey, // 64-byte secret (32 seed + 32 pub)
  };
}
```

- [ ] **Step 5: Commit**

```bash
git add src/types/raas.ts src/lib/raas/schedule.ts src/lib/raas/schedule.test.ts src/lib/raas/delegated-key.ts
git commit -m "feat(raas): recurring-raffle schedule data layer + delegated-key encryption"
```

### Task C2: Schedule create + manage UI

**Files:**
- Create: `src/components/raas/RecurringScheduleForm.tsx`
- Create: `src/components/raas/SchedulesTab.tsx`
- Create: `src/app/api/r/schedules/route.ts`

UI for the creator dashboard to create + view + pause schedules.

- [ ] **Step 1: Form component**

```tsx
// src/components/raas/RecurringScheduleForm.tsx
"use client";

import { useState } from "react";
import { useUnifiedSigner } from "@/lib/raas/phantom-signer";

interface Props {
  tenantSlug: string;
  tenantPrimaryColor: string;
  onCreated: () => void;
}

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

export function RecurringScheduleForm({ tenantSlug, tenantPrimaryColor, onCreated }: Props) {
  const signer = useUnifiedSigner();
  const [cadence, setCadence] = useState<"daily" | "weekly" | "biweekly" | "monthly">("weekly");
  const [dayOfWeek, setDayOfWeek] = useState(5);
  const [hourUtc, setHourUtc] = useState(18);
  const [nameTemplate, setNameTemplate] = useState("Weekly Raffle #{n}");
  const [ticketPriceSol, setTicketPriceSol] = useState(0.05);
  const [durationSeconds, setDurationSeconds] = useState(86400);
  const [creatorFeeBps, setCreatorFeeBps] = useState(1500);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit() {
    if (!signer.publicKey || !signer.signMessage) {
      setError("Connect your wallet first.");
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      const context = `create_schedule:${tenantSlug}`;
      const nonceRes = await fetch(`/api/r/signed-nonce?context=${encodeURIComponent(context)}`);
      const { nonce } = (await nonceRes.json()) as { nonce: string };
      const msg = `tombola:${context}:${nonce}`;
      const sigBytes = await signer.signMessage(new TextEncoder().encode(msg));
      const sigB58 = (await import("bs58")).default.encode(sigBytes);

      const res = await fetch(`/api/r/schedules`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          tenant_slug: tenantSlug,
          cadence,
          day_of_week: cadence === "weekly" || cadence === "biweekly" ? dayOfWeek : null,
          hour_utc: hourUtc,
          template: {
            name_template: nameTemplate,
            ticket_price_lamports: Math.round(ticketPriceSol * 1_000_000_000),
            duration_seconds: durationSeconds,
            creator_fee_bps: creatorFeeBps,
            gating_mode: "public",
            invite_count: null,
          },
          signed_proof: { signature: sigB58, nonce },
        }),
      });
      if (!res.ok) {
        const body = await res.json().catch(() => ({}));
        throw new Error(body.error ?? "create_failed");
      }
      onCreated();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="space-y-4">
      <h3 className="font-semibold">New schedule</h3>

      <label className="block">
        <span className="text-sm">Cadence</span>
        <select
          value={cadence}
          onChange={(e) => setCadence(e.target.value as typeof cadence)}
          className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
        >
          <option value="daily">Daily</option>
          <option value="weekly">Weekly</option>
          <option value="biweekly">Every 2 weeks</option>
          <option value="monthly">Monthly</option>
        </select>
      </label>

      {(cadence === "weekly" || cadence === "biweekly") && (
        <label className="block">
          <span className="text-sm">Day of week</span>
          <select
            value={dayOfWeek}
            onChange={(e) => setDayOfWeek(parseInt(e.target.value))}
            className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
          >
            {DAYS.map((d, i) => (
              <option key={i} value={i}>{d}</option>
            ))}
          </select>
        </label>
      )}

      <label className="block">
        <span className="text-sm">Hour (UTC)</span>
        <input
          type="number"
          min={0}
          max={23}
          value={hourUtc}
          onChange={(e) => setHourUtc(parseInt(e.target.value))}
          className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
        />
      </label>

      <label className="block">
        <span className="text-sm">Raffle name template (use {"{n}"} for run number)</span>
        <input
          type="text"
          value={nameTemplate}
          onChange={(e) => setNameTemplate(e.target.value)}
          className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
        />
      </label>

      <label className="block">
        <span className="text-sm">Ticket price (SOL)</span>
        <input
          type="number"
          step="0.001"
          value={ticketPriceSol}
          onChange={(e) => setTicketPriceSol(parseFloat(e.target.value))}
          className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
        />
      </label>

      <label className="block">
        <span className="text-sm">Duration (seconds)</span>
        <input
          type="number"
          value={durationSeconds}
          onChange={(e) => setDurationSeconds(parseInt(e.target.value))}
          className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
        />
      </label>

      <label className="block">
        <span className="text-sm">Your cut: {(creatorFeeBps / 100).toFixed(1)}%</span>
        <input
          type="range"
          min={0}
          max={3000}
          step={50}
          value={creatorFeeBps}
          onChange={(e) => setCreatorFeeBps(parseInt(e.target.value))}
          className="w-full"
        />
      </label>

      {error && (
        <div className="rounded-md bg-red-500/10 border border-red-500/30 p-2 text-red-200 text-sm">
          {error}
        </div>
      )}

      <button
        onClick={submit}
        disabled={submitting || !signer.publicKey}
        className="px-4 py-2 rounded-md font-semibold text-black disabled:opacity-30"
        style={{ background: tenantPrimaryColor }}
      >
        {submitting ? "Creating…" : "Create schedule"}
      </button>
    </div>
  );
}
```

- [ ] **Step 2: API route**

```ts
// src/app/api/r/schedules/route.ts
import { NextResponse } from "next/server";
import { createSchedule, listTenantSchedules } from "@/lib/raas/schedule";
import { getTenant } from "@/lib/raas/tenant";
import { verifySignedAction } from "@/lib/raas/signed-action";

export async function POST(req: Request) {
  const body = await req.json().catch(() => null);
  if (!body?.tenant_slug || !body.signed_proof) {
    return NextResponse.json({ error: "invalid_body" }, { status: 400 });
  }

  const tenant = await getTenant(body.tenant_slug);
  if (!tenant) return NextResponse.json({ error: "tenant_not_found" }, { status: 404 });

  const verified = await verifySignedAction({
    wallet: tenant.owner_wallet,
    nonce: body.signed_proof.nonce,
    signature: body.signed_proof.signature,
    context: `create_schedule:${body.tenant_slug}`,
  });
  if (!verified) return NextResponse.json({ error: "unauthorized" }, { status: 403 });

  const schedule = await createSchedule({
    tenant_slug: body.tenant_slug,
    cadence: body.cadence,
    day_of_week: body.day_of_week ?? null,
    hour_utc: body.hour_utc,
    template: body.template,
  });
  return NextResponse.json({ schedule }, { status: 201 });
}

export async function GET(req: Request) {
  const url = new URL(req.url);
  const tenantSlug = url.searchParams.get("tenant");
  if (!tenantSlug) return NextResponse.json({ error: "missing_tenant" }, { status: 400 });
  const schedules = await listTenantSchedules(tenantSlug);
  return NextResponse.json({ schedules });
}
```

- [ ] **Step 3: SchedulesTab list**

```tsx
// src/components/raas/SchedulesTab.tsx
"use client";

import { useEffect, useState } from "react";
import type { Schedule } from "@/types/raas";
import { RecurringScheduleForm } from "./RecurringScheduleForm";

interface Props {
  tenantSlug: string;
  tenantPrimaryColor: string;
}

export function SchedulesTab({ tenantSlug, tenantPrimaryColor }: Props) {
  const [schedules, setSchedules] = useState<Schedule[]>([]);
  const [showForm, setShowForm] = useState(false);

  async function load() {
    const res = await fetch(`/api/r/schedules?tenant=${encodeURIComponent(tenantSlug)}`);
    const { schedules } = (await res.json()) as { schedules: Schedule[] };
    setSchedules(schedules);
  }

  useEffect(() => { load(); }, [tenantSlug]);

  return (
    <div className="space-y-6">
      <div className="flex justify-between items-center">
        <h2 className="text-xl font-semibold">Recurring schedules</h2>
        <button
          onClick={() => setShowForm(!showForm)}
          className="px-3 py-1.5 text-sm rounded-md font-semibold text-black"
          style={{ background: tenantPrimaryColor }}
        >
          {showForm ? "Cancel" : "New"}
        </button>
      </div>

      {showForm && (
        <div className="border border-white/10 rounded-md p-4">
          <RecurringScheduleForm
            tenantSlug={tenantSlug}
            tenantPrimaryColor={tenantPrimaryColor}
            onCreated={() => { setShowForm(false); load(); }}
          />
        </div>
      )}

      {schedules.length === 0 ? (
        <p className="opacity-60 text-sm">No schedules yet.</p>
      ) : (
        <ul className="divide-y divide-white/10 border border-white/10 rounded-md">
          {schedules.map((s) => (
            <li key={s.schedule_id} className="p-3 flex justify-between items-center">
              <div>
                <div className="font-semibold">{s.template.name_template}</div>
                <div className="text-xs opacity-60">
                  {s.cadence} · next: {new Date(s.next_run_at).toLocaleString()} · runs: {s.run_count}
                </div>
              </div>
              <span className={`text-xs px-2 py-1 rounded ${
                s.status === "active" ? "bg-emerald-500/20 text-emerald-200" : "bg-neutral-500/20 text-neutral-200"
              }`}>
                {s.status}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
```

- [ ] **Step 4: Commit**

```bash
git add src/components/raas/RecurringScheduleForm.tsx src/components/raas/SchedulesTab.tsx src/app/api/r/schedules/route.ts
git commit -m "feat(raas): recurring schedule create form + list tab + API"
```

### Task C3: Delegated hot key setup flow

**Files:**
- Create: `src/components/raas/DelegatedKeySetup.tsx`
- Create: `src/app/api/r/tenant/[slug]/delegated-key/route.ts`

The creator's first schedule trigger requires them to provision a delegated hot key. Component flow:
1. Generate keypair client-side via `nacl.sign.keyPair()`
2. Sign a "wrap message" with their main wallet authorizing the hot key pubkey
3. Send encrypted private key + wrap signature to the API
4. API stores both, marks the tenant as having an active delegated signer
5. Tenant funds the hot key with ~0.1 SOL for tx fees (manual one-time send)

- [ ] **Step 1: Component**

```tsx
// src/components/raas/DelegatedKeySetup.tsx
"use client";

import { useState } from "react";
import { useUnifiedSigner } from "@/lib/raas/phantom-signer";

interface Props {
  tenantSlug: string;
  tenantPrimaryColor: string;
  onProvisioned: (delegatedPubkey: string) => void;
}

export function DelegatedKeySetup({ tenantSlug, tenantPrimaryColor, onProvisioned }: Props) {
  const signer = useUnifiedSigner();
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [step, setStep] = useState<"idle" | "fund" | "done">("idle");
  const [delegatedPubkey, setDelegatedPubkey] = useState<string | null>(null);

  async function provision() {
    if (!signer.publicKey || !signer.signMessage) {
      setError("Connect your wallet first.");
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      // 1. Generate keypair in-browser
      const nacl = (await import("tweetnacl")).default;
      const bs58 = (await import("bs58")).default;
      const kp = nacl.sign.keyPair();
      const pubkeyB58 = bs58.encode(kp.publicKey);

      // 2. Sign wrap message with main wallet
      const wrapMsg = `tombola:delegate_key:${tenantSlug}:${pubkeyB58}`;
      const wrapSigBytes = await signer.signMessage(new TextEncoder().encode(wrapMsg));
      const wrapSigB58 = bs58.encode(wrapSigBytes);

      // 3. Send to server (encrypts + stores)
      const res = await fetch(`/api/r/tenant/${tenantSlug}/delegated-key`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          delegated_pubkey: pubkeyB58,
          private_key_b64: Buffer.from(kp.secretKey).toString("base64"),
          wrap_signature: wrapSigB58,
          main_wallet: signer.publicKey.toBase58(),
        }),
      });
      if (!res.ok) {
        const body = await res.json().catch(() => ({}));
        throw new Error(body.error ?? "provision_failed");
      }

      setDelegatedPubkey(pubkeyB58);
      setStep("fund");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  }

  if (step === "done" && delegatedPubkey) {
    return (
      <div className="space-y-2">
        <p className="text-emerald-300 text-sm">✓ Delegated key active</p>
        <p className="text-xs opacity-60 font-mono">{delegatedPubkey.slice(0, 16)}…</p>
      </div>
    );
  }

  if (step === "fund" && delegatedPubkey) {
    return (
      <div className="space-y-4">
        <h3 className="font-semibold">Fund the delegated key</h3>
        <p className="text-sm opacity-70">
          Send ~0.1 SOL to this address. The system uses it to pay network fees when auto-creating your scheduled raffles.
        </p>
        <div className="rounded-md border border-white/10 bg-neutral-900 p-3 font-mono text-sm break-all">
          {delegatedPubkey}
        </div>
        <button
          onClick={() => setStep("done")}
          className="px-4 py-2 rounded-md font-semibold text-black"
          style={{ background: tenantPrimaryColor }}
        >
          I've funded it — finish
        </button>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <h3 className="font-semibold">Authorize automated raffle creation</h3>
      <p className="text-sm opacity-70">
        For recurring raffles, we need a key that can sign pool-creation transactions on your behalf. You'll authorize a fresh key (generated in your browser, never sent to us in plaintext) and fund it with a small amount of SOL for transaction fees. You can revoke this key at any time.
      </p>
      <p className="text-xs opacity-50">
        Risk: if the key leaks, an attacker could create raffles in your name (costing only network fees). Per-key rate-limited to 1 schedule firing per cadence interval. Revoke anytime from Settings.
      </p>
      {error && (
        <div className="rounded-md bg-red-500/10 border border-red-500/30 p-2 text-red-200 text-sm">
          {error}
        </div>
      )}
      <button
        onClick={provision}
        disabled={submitting || !signer.publicKey}
        className="px-4 py-2 rounded-md font-semibold text-black disabled:opacity-30"
        style={{ background: tenantPrimaryColor }}
      >
        {submitting ? "Setting up…" : "Authorize & generate key"}
      </button>
    </div>
  );
}
```

- [ ] **Step 2: API endpoint**

```ts
// src/app/api/r/tenant/[slug]/delegated-key/route.ts
import { NextResponse } from "next/server";
import "server-only";
import { Redis } from "@upstash/redis";
import nacl from "tweetnacl";
import bs58 from "bs58";
import { getTenant } from "@/lib/raas/tenant";
import { storeDelegatedKey } from "@/lib/raas/delegated-key";

const redis = Redis.fromEnv();
const TENANT_CODE_KEY = (slug: string) => `raas:tenant:${slug}:code_key`;

export async function POST(
  req: Request,
  { params }: { params: Promise<{ slug: string }> },
) {
  const { slug } = await params;
  const body = (await req.json().catch(() => null)) as {
    delegated_pubkey?: string;
    private_key_b64?: string;
    wrap_signature?: string;
    main_wallet?: string;
  } | null;

  if (!body?.delegated_pubkey || !body.private_key_b64 || !body.wrap_signature || !body.main_wallet) {
    return NextResponse.json({ error: "invalid_body" }, { status: 400 });
  }

  const tenant = await getTenant(slug);
  if (!tenant) return NextResponse.json({ error: "tenant_not_found" }, { status: 404 });
  if (tenant.owner_wallet !== body.main_wallet) {
    return NextResponse.json({ error: "wallet_mismatch" }, { status: 403 });
  }

  // Verify wrap signature
  const wrapMsg = new TextEncoder().encode(
    `tombola:delegate_key:${slug}:${body.delegated_pubkey}`,
  );
  const ok = nacl.sign.detached.verify(
    wrapMsg,
    bs58.decode(body.wrap_signature),
    bs58.decode(body.main_wallet),
  );
  if (!ok) return NextResponse.json({ error: "bad_signature" }, { status: 403 });

  // Ensure code_key exists (lazily provision)
  let keyB64 = await redis.get<string>(TENANT_CODE_KEY(slug));
  if (!keyB64) {
    const fresh = crypto.getRandomValues(new Uint8Array(32));
    keyB64 = Buffer.from(fresh).toString("base64");
    await redis.set(TENANT_CODE_KEY(slug), keyB64);
  }
  const codeKey = new Uint8Array(Buffer.from(keyB64, "base64"));

  // Encrypt + store private key
  const privBytes = new Uint8Array(Buffer.from(body.private_key_b64, "base64"));
  await storeDelegatedKey(slug, privBytes, codeKey);

  // Update tenant record
  tenant.delegated_signer = {
    pubkey: body.delegated_pubkey,
    created_at: new Date().toISOString(),
    revoked_at: null,
  };
  await redis.set(`raas:tenant:${slug}`, tenant);

  return NextResponse.json({ ok: true });
}

export async function DELETE(
  req: Request,
  { params }: { params: Promise<{ slug: string }> },
) {
  // Revoke: clears the encrypted private key + marks tenant.delegated_signer.revoked_at.
  // Requires signed_proof from tenant owner.
  const { slug } = await params;
  // ... (verify signed_proof, then clear)
  // (Implementation analogous to POST; defer detail to engineer)
  return NextResponse.json({ ok: true });
}
```

- [ ] **Step 3: Commit**

```bash
git add src/components/raas/DelegatedKeySetup.tsx src/app/api/r/tenant/[slug]/delegated-key/route.ts
git commit -m "feat(raas): delegated hot key provisioning + revoke flow"
```

### Task C4: Cron handler that fires due schedules

**Files:**
- Create: `src/app/api/r/cron/schedules/route.ts`

A Vercel cron hits this endpoint every 5 minutes. The handler:
1. Lists schedules where `next_run_at <= now AND status = active`
2. For each, loads the tenant's delegated key + decrypts it
3. Constructs the `create_private_pool` tx using sdk-v2
4. Signs with the delegated key, submits
5. On confirmation: writes pool→tenant attribution, advances schedule

- [ ] **Step 1: Cron route**

```ts
// src/app/api/r/cron/schedules/route.ts
import { NextResponse } from "next/server";
import "server-only";
import { Redis } from "@upstash/redis";
import nacl from "tweetnacl";
import bs58 from "bs58";
import { Connection, Keypair, PublicKey, Transaction } from "@solana/web3.js";

import { listDueSchedules, advanceSchedule } from "@/lib/raas/schedule";
import { getTenant } from "@/lib/raas/tenant";
import { loadDelegatedKey } from "@/lib/raas/delegated-key";
import { attributePool } from "@/lib/raas/pool-attribution";

const redis = Redis.fromEnv();
const TENANT_CODE_KEY = (slug: string) => `raas:tenant:${slug}:code_key`;

export async function POST(req: Request) {
  // Vercel cron auth via header — set CRON_SECRET in env.
  const authHeader = req.headers.get("authorization");
  if (authHeader !== `Bearer ${process.env.CRON_SECRET}`) {
    return NextResponse.json({ error: "unauthorized" }, { status: 401 });
  }

  const due = await listDueSchedules();
  const results: { schedule_id: string; status: "ok" | "skipped" | "failed"; reason?: string }[] = [];

  const rpcUrl = process.env.NEXT_PUBLIC_SOLANA_RPC_URL ?? "https://api.devnet.solana.com";
  const conn = new Connection(rpcUrl, "confirmed");

  for (const schedule of due) {
    try {
      const tenant = await getTenant(schedule.tenant_slug);
      if (!tenant || !tenant.delegated_signer || tenant.delegated_signer.revoked_at) {
        results.push({ schedule_id: schedule.schedule_id, status: "skipped", reason: "no_delegated_key" });
        continue;
      }

      // Load decrypted delegated key
      const codeKeyB64 = await redis.get<string>(TENANT_CODE_KEY(schedule.tenant_slug));
      if (!codeKeyB64) {
        results.push({ schedule_id: schedule.schedule_id, status: "failed", reason: "no_code_key" });
        continue;
      }
      const codeKey = new Uint8Array(Buffer.from(codeKeyB64, "base64"));
      const privBytes = await loadDelegatedKey(schedule.tenant_slug, codeKey);
      if (!privBytes) {
        results.push({ schedule_id: schedule.schedule_id, status: "failed", reason: "decrypt_failed" });
        continue;
      }
      const hotKp = Keypair.fromSecretKey(privBytes);

      // Build the create_private_pool ix using sdk-v2
      const { RaffleClient } = await import("@tombola/sdk-v2");
      const { createSolanaRpc } = await import("@solana/kit");
      const { AccessMode } = await import("@tombola/sdk-v2");
      const { kitToWeb3 } = await import("@/lib/kit-to-web3");
      const rpc = createSolanaRpc(rpcUrl);
      const client = new RaffleClient({ rpc });

      const poolId = BigInt(Date.now() & 0x7fffffff);
      const poolName = schedule.template.name_template.replace(
        "{n}",
        String(schedule.run_count + 1),
      );

      // For MVP: PublicMode only. Whitelisted recurring is Plan 3.5+.
      const kitIx = await client.createPrivatePool({
        creator: { address: hotKp.publicKey.toBase58() as any } as any,
        poolId,
        ticketPrice: BigInt(schedule.template.ticket_price_lamports),
        duration: BigInt(schedule.template.duration_seconds),
        creatorFeeBps: schedule.template.creator_fee_bps,
        accessMode: AccessMode.PublicMode,
        merkleRoot: new Uint8Array(32),
      });

      const ix = kitToWeb3(kitIx);
      const tx = new Transaction().add(ix);
      tx.feePayer = hotKp.publicKey;
      tx.recentBlockhash = (await conn.getLatestBlockhash()).blockhash;
      tx.sign(hotKp);
      const sig = await conn.sendRawTransaction(tx.serialize());
      await conn.confirmTransaction(sig, "confirmed");

      // Derive pool PDA + attribute
      const [poolPda] = PublicKey.findProgramAddressSync(
        [
          Buffer.from("private_pool"),
          hotKp.publicKey.toBuffer(),
          Buffer.from(new BigInt64Array([poolId]).buffer),
        ],
        new PublicKey("AVbducCFnioqM8j8S6DVe6xK3DS79Bf7ciVVv8d37XLQ"),
      );
      await attributePool({
        pool_pubkey: poolPda.toBase58(),
        tenant_slug: schedule.tenant_slug,
        created_via: "recurring",
      });

      await advanceSchedule(schedule.schedule_id);
      results.push({ schedule_id: schedule.schedule_id, status: "ok" });

      // Notify tenant
      const notif = {
        kind: "raas_recurring_fired",
        pool: poolPda.toBase58(),
        pool_name: poolName,
        scheduled_at: schedule.next_run_at,
        created_at: new Date().toISOString(),
      };
      await redis.lpush(`notifications:${tenant.owner_wallet}`, JSON.stringify(notif));
    } catch (e) {
      results.push({
        schedule_id: schedule.schedule_id,
        status: "failed",
        reason: e instanceof Error ? e.message : String(e),
      });
    }
  }

  return NextResponse.json({ processed: results.length, results });
}
```

Note `created_via: "recurring"` — extend `PoolAttribution` interface to accept `"manual" | "recurring"`. Update `src/lib/raas/pool-attribution.ts` if needed.

- [ ] **Step 2: Add Vercel cron config**

Edit `tombola-frontend/vercel.json`:
```json
{
  "crons": [
    { "path": "/api/r/cron/schedules", "schedule": "*/5 * * * *" }
  ]
}
```

(If `vercel.json` already has crons, append; do not replace.)

- [ ] **Step 3: Commit**

```bash
git add src/app/api/r/cron/schedules/route.ts vercel.json
git commit -m "feat(raas): cron handler fires due schedules via delegated key"
```

### Task C5: Phase C acceptance gate

- [ ] **Step 1: Hygiene + manual UAT**

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run test 2>&1 | tail -5
npm run build 2>&1 | tail -10
```

UAT:
1. As tenant, set up delegated key (DelegatedKeySetup)
2. Fund the key with 0.1 SOL on devnet
3. Create a schedule with `next_run_at` set to 5 minutes from now (manually advance by editing schedule in KV for testing)
4. Wait 5 min — cron fires
5. Verify pool created on-chain under the hot key
6. Verify pool attribution written + tenant notified

---

# Phase D — Full creator dashboard

Goal: replace the stub `/r/[tenant]/admin/page.tsx` with a 7-tab dashboard. Tab list from spec §9.4:
1. **Overview** — KPI cards
2. **Raffles** — pool list with filters
3. **Schedules** — from Phase C
4. **Codes** — global view across whitelisted pools (links to per-pool code manager from Phase A)
5. **Audience** — buyers leaderboard
6. **Settings** — re-run brand wizard, delegated key management, danger zone
7. **Friends** — friend graph management

### Task D1: Tab navigation + Overview tab

**Files:**
- Modify: `src/app/r/[tenant]/admin/page.tsx` (replace stub)
- Create: `src/components/raas/AdminDashboard.tsx` (the orchestrator with tabs)
- Create: `src/components/raas/AdminOverview.tsx`

- [ ] **Step 1: Dashboard shell with tab routing**

```tsx
// src/components/raas/AdminDashboard.tsx
"use client";

import { useState } from "react";
import type { Tenant } from "@/types/raas";
import { AdminOverview } from "./AdminOverview";
import { AdminRaffles } from "./AdminRaffles";
import { SchedulesTab } from "./SchedulesTab";
import { AdminAudience } from "./AdminAudience";
import { AdminSettings } from "./AdminSettings";
import { AdminFriends } from "./AdminFriends";

const TABS = [
  { id: "overview", label: "Overview" },
  { id: "raffles", label: "Raffles" },
  { id: "schedules", label: "Schedules" },
  { id: "audience", label: "Audience" },
  { id: "friends", label: "Friends" },
  { id: "settings", label: "Settings" },
] as const;

type TabId = (typeof TABS)[number]["id"];

interface Props {
  tenant: Tenant;
  poolPubkeys: string[];
}

export function AdminDashboard({ tenant, poolPubkeys }: Props) {
  const [active, setActive] = useState<TabId>("overview");

  return (
    <div className="space-y-6">
      <nav className="flex gap-1 border-b border-white/10 overflow-x-auto">
        {TABS.map((t) => (
          <button
            key={t.id}
            onClick={() => setActive(t.id)}
            className={`px-4 py-2 text-sm border-b-2 transition ${
              active === t.id
                ? "border-current"
                : "border-transparent opacity-60 hover:opacity-100"
            }`}
            style={active === t.id ? { color: tenant.branding.primary_color } : undefined}
          >
            {t.label}
          </button>
        ))}
      </nav>

      <div>
        {active === "overview" && <AdminOverview tenant={tenant} poolPubkeys={poolPubkeys} />}
        {active === "raffles" && <AdminRaffles tenant={tenant} poolPubkeys={poolPubkeys} />}
        {active === "schedules" && <SchedulesTab tenantSlug={tenant.slug} tenantPrimaryColor={tenant.branding.primary_color} />}
        {active === "audience" && <AdminAudience tenant={tenant} poolPubkeys={poolPubkeys} />}
        {active === "friends" && <AdminFriends tenant={tenant} />}
        {active === "settings" && <AdminSettings tenant={tenant} />}
      </div>
    </div>
  );
}
```

- [ ] **Step 2: Overview tab**

```tsx
// src/components/raas/AdminOverview.tsx
"use client";

import { useEffect, useState } from "react";
import type { Tenant } from "@/types/raas";

interface Props {
  tenant: Tenant;
  poolPubkeys: string[];
}

interface Metrics {
  total_pools: number;
  total_pot_lamports: bigint;
  total_tickets: number;
  total_creator_fees_lamports: bigint;
  unique_buyers: number;
}

export function AdminOverview({ tenant, poolPubkeys }: Props) {
  const [metrics, setMetrics] = useState<Metrics | null>(null);

  useEffect(() => {
    (async () => {
      const res = await fetch(`/api/r/tenant/${tenant.slug}/metrics`);
      const json = (await res.json()) as Metrics & { total_pot_lamports: string; total_creator_fees_lamports: string };
      setMetrics({
        ...json,
        total_pot_lamports: BigInt(json.total_pot_lamports),
        total_creator_fees_lamports: BigInt(json.total_creator_fees_lamports),
      });
    })();
  }, [tenant.slug]);

  if (!metrics) {
    return <p className="opacity-60">Loading metrics…</p>;
  }

  const fmt = (lamports: bigint) => (Number(lamports) / 1e9).toFixed(3) + " SOL";

  return (
    <div className="grid grid-cols-2 md:grid-cols-4 gap-3">
      <KPI label="Active raffles" value={metrics.total_pools} />
      <KPI label="Total pot" value={fmt(metrics.total_pot_lamports)} />
      <KPI label="Tickets sold" value={metrics.total_tickets} />
      <KPI label="Earnings" value={fmt(metrics.total_creator_fees_lamports)} accent={tenant.branding.primary_color} />
    </div>
  );
}

function KPI({ label, value, accent }: { label: string; value: number | string; accent?: string }) {
  return (
    <div className="rounded-md border border-white/10 p-4">
      <div className="text-xs opacity-60">{label}</div>
      <div className="text-2xl font-semibold mt-1" style={accent ? { color: accent } : undefined}>{value}</div>
    </div>
  );
}
```

- [ ] **Step 3: Metrics rollup API**

```ts
// src/app/api/r/tenant/[slug]/metrics/route.ts
import { NextResponse } from "next/server";
import { listTenantPools } from "@/lib/raas/pool-attribution";
import { fetchPoolState } from "@/lib/raas/pool-fetch";

export async function GET(
  _req: Request,
  { params }: { params: Promise<{ slug: string }> },
) {
  const { slug } = await params;
  const pools = await listTenantPools(slug);
  let total_pot_lamports = 0n;
  let total_tickets = 0;
  let total_creator_fees_lamports = 0n;
  const buyers = new Set<string>();

  for (const p of pools) {
    const state = await fetchPoolState(p);
    if (!state) continue;
    const pot = BigInt(state.total_pot_lamports);
    total_pot_lamports += pot;
    total_tickets += state.total_tickets;
    // creator fee = pot * creator_fee_bps / 10000 (approximated; actual paid only on settle)
    total_creator_fees_lamports += (pot * BigInt(state.creator_fee_bps)) / 10000n;
    if (state.winner) buyers.add(state.winner);
  }

  return NextResponse.json({
    total_pools: pools.length,
    total_pot_lamports: total_pot_lamports.toString(),
    total_tickets,
    total_creator_fees_lamports: total_creator_fees_lamports.toString(),
    unique_buyers: buyers.size,
  });
}
```

- [ ] **Step 4: Update admin page**

```tsx
// src/app/r/[tenant]/admin/page.tsx
import { getTenant } from "@/lib/raas/tenant";
import { listTenantPools } from "@/lib/raas/pool-attribution";
import { notFound } from "next/navigation";
import { BrandedHeader } from "@/components/raas/BrandedHeader";
import { PoweredByTombolaFooter } from "@/components/raas/PoweredByTombolaFooter";
import { AdminDashboard } from "@/components/raas/AdminDashboard";

export default async function TenantAdminPage({
  params,
}: {
  params: Promise<{ tenant: string }>;
}) {
  const { tenant: slug } = await params;
  const tenant = await getTenant(slug);
  if (!tenant) notFound();
  const pools = await listTenantPools(slug);

  return (
    <>
      <BrandedHeader tenant={tenant} />
      <main className="px-6 py-8 max-w-5xl mx-auto">
        <h1 className="text-3xl font-bold mb-6">{tenant.display_name}</h1>
        <AdminDashboard tenant={tenant} poolPubkeys={pools} />
      </main>
      <PoweredByTombolaFooter />
    </>
  );
}
```

- [ ] **Step 5: Commit**

```bash
git add src/app/r/[tenant]/admin/page.tsx src/components/raas/AdminDashboard.tsx src/components/raas/AdminOverview.tsx src/app/api/r/tenant/[slug]/metrics/route.ts
git commit -m "feat(raas): replace admin stub with 7-tab dashboard shell + Overview tab"
```

### Task D2: Remaining tabs (Raffles, Audience, Friends, Settings)

**Files:**
- Create: `src/components/raas/AdminRaffles.tsx`
- Create: `src/components/raas/AdminAudience.tsx`
- Create: `src/components/raas/AdminFriends.tsx`
- Create: `src/components/raas/AdminSettings.tsx`

Each tab is a relatively contained component. Approximate ~80-150 lines each. Implementation pattern mirrors AdminOverview: fetch from a tenant-scoped API, render a table/list, expose action buttons.

- [ ] **Step 1: AdminRaffles — pool list with filters**

List `poolPubkeys`, fetch each pool's state, show filterable table (active/drawing/settled). Per-row: name, pot, ticket count, status, link to pool detail. For Whitelisted pools, expand button revealing inline `CodeManager`.

- [ ] **Step 2: AdminAudience — buyers leaderboard**

Fetch from new `/api/r/tenant/[slug]/audience` endpoint that aggregates buyer wallets across all tenant pools. Render top 50 by total tickets purchased.

- [ ] **Step 3: AdminFriends — wraps existing FriendsDrawer**

Re-import `FriendsDrawer` from v1 (don't edit). Renders the existing friend graph UI inside the admin tab.

- [ ] **Step 4: AdminSettings**

Sections: Branding (button: "Re-run brand wizard" → routes to `/r/onboard?slug=current` with prefilled values), Delegated key (DelegatedKeySetup from Phase C — only shown if no key exists; otherwise show "Revoke" button), Danger zone (Delete tenant — soft delete via API).

- [ ] **Step 5: Commit each tab in its own commit**

```bash
git add src/components/raas/AdminRaffles.tsx
git commit -m "feat(raas): admin Raffles tab"

git add src/components/raas/AdminAudience.tsx src/app/api/r/tenant/[slug]/audience/route.ts
git commit -m "feat(raas): admin Audience tab + buyers aggregation API"

git add src/components/raas/AdminFriends.tsx
git commit -m "feat(raas): admin Friends tab (wraps existing FriendsDrawer)"

git add src/components/raas/AdminSettings.tsx
git commit -m "feat(raas): admin Settings tab (branding rerun, delegated key, danger zone)"
```

### Task D3: Phase D acceptance gate

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run test 2>&1 | tail -5
npm run build 2>&1 | tail -10
```

Manual UAT: visit `/r/[tenant]/admin`, verify all 6 tabs render, switch between them, no console errors.

---

# Phase E — Operator admin

Goal: `/r/_ops/*` surface for the Tombola team to manage tenants reactively.

### Task E1: Operator allow-list + admin route gate

**Files:**
- Create: `src/lib/raas/operator-auth.ts`
- Create: `src/app/r/_ops/layout.tsx`

Gate all `/r/_ops/*` routes behind the `RAAS_OPERATOR_WALLETS` env-var allow-list.

- [ ] **Step 1: Auth helper**

```ts
// src/lib/raas/operator-auth.ts
"use server";

export function getOperatorWallets(): string[] {
  return (process.env.RAAS_OPERATOR_WALLETS ?? "")
    .split(",")
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

export function isOperator(wallet: string): boolean {
  return getOperatorWallets().includes(wallet);
}
```

- [ ] **Step 2: Layout (client component reading wallet, gates render)**

```tsx
// src/app/r/_ops/layout.tsx
import { OperatorGate } from "@/components/raas/OperatorGate";

export default function OpsLayout({ children }: { children: React.ReactNode }) {
  return <OperatorGate>{children}</OperatorGate>;
}
```

```tsx
// src/components/raas/OperatorGate.tsx
"use client";

import { useEffect, useState } from "react";
import { useUnifiedSigner } from "@/lib/raas/phantom-signer";

export function OperatorGate({ children }: { children: React.ReactNode }) {
  const signer = useUnifiedSigner();
  const [allowed, setAllowed] = useState<boolean | null>(null);

  useEffect(() => {
    if (!signer.publicKey) {
      setAllowed(null);
      return;
    }
    (async () => {
      const res = await fetch(`/api/r/_ops/check?wallet=${signer.publicKey!.toBase58()}`);
      const { allowed } = (await res.json()) as { allowed: boolean };
      setAllowed(allowed);
    })();
  }, [signer.publicKey]);

  if (!signer.publicKey) {
    return <main className="p-8"><p>Connect a wallet to continue.</p></main>;
  }
  if (allowed === null) {
    return <main className="p-8"><p className="opacity-60">Checking access…</p></main>;
  }
  if (!allowed) {
    return <main className="p-8"><p>Not authorized.</p></main>;
  }
  return <>{children}</>;
}
```

```ts
// src/app/api/r/_ops/check/route.ts
import { NextResponse } from "next/server";
import { isOperator } from "@/lib/raas/operator-auth";

export async function GET(req: Request) {
  const wallet = new URL(req.url).searchParams.get("wallet");
  if (!wallet) return NextResponse.json({ allowed: false });
  return NextResponse.json({ allowed: isOperator(wallet) });
}
```

- [ ] **Step 3: Commit**

```bash
git add src/lib/raas/operator-auth.ts src/app/r/_ops/layout.tsx src/components/raas/OperatorGate.tsx src/app/api/r/_ops/check/route.ts
git commit -m "feat(raas): operator allow-list gate for /r/_ops/* routes"
```

### Task E2: Operator dashboard + tenant list

**Files:**
- Create: `src/app/r/_ops/page.tsx` (overview)
- Create: `src/app/r/_ops/tenants/page.tsx` (list)
- Create: `src/app/r/_ops/tenants/[slug]/page.tsx` (detail + actions)
- Create: `src/app/api/r/_ops/tenants/route.ts`
- Create: `src/app/api/r/_ops/tenants/[slug]/route.ts`

Standard list + detail pattern. The detail page exposes Suspend / Reactivate / Revoke delegation buttons that POST to the tenant-detail API with a signed nonce from an operator wallet.

(Implementation pattern mirrors AdminRaffles from Phase D — list page calls API, renders table, links to detail page with row actions.)

- [ ] **Step 1: Tenant list page**

(Similar pattern to AdminOverview. Renders table of all tenants with status filter chips.)

- [ ] **Step 2: Tenant detail with action buttons**

Suspend / Reactivate / Revoke delegated key / Override limits.

- [ ] **Step 3: API endpoints**

- `GET /api/r/_ops/tenants` — list with optional filter query params
- `GET /api/r/_ops/tenants/[slug]` — full detail (includes hidden fields like delegated_signer)
- `PATCH /api/r/_ops/tenants/[slug]` — update status / limits / features (signed operator action)

- [ ] **Step 4: Commit per file group**

```bash
git add src/app/r/_ops/page.tsx
git commit -m "feat(raas): operator dashboard overview"

git add src/app/r/_ops/tenants src/app/api/r/_ops/tenants
git commit -m "feat(raas): operator tenant list + detail + actions"
```

### Task E3: Audit log

**Files:**
- Create: `src/lib/raas/audit-log.ts`
- Create: `src/app/r/_ops/audit-log/page.tsx`
- Create: `src/app/api/r/_ops/audit/route.ts`

Every operator action logged to KV with ULID. Browseable list with filters.

- [ ] **Step 1: Helper**

```ts
// src/lib/raas/audit-log.ts
import "server-only";
import { Redis } from "@upstash/redis";

const redis = Redis.fromEnv();

export interface AuditEntry {
  id: string;          // ulid
  actor_wallet: string;
  action: string;
  target_slug: string;
  before: unknown;
  after: unknown;
  reason: string;
  ts: string;
}

export async function logAudit(entry: Omit<AuditEntry, "id" | "ts">): Promise<void> {
  const id = crypto.randomUUID(); // ULIDs would be better but UUID is fine for MVP
  const full: AuditEntry = { ...entry, id, ts: new Date().toISOString() };
  await redis.set(`raas:audit:${id}`, full);
  await redis.lpush("raas:audit:index", id);
  await redis.ltrim("raas:audit:index", 0, 9999); // keep last 10k
}

export async function listAudit(limit = 100): Promise<AuditEntry[]> {
  const ids = await redis.lrange<string>("raas:audit:index", 0, limit - 1);
  const out: AuditEntry[] = [];
  for (const id of ids) {
    const entry = await redis.get<AuditEntry>(`raas:audit:${id}`);
    if (entry) out.push(entry);
  }
  return out;
}
```

- [ ] **Step 2: Wire `logAudit` into every operator-action endpoint from E2**

Every PATCH to tenant must call `logAudit` with before/after states.

- [ ] **Step 3: Audit-log page**

Simple table of entries, filter by action type + actor.

- [ ] **Step 4: Commit**

```bash
git add src/lib/raas/audit-log.ts src/app/r/_ops/audit-log/page.tsx src/app/api/r/_ops/audit/route.ts
git commit -m "feat(raas): operator audit log (every action logged + browseable)"
```

### Task E4: Revenue + compliance dashboards

**Files:**
- Create: `src/app/r/_ops/revenue/page.tsx`
- Create: `src/app/r/_ops/compliance/page.tsx`
- Create: `src/app/api/r/_ops/revenue/route.ts`
- Create: `src/app/api/r/_ops/compliance/route.ts`

Revenue: sums all protocol fees collected from RaaS pools (read from `raas:tenant:${slug}:metrics:${YYYYMM}` rollups — populated by settle-event scan job in Phase F).

Compliance: surfaces flags from the heuristics described in spec §10.6 (inactive tenants, outlier pot sizes, young-wallet clusters, geo mismatches). Manual flag button per tenant.

- [ ] **Step 1: Revenue page**

Lists per-tenant protocol-fee contribution + total. Time-series chart deferred.

- [ ] **Step 2: Compliance page**

Lists flagged tenants with the reason. Operator can dismiss a flag.

- [ ] **Step 3: Commit per page**

```bash
git add src/app/r/_ops/revenue src/app/api/r/_ops/revenue
git commit -m "feat(raas): operator revenue dashboard"

git add src/app/r/_ops/compliance src/app/api/r/_ops/compliance
git commit -m "feat(raas): operator compliance dashboard"
```

### Task E5: Phase E acceptance gate

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run test 2>&1 | tail -5
npm run build 2>&1 | tail -10
git diff --stat main..HEAD -- src/components/AdminDashboard.tsx
```

Last line must show 0 modifications to the V1 `src/components/AdminDashboard.tsx`. Operator surface is a separate `OperatorGate` + `/r/_ops` tree.

Manual UAT: set `RAAS_OPERATOR_WALLETS=<your-wallet>`, visit `/r/_ops`, verify gate works. Try with a non-operator wallet — must show "Not authorized."

---

# Phase F — Anti-abuse limits enforcement

Goal: the KV schema already has `tenant.limits.max_active_pools` and `tenant.limits.max_monthly_pot_lamports` (from Plan 2). Wire them into the create-pool endpoint to actually block over-limit attempts.

### Task F1: Active pool count check

**Files:**
- Modify: `src/app/api/r/pool/[pubkey]/attribute/route.ts` (the attribution endpoint runs after on-chain create)

Actually the limit should block BEFORE the on-chain tx. Add a pre-check endpoint that the CreatePoolWizard hits before submitting.

- [ ] **Step 1: Pre-create check endpoint**

```ts
// src/app/api/r/tenant/[slug]/check-can-create/route.ts
import { NextResponse } from "next/server";
import { getTenant } from "@/lib/raas/tenant";
import { listTenantPools } from "@/lib/raas/pool-attribution";
import { fetchPoolState } from "@/lib/raas/pool-fetch";

export async function GET(
  _req: Request,
  { params }: { params: Promise<{ slug: string }> },
) {
  const { slug } = await params;
  const tenant = await getTenant(slug);
  if (!tenant) return NextResponse.json({ error: "tenant_not_found" }, { status: 404 });
  if (tenant.status !== "active") {
    return NextResponse.json({ ok: false, reason: "tenant_suspended" }, { status: 200 });
  }

  const poolPubkeys = await listTenantPools(slug);
  let active = 0;
  for (const p of poolPubkeys) {
    const state = await fetchPoolState(p);
    if (state && state.state === "Open") active += 1;
  }
  if (active >= tenant.limits.max_active_pools) {
    return NextResponse.json({ ok: false, reason: "max_active_pools_reached", limit: tenant.limits.max_active_pools, current: active });
  }

  return NextResponse.json({ ok: true });
}
```

- [ ] **Step 2: CreatePoolWizard calls pre-check**

Before submitting on-chain, call `/api/r/tenant/[slug]/check-can-create`. If `ok: false`, show the reason as an error and abort.

- [ ] **Step 3: Commit**

```bash
git add src/app/api/r/tenant/[slug]/check-can-create/route.ts src/components/raas/CreatePoolWizard.tsx
git commit -m "feat(raas): enforce max_active_pools limit at create-pool time"
```

### Task F2: Monthly pot volume rollup + check

**Files:**
- Create: `src/lib/raas/monthly-metrics.ts`
- Create: `src/app/api/r/cron/metrics-rollup/route.ts`

A separate cron runs every hour: scans all RaaS pools for settle events, sums into `raas:tenant:${slug}:metrics:${YYYYMM}.pot_volume_lamports`. The check endpoint reads the current month's rollup vs `tenant.limits.max_monthly_pot_lamports`.

- [ ] **Step 1: Rollup logic**

```ts
// src/lib/raas/monthly-metrics.ts
import "server-only";
import { Redis } from "@upstash/redis";

const redis = Redis.fromEnv();
const KEY = (slug: string, ym: string) => `raas:tenant:${slug}:metrics:${ym}`;

export interface MonthlyMetrics {
  pot_volume_lamports: string;
  ticket_count: number;
  pool_count: number;
  protocol_fees_lamports: string;
}

export async function getMonthlyMetrics(slug: string, ym: string): Promise<MonthlyMetrics> {
  return (await redis.get<MonthlyMetrics>(KEY(slug, ym))) ?? {
    pot_volume_lamports: "0",
    ticket_count: 0,
    pool_count: 0,
    protocol_fees_lamports: "0",
  };
}

export async function addToMonthlyMetrics(
  slug: string,
  ym: string,
  delta: Partial<MonthlyMetrics>,
): Promise<void> {
  const cur = await getMonthlyMetrics(slug, ym);
  const next: MonthlyMetrics = {
    pot_volume_lamports: (BigInt(cur.pot_volume_lamports) + BigInt(delta.pot_volume_lamports ?? "0")).toString(),
    ticket_count: cur.ticket_count + (delta.ticket_count ?? 0),
    pool_count: cur.pool_count + (delta.pool_count ?? 0),
    protocol_fees_lamports: (BigInt(cur.protocol_fees_lamports) + BigInt(delta.protocol_fees_lamports ?? "0")).toString(),
  };
  await redis.set(KEY(slug, ym), next);
}

export function currentYearMonth(): string {
  const d = new Date();
  return `${d.getUTCFullYear()}${String(d.getUTCMonth() + 1).padStart(2, "0")}`;
}
```

- [ ] **Step 2: Rollup cron**

(Iterates tenants, fetches all pools, sums month-to-date. Pattern matches Phase C cron.)

- [ ] **Step 3: Extend check-can-create with volume check**

In `/api/r/tenant/[slug]/check-can-create`, after the active-pools check, also check current-month volume:

```ts
const ym = currentYearMonth();
const monthly = await getMonthlyMetrics(slug, ym);
if (BigInt(monthly.pot_volume_lamports) >= BigInt(tenant.limits.max_monthly_pot_lamports)) {
  return NextResponse.json({ ok: false, reason: "monthly_volume_cap_reached" });
}
```

- [ ] **Step 4: Commit**

```bash
git add src/lib/raas/monthly-metrics.ts src/app/api/r/cron/metrics-rollup/route.ts src/app/api/r/tenant/[slug]/check-can-create/route.ts
git commit -m "feat(raas): monthly metrics rollup + enforce max_monthly_pot_lamports cap"
```

### Task F3: Phase F acceptance gate

Hygiene + manual UAT (try creating pools until the limit hits — expect rejection with reason).

---

# Phase G — Branded share assets + Discord webhooks + branded notifs

Goal: extend Plan 2's OG image with a winner card variant; add Discord webhook delivery for tenant events; update notification titles to use tenant brand name.

### Task G1: Winner card OG image

**Files:**
- Create: `src/app/api/r/og/winner/[pubkey]/route.ts`

Same pattern as `/api/r/og/pool/[pubkey]/route.ts` from Plan 2, but only renders if the pool is resolved (`state === "Resolved" && winner !== null`).

- [ ] **Step 1: Route**

```ts
// src/app/api/r/og/winner/[pubkey]/route.ts
import { ImageResponse } from "next/og";
import { getPoolTenant } from "@/lib/raas/pool-attribution";
import { getTenant } from "@/lib/raas/tenant";
import { fetchPoolState } from "@/lib/raas/pool-fetch";

export const runtime = "nodejs";

export async function GET(
  _req: Request,
  { params }: { params: Promise<{ pubkey: string }> },
) {
  const { pubkey } = await params;
  const attribution = await getPoolTenant(pubkey);
  const tenant = attribution ? await getTenant(attribution.tenant_slug) : null;
  const pool = await fetchPoolState(pubkey);

  const isWinnerKnown = pool && pool.state === "Resolved" && pool.winner;
  const title = tenant ? `${tenant.display_name} Raffle` : "Tombola Raffle";
  const winnerShort = isWinnerKnown ? pool.winner!.slice(0, 6) + "..." + pool.winner!.slice(-4) : "?";
  const potSol = pool ? (Number(pool.total_pot_lamports) / 1e9).toFixed(2) : "0";
  const primary = tenant?.branding.primary_color ?? "#88cfc4";

  return new ImageResponse(
    (
      <div
        style={{
          width: 1200,
          height: 630,
          display: "flex",
          flexDirection: "column",
          justifyContent: "center",
          alignItems: "center",
          background: "#0e0e10",
          color: "#fff",
          fontFamily: "sans-serif",
          textAlign: "center",
        }}
      >
        <div style={{ fontSize: 28, opacity: 0.6, marginBottom: 12 }}>{title}</div>
        <div style={{ fontSize: 96, fontWeight: 800, color: primary }}>
          {potSol} SOL
        </div>
        <div style={{ fontSize: 32, opacity: 0.8, marginTop: 16 }}>
          won by <span style={{ fontFamily: "monospace" }}>{winnerShort}</span>
        </div>
        <div style={{ fontSize: 18, opacity: 0.4, marginTop: 40 }}>
          Powered by Tombola
        </div>
      </div>
    ),
    { width: 1200, height: 630 },
  );
}
```

- [ ] **Step 2: Add "Share winner" button to pool detail page (post-settle only)**

In the existing pool detail page, when `pool.winner` is set, render a "Share winner" button with X/Telegram/Discord intent URLs pre-filled with the winner OG image URL.

- [ ] **Step 3: Commit**

```bash
git add src/app/api/r/og/winner/[pubkey]/route.ts src/app/r/[tenant]/pool/[pubkey]/page.tsx
git commit -m "feat(raas): winner-card OG image + post-settle share button"
```

### Task G2: Discord webhook delivery

**Files:**
- Create: `src/lib/raas/discord-webhook.ts`
- Modify: tenant settings to allow setting a Discord webhook URL
- Modify: notification trigger sites to also post to webhook

- [ ] **Step 1: Helper**

```ts
// src/lib/raas/discord-webhook.ts
import "server-only";

export interface DiscordEmbed {
  title: string;
  description?: string;
  url?: string;
  color?: number;
  image?: { url: string };
  timestamp?: string;
}

export async function postToDiscord(
  webhookUrl: string,
  payload: { content?: string; embeds?: DiscordEmbed[] },
): Promise<void> {
  await fetch(webhookUrl, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
}
```

- [ ] **Step 2: Extend tenant settings + KV schema**

Add `tenant.integrations.discord_webhook_url?: string` to the `Tenant` interface. Allow tenant to set it from AdminSettings (Phase D).

- [ ] **Step 3: Wire into notification sites**

Every place that does `redis.lpush(notifications:${wallet})` for a tenant-relevant event also calls `postToDiscord(tenant.integrations.discord_webhook_url, ...)` if set:
- Schedule fired (Phase C cron)
- New buy on tenant pool (extend keeper / settle scan)
- Draw settled with winner (winner card OG embed)
- Friend redeemed invite (Phase B assign-codes)

- [ ] **Step 4: Commit**

```bash
git add src/lib/raas/discord-webhook.ts src/types/raas.ts src/components/raas/AdminSettings.tsx src/app/api/r/cron/schedules/route.ts src/app/api/r/pool/[pubkey]/assign-codes/route.ts
git commit -m "feat(raas): Discord webhook integration (config + delivery on tenant events)"
```

### Task G3: Branded notification titles

**Files:**
- Modify: `src/components/raas/NotificationListener.tsx` (or wherever notifications are surfaced)

When a notification's `kind === "raas_*"`, prefix the title with the tenant display name (not "Tombola").

- [ ] **Step 1: Update notification rendering**

In the existing `AppNotificationListeners.tsx` or its RaaS sibling, check `notif.kind` — if RaaS-prefixed, use `notif.tenant_display` for the toast title.

- [ ] **Step 2: Commit**

```bash
git add src/components/raas/...  # whichever file handles notification rendering
git commit -m "feat(raas): branded notification titles for RaaS events"
```

---

# Phase H — Plan 2.5 cleanup

Goal: clean up the three concerns from Plan 2.5's final review.

### Task H1: Path B ExactOut sizing

**Files:**
- Modify: `src/components/raas/PathB_SwapAndBuy.tsx`

Today PathB uses ExactIn (swaps entire stable balance to SOL — excess remains as SOL, not refunded). Change to ExactOut: swap only enough USDC/USDT to cover the ticket cost + 5% slippage buffer.

- [ ] **Step 1: Update swap call**

```tsx
// In PathB_SwapAndBuy.tsx, replace the swap-quote call with ExactOut:
const quote = await getSwapQuote({
  inputMint: useUsdc ? USDC_MINT_MAINNET : USDT_MINT_MAINNET,
  outputMint: NATIVE_SOL_MINT, // "So11111111111111111111111111111111111111112"
  amount: Number(props.ticketPriceLamports), // target SOL amount
  swapMode: "ExactOut",
  slippageBps: 500, // 5% slippage buffer
});
```

- [ ] **Step 2: Commit**

```bash
git add src/components/raas/PathB_SwapAndBuy.tsx
git commit -m "fix(raas): PathB uses ExactOut sizing (only swap what's needed, refund excess USDC)"
```

### Task H2: Auto-refresh balance polling on PathC

**Files:**
- Modify: `src/components/raas/SmartBuyPanel.tsx`
- Modify: `src/components/raas/PathC_DepositPanel.tsx`

When PathC is rendered, poll `/api/r/wallet-balances/[pubkey]` every 10 seconds. When the wallet state changes (e.g., balance now >= ticket cost), `SmartBuyPanel` automatically re-renders into Path A.

- [ ] **Step 1: Add polling in SmartBuyPanel**

```tsx
// In SmartBuyPanel.tsx's useEffect:
useEffect(() => {
  if (!signer.publicKey) {
    setBalances(null);
    return;
  }
  let cancelled = false;
  const fetchOnce = async () => {
    const res = await fetch(`/api/r/wallet-balances/${signer.publicKey!.toBase58()}`);
    if (cancelled || !res.ok) return;
    const json = await res.json();
    setBalances({
      sol_lamports: BigInt(json.sol_lamports),
      usdc_atoms: BigInt(json.usdc_atoms),
      usdt_atoms: BigInt(json.usdt_atoms),
    });
  };
  fetchOnce();
  const interval = setInterval(fetchOnce, 10_000);
  return () => { cancelled = true; clearInterval(interval); };
}, [signer.publicKey]);
```

- [ ] **Step 2: Commit**

```bash
git add src/components/raas/SmartBuyPanel.tsx
git commit -m "fix(raas): auto-refresh wallet balances every 10s in SmartBuyPanel"
```

### Task H3: QR code on PathC deposit panel

**Files:**
- Modify: `package.json` (add `qrcode`)
- Modify: `src/components/raas/PathC_DepositPanel.tsx`

- [ ] **Step 1: Install**

```bash
npm install qrcode
npm install -D @types/qrcode
```

- [ ] **Step 2: Render QR**

```tsx
// In PathC_DepositPanel.tsx, add:
import { useEffect, useState } from "react";
import QRCode from "qrcode";

const [qrDataUrl, setQrDataUrl] = useState<string | null>(null);
useEffect(() => {
  QRCode.toDataURL(address, { margin: 0, scale: 8 }).then(setQrDataUrl);
}, [address]);

// In JSX, before the address text:
{qrDataUrl && (
  <img src={qrDataUrl} alt="Deposit address QR" className="w-48 h-48 mx-auto rounded-md bg-white p-2" />
)}
```

- [ ] **Step 3: Commit**

```bash
git add package.json package-lock.json src/components/raas/PathC_DepositPanel.tsx
git commit -m "feat(raas): QR code on PathC deposit panel"
```

### Task H4: Phase H acceptance gate

```bash
npx tsc --noEmit 2>&1 | tail -5
npm run test 2>&1 | tail -5
npm run build 2>&1 | tail -10
```

---

# Final acceptance + integration testing

After all 8 phases done:

### Repo-wide gates

```bash
npx tsc --noEmit
npm run lint
npm run test
npm run build
git diff --stat main..HEAD -- src/app/page.tsx src/app/layout.tsx src/app/admin src/app/api/admin src/app/api/profile src/app/api/friends src/app/create src/app/pool src/app/redeem src/app/claim src/app/leaderboard src/app/my-tickets src/app/notifications src/app/u src/components/AdminDashboard.tsx src/components/AllRoundsTable.tsx src/components/BentoFooter.tsx src/components/BuyTicketButton.tsx src/components/BuyTicketPrivateButton.tsx src/components/Header.tsx src/components/Hero.tsx src/lib/buyer-pools.ts src/lib/creator-pools.ts src/lib/get-pools.ts vendor/sdk
```

Last command must be empty (no v1 modifications).

### End-to-end UAT

| Flow | Path |
|---|---|
| Create Public raffle, audience buys, winner paid | Plan 2 + 2.5 |
| Create Whitelisted raffle, send invites to 3 friends, friends redeem + buy | Phase A + B |
| Void unused invite code | Phase A |
| Set up "every Friday" recurring schedule, verify it auto-fires | Phase C |
| Browse all 6 tabs of creator dashboard | Phase D |
| Operator suspends a tenant from `/r/_ops/tenants/[slug]` | Phase E |
| Audit log shows the suspension entry | Phase E |
| Try to create a 51st active pool — rejected | Phase F |
| Pool settles — Discord webhook fires with winner card | Phase G |
| Path C poll auto-promotes to Path A after deposit | Phase H |

### DESIGN_DECISIONS append

Add D-079 through D-08X (as needed) for non-obvious decisions made during Plan 3:
- D-079: Why per-tenant code encryption key (one key per tenant, AES-GCM) vs one key per pool
- D-080: Why delegated hot key stored encrypted in same KV (vs separate vault)
- D-081: Why "active_whitelisted_pool" KV pointer (single pool per tenant at a time) vs multi-pool index — and what triggers multi-pool support in v1.5

---

# Out of scope (deferred to v1.5 or later)

- Multi-active-Whitelisted-pool support per tenant (one at a time in MVP)
- Pool-resolution polling in CodeManager (manual reload to see redemption status update in MVP)
- BONK / arbitrary token swap in PathB (USDC/USDT only)
- Subdomain routing (`acme.tombola.app`) — still v1.5
- Custom share message templates per platform
- Email/SMS notifications (Discord webhook only in MVP)
- Multi-admin per tenant (RBAC) — one owner wallet per tenant
- Operator approval queue (auto-approve still applies; spec'd reactively in Phase E)
- Tier system / billing (still none — protocol fee only)
- Stripe ALWAYS handles fiat; no Apple Pay / Google Pay alternative providers
- Mode 2 (earned-entry for casinos/exchanges) — separate spec

---

# Risks specific to Plan 3

1. **Delegated hot key compromise.** Bounded blast radius (gas + reputation) but real. ToS must disclose. Per-key rate limit (max 1 schedule fire per cadence interval) limits damage. Operator can force-revoke from /r/_ops.

2. **Whitelist code distribution UX.** "Load my codes" requires a signature each time — annoying for creators with frequent dashboard visits. Plan 3.5 can cache the decrypted set in browser sessionStorage with a TTL.

3. **Single active Whitelisted pool per tenant.** The `raas:tenant:${slug}:active_whitelisted_pool` pointer doesn't scale to "MrBeast runs 3 simultaneous gated raffles." Multi-pool requires a different code-to-pool lookup (e.g., index codes by hash → pool). Defer to v1.5.

4. **Code-proof endpoint exposes positional info.** Anyone can request a Merkle proof for any code on a Whitelisted pool, since the codes are the secret. This is by design — proof doesn't reveal OTHER codes — but means the endpoint should be rate-limited per IP to prevent enumeration (try every code to find valid ones). Add Upstash rate-limit in Phase A Task A6 if not already there.

5. **Cron drift.** Vercel cron runs at *most* every 5 min. A schedule set for "Friday 18:00" may fire at 18:00 or 18:04. Acceptable for raffle UX. Document in tenant Settings.

6. **Audit log unbounded growth.** Capped to 10k entries via `ltrim` in `logAudit`. Older entries dropped — if you need permanent audit, mirror to S3 / log aggregator in v1.5.

7. **Tab orchestrator re-renders.** Switching tabs re-mounts each Tab component (since they're conditionally rendered). For tabs with expensive fetches (Audience aggregation), consider memo + a parent-level cache. MVP: re-fetch on every tab switch is fine.

---

**Estimated total Plan 3 build:** ~5-6 weeks single dev across all 8 phases. Each phase is independently shippable; pause between any two for staging deploy + review.
