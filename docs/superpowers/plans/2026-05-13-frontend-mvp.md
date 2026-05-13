# Frontend MVP Implementation Plan (RaaS Plan 2 of 3)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship a demoable RaaS MVP — a tenant signs up via wizard, creates a Public raffle, the audience opens the branded link, connects a wallet, buys tickets, the draw settles, and the winner claims. All on top of the v2 program from Plan 1. Single mode only (Public). Defers Whitelisted, recurring raffles, operator admin, and full creator dashboard to Plan 3.

**Architecture:** All RaaS code lives additively in `tombola-frontend` under `src/app/r/*`, `src/components/raas/*`, `src/lib/raas/*`, `src/app/api/r/*`, and a new top-level `src/middleware.ts`. Zero edits to existing `src/app/*` route files or `src/components/*` primitives — primitives are re-imported and wrapped. Two minimal additive edits: `tsconfig.json` (new `@tombola/sdk-v2` alias) and `package.json` (no script changes likely; flag if needed).

**Tech Stack:** Next.js 15.5 App Router, React 19, Tailwind 4 (`@theme inline` in globals.css, no `tailwind.config.ts`), `@solana/kit` 6.9, `@solana/wallet-adapter-react`, Upstash Redis KV (`@upstash/redis`, `@upstash/ratelimit`), TweetNaCl for signed actions. Imports the v2 SDK (Codama-generated Kit-compatible client) from `vendor/sdk-v2/` aliased as `@tombola/sdk-v2`.

**Spec reference:** [docs/superpowers/specs/2026-05-13-raffle-as-a-service-design.md](../specs/2026-05-13-raffle-as-a-service-design.md) — §5 (architecture/placement), §7 (tenant layer), §8 (Public mode), §9.1 (onboarding wizard), §11 (buyer experience). Phase B Whitelisted mode and §9.2-9.4 (recurring, full dashboard, void codes) are explicitly OUT OF SCOPE for this plan.

**Prerequisite:** Plan 1 complete. v2 program built (`programs/raffle-v2/`) and SDK generated (`sdk-v2/`). Either Plan 1 Phase E (devnet deploy) is done, OR the v2 binary is available for a local validator. Plan 2 testing can use mocks for the on-chain layer; final UAT requires v2 reachable at an RPC.

---

## File Structure

### Created (new files in `tombola-frontend/`)

```
tombola-frontend/
├── src/
│   ├── middleware.ts                                    # NEW — tenant resolver
│   ├── app/
│   │   ├── r/                                           # NEW — RaaS surface
│   │   │   ├── layout.tsx                               # Wraps RaaS routes (server component)
│   │   │   ├── page.tsx                                 # RaaS marketing landing (creator-facing)
│   │   │   ├── onboard/
│   │   │   │   └── page.tsx                             # Onboarding wizard entry
│   │   │   └── [tenant]/
│   │   │       ├── layout.tsx                           # Tenant theme + context
│   │   │       ├── page.tsx                             # Tenant public landing (buyer-facing)
│   │   │       ├── create/
│   │   │       │   └── page.tsx                         # Create pool wizard (Public mode only in MVP)
│   │   │       ├── pool/
│   │   │       │   └── [pubkey]/
│   │   │       │       └── page.tsx                     # Branded pool detail + buy
│   │   │       └── admin/
│   │   │           └── page.tsx                         # Stub creator dashboard (MVP: redirect to /create)
│   │   └── api/
│   │       └── r/
│   │           ├── tenant/
│   │           │   ├── route.ts                         # POST: create tenant (auto-approve)
│   │           │   └── [slug]/
│   │           │       └── route.ts                     # GET: fetch tenant config
│   │           ├── og/
│   │           │   └── pool/
│   │           │       └── [pubkey]/
│   │           │           └── route.ts                 # GET: OG image for pool
│   │           └── pool/
│   │               └── [pubkey]/
│   │                   └── attribute/
│   │                       └── route.ts                 # POST: write pool→tenant attribution after on-chain create
│   ├── components/
│   │   └── raas/                                        # NEW
│   │       ├── TenantContext.tsx                        # Client context provider
│   │       ├── BrandedLayout.tsx                        # Layout wrapper, CSS-var hydration
│   │       ├── BrandedHeader.tsx                        # Header w/ tenant name + Tombola attribution
│   │       ├── BrandedFooter.tsx                        # Footer w/ "Powered by Tombola"
│   │       ├── OnboardingWizard.tsx                     # 6-step wizard
│   │       ├── OnboardingStepWallet.tsx                 # Step 1: wallet connect
│   │       ├── OnboardingStepBrand.tsx                  # Step 2: name + slug + logo + email
│   │       ├── OnboardingStepStyle.tsx                  # Step 3: colors + font
│   │       ├── OnboardingStepDefaults.tsx               # Step 4: ticket price (USD↔SOL) + creator fee
│   │       ├── OnboardingStepReview.tsx                 # Step 5: review + ToS
│   │       ├── CreatePoolWizard.tsx                     # Create-raffle wizard (Public mode only)
│   │       ├── PoolModePicker.tsx                       # Stubs for future Whitelisted; MVP shows Public only
│   │       ├── PoolParamsForm.tsx                       # Ticket price, duration, fee, prize description
│   │       ├── BrandedPoolCard.tsx                      # Wraps existing PoolCard with tenant theme
│   │       ├── BrandedPoolDetail.tsx                    # Full pool page composition
│   │       ├── BrandedBuyButton.tsx                     # Wraps existing BuyTicketPrivateButton w/ tenant brand
│   │       ├── FeeBreakdownPanel.tsx                    # MANDATORY transparency panel
│   │       ├── SolUsdToggle.tsx                         # Currency display toggle
│   │       └── PoweredByTombolaFooter.tsx               # The always-on attribution
│   ├── lib/
│   │   └── raas/                                        # NEW
│   │       ├── tenant.ts                                # KV CRUD: get/create tenant; slug reserve/validate
│   │       ├── tenant.test.ts                           # Unit tests
│   │       ├── slug.ts                                  # slugify + reserved-name list
│   │       ├── slug.test.ts                             # Unit tests
│   │       ├── theming.ts                               # CSS-var hydration helpers
│   │       ├── theming.test.ts                          # Unit tests
│   │       ├── pool-attribution.ts                      # Pool→tenant lookup, attribution write
│   │       ├── pool-attribution.test.ts
│   │       ├── sol-usd.ts                               # Price feed (server-only)
│   │       └── og.ts                                    # Shared OG-render helpers (uses @vercel/og)
│   └── types/
│       └── raas.ts                                      # NEW — TS types (Tenant, Branding, Theme)
└── vendor/
    └── sdk-v2/                                          # NEW — snapshot copy of Project-Tombola/sdk-v2/
        ├── index.ts
        ├── client.ts
        ├── codes.ts
        ├── merkle.ts
        ├── pdas.ts
        ├── switchboard.ts
        └── generated/
            └── ...                                      # Codama output for v2 IDL
```

### Modified (additive only)

```
tombola-frontend/tsconfig.json                           # ADD @tombola/sdk-v2 path alias
```

### Untouched (frozen by hard constraint)

```
tombola-frontend/src/app/*                               # All existing routes
tombola-frontend/src/components/*                        # All existing components (re-imported, never edited)
tombola-frontend/src/lib/*                               # All existing libs
tombola-frontend/vendor/sdk/                             # v1 SDK frozen
```

---

## Workstream Setup

Before any tasks: create a feature branch in `tombola-frontend`, generate a Git worktree for isolation, and import the v2 SDK from `Project Tombola`.

### Task 0: Branch + worktree + v2 SDK import

**Working dir:** `/Users/marwanchahboun/Desktop/tombola-frontend`

- [ ] **Step 1: Create feature branch (or worktree)**

Option A (simple branch):
```bash
cd /Users/marwanchahboun/Desktop/tombola-frontend
git checkout -b raas/plan-2-frontend-mvp
```

Option B (worktree for isolation — preferred if the engineer needs to switch back to main mid-work):
```bash
cd /Users/marwanchahboun/Desktop/tombola-frontend
git worktree add ../tombola-frontend-raas raas/plan-2-frontend-mvp
cd ../tombola-frontend-raas
```

For the remainder of the plan, "working dir" means either `tombola-frontend` (Option A) or `tombola-frontend-raas` (Option B).

- [ ] **Step 2: Import `sdk-v2` from Project Tombola**

```bash
cp -R "/Users/marwanchahboun/Desktop/Project Tombola/.claude/worktrees/priceless-bardeen-2557c5/sdk-v2/src" vendor/sdk-v2
```

(If Plan 1's branch has been merged to `main` in the Project Tombola repo, source from the main repo instead: `/Users/marwanchahboun/Desktop/Project Tombola/sdk-v2/src`.)

Verify:
```bash
ls vendor/sdk-v2/
# expected: client.ts codes.ts generated/ index.ts merkle.ts pdas.ts switchboard.ts (+ test files)
```

- [ ] **Step 3: Register the `@tombola/sdk-v2` path alias**

Edit `tombola-frontend/tsconfig.json`. Find the `paths` block:
```json
"paths": {
  "@/*": ["./src/*"],
  "@tombola/sdk": ["./vendor/sdk/index.ts"],
  "@tombola/sdk/*": ["./vendor/sdk/*"]
}
```

Replace with:
```json
"paths": {
  "@/*": ["./src/*"],
  "@tombola/sdk": ["./vendor/sdk/index.ts"],
  "@tombola/sdk/*": ["./vendor/sdk/*"],
  "@tombola/sdk-v2": ["./vendor/sdk-v2/index.ts"],
  "@tombola/sdk-v2/*": ["./vendor/sdk-v2/*"]
}
```

- [ ] **Step 4: Verify TypeScript build works with new alias**

```bash
npx tsc --noEmit 2>&1 | tail -10
```
Expected: no new errors (any pre-existing ones from `main` should remain — don't fix unrelated breakage in this plan).

- [ ] **Step 5: Commit setup**

```bash
git add vendor/sdk-v2 tsconfig.json
git commit -m "chore(raas): import sdk-v2 + add @tombola/sdk-v2 path alias (Plan 2 setup)"
```

---

## Phase A — Tenant data layer

Goal: server-side KV helpers for tenant CRUD, slug validation, and pool attribution. No UI yet. Every helper is unit-tested.

### Task 1: Tenant types

**Files:**
- Create: `src/types/raas.ts`

- [ ] **Step 1: Write the types file**

```ts
// src/types/raas.ts — RaaS tenant type definitions.

export type TenantStatus = "active" | "suspended";

export interface TenantBranding {
  logo_url: string | null;
  primary_color: string;       // hex, e.g. "#88cfc4"
  accent_color: string;        // hex
  font_pair: "space-grotesk" | "inter" | "archivo" | "jetbrains-mono";
  hero_headline: string;
  hero_tagline: string;
  faq_overrides: Record<string, string>;
}

export interface TenantFeatures {
  recurring_enabled: boolean;     // MVP: false
  custom_share_assets: boolean;   // MVP: false
  friends_invite: boolean;        // MVP: false
}

export interface TenantLimits {
  max_active_pools: number;       // default 50
  max_monthly_pot_lamports: number;  // default 1_000_000_000_000 (1k SOL)
}

export interface Tenant {
  slug: string;
  display_name: string;
  status: TenantStatus;
  owner_wallet: string;           // base58
  treasury_wallet: string;
  contact_email: string;
  created_at: string;             // ISO8601
  branding: TenantBranding;
  features: TenantFeatures;
  limits: TenantLimits;
}

export interface PoolAttribution {
  tenant_slug: string;
  created_at: string;
  created_via: "manual";          // MVP: only manual; "recurring" added in Plan 3
}
```

- [ ] **Step 2: Verify TypeScript accepts the types**

```bash
npx tsc --noEmit src/types/raas.ts 2>&1 | tail -5
```
Expected: no errors.

- [ ] **Step 3: Commit**

```bash
git add src/types/raas.ts
git commit -m "feat(raas): tenant + attribution TS types"
```

### Task 2: Slug helpers (TDD)

**Files:**
- Create: `src/lib/raas/slug.ts`
- Create: `src/lib/raas/slug.test.ts`

- [ ] **Step 1: Write failing tests**

```ts
// src/lib/raas/slug.test.ts
import { describe, it, expect } from "vitest";
import { slugify, isReservedSlug, isValidSlug } from "./slug.js";

describe("slugify", () => {
  it("lowercases and dasherizes", () => {
    expect(slugify("MrBeast Raffles")).toBe("mrbeast-raffles");
  });
  it("strips non-alphanumeric except dash", () => {
    expect(slugify("Acme!@#  Casino_X")).toBe("acme-casino-x");
  });
  it("collapses repeated dashes", () => {
    expect(slugify("foo --- bar")).toBe("foo-bar");
  });
  it("trims leading/trailing dashes", () => {
    expect(slugify("-foo-")).toBe("foo");
  });
});

describe("isReservedSlug", () => {
  it.each(["onboard", "admin", "api", "ops", "_ops", "tenant", "tombola"])(
    "reserves %s",
    (slug) => {
      expect(isReservedSlug(slug)).toBe(true);
    },
  );
  it("does not reserve normal names", () => {
    expect(isReservedSlug("mrbeast")).toBe(false);
  });
});

describe("isValidSlug", () => {
  it("accepts 3-32 char lowercase alphanumeric+dash", () => {
    expect(isValidSlug("mrbeast")).toBe(true);
    expect(isValidSlug("acme-casino")).toBe(true);
    expect(isValidSlug("abc")).toBe(true);
  });
  it("rejects too short", () => {
    expect(isValidSlug("ab")).toBe(false);
  });
  it("rejects too long", () => {
    expect(isValidSlug("a".repeat(33))).toBe(false);
  });
  it("rejects uppercase", () => {
    expect(isValidSlug("MrBeast")).toBe(false);
  });
  it("rejects reserved names", () => {
    expect(isValidSlug("admin")).toBe(false);
  });
  it("rejects leading underscore", () => {
    expect(isValidSlug("_ops")).toBe(false);
  });
});
```

- [ ] **Step 2: Run — expect compile/import failure**

```bash
npx vitest run src/lib/raas/slug.test.ts 2>&1 | tail -10
```
Expected: FAIL (file doesn't exist).

- [ ] **Step 3: Implement minimal helpers to pass**

```ts
// src/lib/raas/slug.ts
const RESERVED = new Set([
  "onboard",
  "admin",
  "api",
  "ops",
  "_ops",
  "tenant",
  "tombola",
  "raffle",
  "pool",
  "create",
  "login",
  "signup",
  "static",
  "public",
]);

export function slugify(input: string): string {
  return input
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/-+/g, "-")
    .replace(/^-+|-+$/g, "");
}

export function isReservedSlug(slug: string): boolean {
  return RESERVED.has(slug);
}

const SLUG_RE = /^[a-z0-9][a-z0-9-]{1,30}[a-z0-9]$|^[a-z0-9]{3}$/;

export function isValidSlug(slug: string): boolean {
  if (!SLUG_RE.test(slug)) return false;
  if (slug.length < 3 || slug.length > 32) return false;
  if (isReservedSlug(slug)) return false;
  return true;
}
```

- [ ] **Step 4: Run tests — expect GREEN**

```bash
npx vitest run src/lib/raas/slug.test.ts 2>&1 | tail -10
```
Expected: all tests PASS.

- [ ] **Step 5: TDD validation**

Temporarily change `RESERVED` to remove `"admin"`. Re-run tests. `isValidSlug rejects admin` must FAIL. Restore. Re-run — green.

- [ ] **Step 6: Commit**

```bash
git add src/lib/raas/slug.ts src/lib/raas/slug.test.ts
git commit -m "feat(raas): slug validation helpers + tests"
```

### Task 3: Tenant KV CRUD (TDD)

**Files:**
- Create: `src/lib/raas/tenant.ts`
- Create: `src/lib/raas/tenant.test.ts`

The existing codebase has KV helpers under `src/lib/kv/` — read them first to follow the existing pattern (single Upstash Redis client, env-driven, namespaced keys).

- [ ] **Step 1: Read the existing KV usage pattern**

```bash
ls src/lib/kv/
cat src/lib/kv/*.ts | head -80
```

Note: every KV key in this codebase is prefixed by a namespace (e.g. `profile:...`, `friend:...`, `pool-invite:...`). Use `raas:tenant:${slug}` per spec §7.1.

- [ ] **Step 2: Write failing tests using the same mock pattern as existing KV tests**

Mirror the test structure of `src/lib/profile-store.test.ts` (or whichever existing test uses KV with mocks). The mock typically lives in `src/lib/__mocks__/`.

```ts
// src/lib/raas/tenant.test.ts
import { describe, it, expect, beforeEach, vi } from "vitest";
import { createTenant, getTenant, reserveSlug, isSlugReserved } from "./tenant.js";

// Use the existing KV mock pattern; adapt to whatever file lives under
// src/lib/__mocks__/ for the Upstash Redis client. The mock must implement
// at minimum: get, set, setnx, del, scan.
vi.mock("@upstash/redis", async () => {
  const store = new Map<string, string>();
  return {
    Redis: vi.fn().mockImplementation(() => ({
      get: vi.fn(async (k: string) => {
        const v = store.get(k);
        return v ? JSON.parse(v) : null;
      }),
      set: vi.fn(async (k: string, v: unknown) => {
        store.set(k, JSON.stringify(v));
        return "OK";
      }),
      setnx: vi.fn(async (k: string, v: unknown) => {
        if (store.has(k)) return 0;
        store.set(k, JSON.stringify(v));
        return 1;
      }),
      del: vi.fn(async (k: string) => {
        return store.delete(k) ? 1 : 0;
      }),
      // For test isolation
      __reset: () => store.clear(),
    })),
  };
});

beforeEach(() => {
  // Reset the KV state. Implementation-specific to the mock above.
});

describe("createTenant", () => {
  it("creates a new tenant with status=active", async () => {
    const t = await createTenant({
      slug: "acme",
      display_name: "Acme Raffles",
      owner_wallet: "11111111111111111111111111111111",
      contact_email: "owner@acme.test",
      primary_color: "#88cfc4",
      accent_color: "#c9b5dc",
    });
    expect(t.status).toBe("active");
    expect(t.slug).toBe("acme");
  });

  it("rejects collision on existing slug", async () => {
    await createTenant({ slug: "dup", display_name: "Dup", owner_wallet: "11111111111111111111111111111111", contact_email: "a@a.com", primary_color: "#000000", accent_color: "#ffffff" });
    await expect(
      createTenant({ slug: "dup", display_name: "Dup2", owner_wallet: "22222222222222222222222222222222", contact_email: "b@b.com", primary_color: "#000000", accent_color: "#ffffff" })
    ).rejects.toThrow(/already exists|slug.*taken/i);
  });

  it("rejects invalid slug", async () => {
    await expect(
      createTenant({ slug: "Ad", display_name: "x", owner_wallet: "1", contact_email: "a@a.com", primary_color: "#000", accent_color: "#fff" })
    ).rejects.toThrow(/invalid slug/i);
  });

  it("rejects reserved slug", async () => {
    await expect(
      createTenant({ slug: "admin", display_name: "x", owner_wallet: "1", contact_email: "a@a.com", primary_color: "#000", accent_color: "#fff" })
    ).rejects.toThrow(/reserved|invalid/i);
  });
});

describe("getTenant", () => {
  it("returns null for nonexistent", async () => {
    expect(await getTenant("nope")).toBeNull();
  });

  it("returns tenant for existing slug", async () => {
    await createTenant({ slug: "foo", display_name: "Foo", owner_wallet: "11111111111111111111111111111111", contact_email: "a@a.com", primary_color: "#000", accent_color: "#fff" });
    const t = await getTenant("foo");
    expect(t).not.toBeNull();
    expect(t?.display_name).toBe("Foo");
  });
});
```

- [ ] **Step 3: Run — expect import failures**

```bash
npx vitest run src/lib/raas/tenant.test.ts 2>&1 | tail -20
```
Expected: FAIL.

- [ ] **Step 4: Implement**

```ts
// src/lib/raas/tenant.ts
import "server-only";
import { Redis } from "@upstash/redis";
import type { Tenant } from "@/types/raas";
import { isValidSlug } from "./slug.js";

const redis = Redis.fromEnv();

const TENANT_KEY = (slug: string) => `raas:tenant:${slug}`;
const SLUG_RESERVATION_KEY = (slug: string) => `raas:slug:${slug}`;
const OWNER_INDEX_KEY = (wallet: string) => `raas:owner:${wallet}`;

export interface CreateTenantInput {
  slug: string;
  display_name: string;
  owner_wallet: string;
  contact_email: string;
  primary_color: string;
  accent_color: string;
  treasury_wallet?: string;   // default = owner_wallet
  logo_url?: string | null;
  font_pair?: "space-grotesk" | "inter" | "archivo" | "jetbrains-mono";
  hero_headline?: string;
  hero_tagline?: string;
}

export async function createTenant(input: CreateTenantInput): Promise<Tenant> {
  if (!isValidSlug(input.slug)) {
    throw new Error(`invalid slug: ${input.slug}`);
  }

  const tenant: Tenant = {
    slug: input.slug,
    display_name: input.display_name,
    status: "active",
    owner_wallet: input.owner_wallet,
    treasury_wallet: input.treasury_wallet ?? input.owner_wallet,
    contact_email: input.contact_email,
    created_at: new Date().toISOString(),
    branding: {
      logo_url: input.logo_url ?? null,
      primary_color: input.primary_color,
      accent_color: input.accent_color,
      font_pair: input.font_pair ?? "space-grotesk",
      hero_headline: input.hero_headline ?? `${input.display_name} Raffles`,
      hero_tagline: input.hero_tagline ?? "On-chain raffles, branded for you.",
      faq_overrides: {},
    },
    features: {
      recurring_enabled: false,
      custom_share_assets: false,
      friends_invite: false,
    },
    limits: {
      max_active_pools: 50,
      max_monthly_pot_lamports: 1_000_000_000_000,
    },
  };

  // Atomic reservation via setnx — if another caller already took the slug,
  // setnx returns 0 and we reject.
  const reserved = await redis.setnx(SLUG_RESERVATION_KEY(input.slug), {
    reserved_by_wallet: input.owner_wallet,
    reserved_at: tenant.created_at,
  });
  if (reserved === 0) {
    throw new Error(`slug already exists: ${input.slug}`);
  }

  await redis.set(TENANT_KEY(input.slug), tenant);

  // Owner→slug index (append-style: read, push, write)
  const owned = (await redis.get<string[]>(OWNER_INDEX_KEY(input.owner_wallet))) ?? [];
  if (!owned.includes(input.slug)) {
    owned.push(input.slug);
    await redis.set(OWNER_INDEX_KEY(input.owner_wallet), owned);
  }

  return tenant;
}

export async function getTenant(slug: string): Promise<Tenant | null> {
  if (!isValidSlug(slug)) return null;
  return await redis.get<Tenant>(TENANT_KEY(slug));
}

export async function isSlugReserved(slug: string): Promise<boolean> {
  const v = await redis.get(SLUG_RESERVATION_KEY(slug));
  return v !== null;
}

export async function listOwnerSlugs(wallet: string): Promise<string[]> {
  return (await redis.get<string[]>(OWNER_INDEX_KEY(wallet))) ?? [];
}

// Internal: only exposed for use from `/api/r/tenant/[slug]/route.ts` setSuspended endpoint (deferred to Plan 3 operator admin). Not used in MVP.
export async function _setStatus(slug: string, status: "active" | "suspended"): Promise<void> {
  const t = await getTenant(slug);
  if (!t) throw new Error(`tenant not found: ${slug}`);
  t.status = status;
  await redis.set(TENANT_KEY(slug), t);
}
```

- [ ] **Step 5: Run tests until GREEN**

```bash
npx vitest run src/lib/raas/tenant.test.ts 2>&1 | tail -20
```
Expected: all PASS. If mock setup needs adjustment to match the actual `@upstash/redis` API surface used, follow whatever pattern existing tests use (look at `src/lib/profile-store.test.ts` or `src/lib/friend-store.test.ts` for the canonical mock).

- [ ] **Step 6: TDD validation**

Temporarily comment out the `setnx` collision check in `createTenant`. Re-run — the "rejects collision" test must FAIL. Restore. Verify green.

- [ ] **Step 7: Commit**

```bash
git add src/lib/raas/tenant.ts src/lib/raas/tenant.test.ts
git commit -m "feat(raas): tenant KV CRUD (create/get/list/reserve) + tests"
```

### Task 4: Pool attribution

**Files:**
- Create: `src/lib/raas/pool-attribution.ts`
- Create: `src/lib/raas/pool-attribution.test.ts`

- [ ] **Step 1: Failing test**

```ts
// src/lib/raas/pool-attribution.test.ts
import { describe, it, expect } from "vitest";
import { attributePool, getPoolTenant, listTenantPools } from "./pool-attribution.js";

describe("attributePool", () => {
  it("writes pool→tenant mapping", async () => {
    await attributePool({
      pool_pubkey: "Pool1111111111111111111111111111111111111111",
      tenant_slug: "acme",
      created_via: "manual",
    });
    const result = await getPoolTenant("Pool1111111111111111111111111111111111111111");
    expect(result?.tenant_slug).toBe("acme");
  });

  it("appends to tenant's pool index", async () => {
    await attributePool({ pool_pubkey: "Pool2222222222222222222222222222222222222222", tenant_slug: "acme2", created_via: "manual" });
    await attributePool({ pool_pubkey: "Pool3333333333333333333333333333333333333333", tenant_slug: "acme2", created_via: "manual" });
    const pools = await listTenantPools("acme2");
    expect(pools).toContain("Pool2222222222222222222222222222222222222222");
    expect(pools).toContain("Pool3333333333333333333333333333333333333333");
  });
});

describe("getPoolTenant", () => {
  it("returns null for unknown pool", async () => {
    expect(await getPoolTenant("PoolNonExistent11111111111111111111111111111")).toBeNull();
  });
});
```

- [ ] **Step 2: Run — FAIL**

```bash
npx vitest run src/lib/raas/pool-attribution.test.ts 2>&1 | tail -10
```
Expected: import error.

- [ ] **Step 3: Implement**

```ts
// src/lib/raas/pool-attribution.ts
import "server-only";
import { Redis } from "@upstash/redis";
import type { PoolAttribution } from "@/types/raas";

const redis = Redis.fromEnv();

const POOL_KEY = (pubkey: string) => `raas:pool:${pubkey}`;
const TENANT_POOLS_KEY = (slug: string) => `raas:tenant:${slug}:pools`;

export interface AttributePoolInput {
  pool_pubkey: string;
  tenant_slug: string;
  created_via: "manual";
}

export async function attributePool(input: AttributePoolInput): Promise<void> {
  const attribution: PoolAttribution = {
    tenant_slug: input.tenant_slug,
    created_at: new Date().toISOString(),
    created_via: input.created_via,
  };
  await redis.set(POOL_KEY(input.pool_pubkey), attribution);

  // Prepend to tenant's pool index (most-recent first).
  const existing = (await redis.get<string[]>(TENANT_POOLS_KEY(input.tenant_slug))) ?? [];
  if (!existing.includes(input.pool_pubkey)) {
    existing.unshift(input.pool_pubkey);
    await redis.set(TENANT_POOLS_KEY(input.tenant_slug), existing);
  }
}

export async function getPoolTenant(pool_pubkey: string): Promise<PoolAttribution | null> {
  return await redis.get<PoolAttribution>(POOL_KEY(pool_pubkey));
}

export async function listTenantPools(slug: string): Promise<string[]> {
  return (await redis.get<string[]>(TENANT_POOLS_KEY(slug))) ?? [];
}
```

- [ ] **Step 4: Run — GREEN**

```bash
npx vitest run src/lib/raas/pool-attribution.test.ts 2>&1 | tail -10
```
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/lib/raas/pool-attribution.ts src/lib/raas/pool-attribution.test.ts
git commit -m "feat(raas): pool→tenant attribution + tenant pool index"
```

---

## Phase B — Middleware + tenant resolution

Goal: tenant resolved from URL path before any page renders; tenant config available via React Context in tenant routes.

### Task 5: Middleware

**Files:**
- Create: `src/middleware.ts`

Per spec §5.2: middleware matches only `/r/[tenant]/*` and `/api/r/[tenant]/*`. For everything else, pass through (existing Tombola routes unaffected). Resolves the `[tenant]` segment to the slug, fetches the tenant from KV, and attaches it to the request via headers.

- [ ] **Step 1: Implement middleware**

```ts
// src/middleware.ts — Tenant resolution for RaaS routes.
import { NextResponse, type NextRequest } from "next/server";

const MATCHER_RE = /^\/(?:r|api\/r)\/([a-z0-9][a-z0-9-]{1,30}[a-z0-9]|[a-z0-9]{3})(?:\/|$)/;
const PUBLIC_RAAS_PATHS = new Set(["/r", "/r/", "/r/onboard"]);

export async function middleware(request: NextRequest) {
  const { pathname } = request.nextUrl;

  // Pass-through for non-RaaS routes.
  if (!pathname.startsWith("/r/") && !pathname.startsWith("/api/r/")) {
    return NextResponse.next();
  }

  // Public RaaS paths (no tenant binding).
  if (PUBLIC_RAAS_PATHS.has(pathname) || pathname.startsWith("/r/onboard")) {
    return NextResponse.next();
  }

  const match = MATCHER_RE.exec(pathname);
  if (!match) {
    return NextResponse.next();
  }

  const slug = match[1];

  // Tenant existence check goes through the API rather than direct KV calls
  // here, because Edge middleware can't import Node-only modules like
  // @upstash/redis directly. We do a fire-and-forget header pass and let the
  // page-level layout do the actual KV lookup with its own error handling.
  //
  // (If/when Edge KV becomes feasible — e.g. via Upstash REST adapter — this
  // can move into middleware proper for early-rejection of unknown slugs.)
  const response = NextResponse.next();
  response.headers.set("x-raas-tenant-slug", slug);
  return response;
}

export const config = {
  matcher: [
    "/r/:path*",
    "/api/r/:path*",
  ],
};
```

- [ ] **Step 2: Verify middleware compiles**

```bash
npx tsc --noEmit src/middleware.ts 2>&1 | tail -5
```
Expected: no errors.

- [ ] **Step 3: Commit**

```bash
git add src/middleware.ts
git commit -m "feat(raas): middleware for /r/[tenant]/* tenant slug resolution"
```

### Task 6: Tenant context + layout

**Files:**
- Create: `src/components/raas/TenantContext.tsx`
- Create: `src/app/r/[tenant]/layout.tsx`

- [ ] **Step 1: Tenant context provider**

```tsx
// src/components/raas/TenantContext.tsx — Client-side tenant access.
"use client";

import { createContext, useContext, type ReactNode } from "react";
import type { Tenant } from "@/types/raas";

const TenantCtx = createContext<Tenant | null>(null);

export function TenantProvider({
  tenant,
  children,
}: {
  tenant: Tenant;
  children: ReactNode;
}) {
  return <TenantCtx.Provider value={tenant}>{children}</TenantCtx.Provider>;
}

export function useTenant(): Tenant {
  const v = useContext(TenantCtx);
  if (!v) throw new Error("useTenant() must be used inside <TenantProvider>");
  return v;
}
```

- [ ] **Step 2: Tenant layout (server component)**

```tsx
// src/app/r/[tenant]/layout.tsx — RaaS tenant layout.
// Resolves tenant from KV, hydrates CSS vars, attaches React context.
import { notFound } from "next/navigation";
import { getTenant } from "@/lib/raas/tenant";
import { TenantProvider } from "@/components/raas/TenantContext";

export default async function TenantLayout({
  children,
  params,
}: {
  children: React.ReactNode;
  params: Promise<{ tenant: string }>;
}) {
  const { tenant: slug } = await params;
  const tenant = await getTenant(slug);

  if (!tenant || tenant.status !== "active") {
    notFound();
  }

  return (
    <>
      <style
        dangerouslySetInnerHTML={{
          __html: `
            :root {
              --raas-primary: ${tenant.branding.primary_color};
              --raas-accent: ${tenant.branding.accent_color};
            }
          `,
        }}
      />
      <TenantProvider tenant={tenant}>{children}</TenantProvider>
    </>
  );
}
```

- [ ] **Step 3: Sanity-test it loads without crash**

Manual:
```bash
npm run dev
# Visit http://localhost:3000/r/nonexistent — must 404.
# Visit http://localhost:3000/r/ → /r/ should pass through (no tenant binding).
```

(Full E2E tests come in Phase H. This step is a smoke check.)

- [ ] **Step 4: Commit**

```bash
git add src/components/raas/TenantContext.tsx src/app/r/[tenant]/layout.tsx
git commit -m "feat(raas): tenant layout + TenantProvider context + CSS-var hydration"
```

---

## Phase C — Onboarding wizard

Goal: a connected wallet can complete a 6-step wizard and land on `/r/[slug]/admin` (which in MVP is just a placeholder).

### Task 7: API — POST /api/r/tenant (create tenant)

**Files:**
- Create: `src/app/api/r/tenant/route.ts`

- [ ] **Step 1: Implement route handler**

```ts
// src/app/api/r/tenant/route.ts — Tenant creation endpoint.
import { NextResponse } from "next/server";
import { createTenant } from "@/lib/raas/tenant";
import { isValidSlug } from "@/lib/raas/slug";
import { Ratelimit } from "@upstash/ratelimit";
import { Redis } from "@upstash/redis";

const limiter = new Ratelimit({
  redis: Redis.fromEnv(),
  limiter: Ratelimit.fixedWindow(3, "1 h"),
  prefix: "raas:onboard:rl",
});

export async function POST(request: Request) {
  const ip = request.headers.get("x-forwarded-for") ?? "unknown";
  const { success } = await limiter.limit(ip);
  if (!success) {
    return NextResponse.json({ error: "rate_limited" }, { status: 429 });
  }

  let body: Record<string, unknown>;
  try {
    body = await request.json();
  } catch {
    return NextResponse.json({ error: "invalid_json" }, { status: 400 });
  }

  // Required fields
  const required = [
    "slug",
    "display_name",
    "owner_wallet",
    "contact_email",
    "primary_color",
    "accent_color",
  ];
  for (const field of required) {
    if (typeof body[field] !== "string" || !body[field]) {
      return NextResponse.json(
        { error: "missing_field", field },
        { status: 400 },
      );
    }
  }

  const slug = body.slug as string;
  if (!isValidSlug(slug)) {
    return NextResponse.json({ error: "invalid_slug", slug }, { status: 400 });
  }

  try {
    const tenant = await createTenant({
      slug,
      display_name: body.display_name as string,
      owner_wallet: body.owner_wallet as string,
      contact_email: body.contact_email as string,
      primary_color: body.primary_color as string,
      accent_color: body.accent_color as string,
      treasury_wallet: body.treasury_wallet as string | undefined,
      logo_url: body.logo_url as string | null | undefined,
      font_pair: body.font_pair as
        | "space-grotesk"
        | "inter"
        | "archivo"
        | "jetbrains-mono"
        | undefined,
      hero_headline: body.hero_headline as string | undefined,
      hero_tagline: body.hero_tagline as string | undefined,
    });
    return NextResponse.json({ tenant }, { status: 201 });
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    if (msg.includes("already exists") || msg.includes("taken")) {
      return NextResponse.json({ error: "slug_taken", slug }, { status: 409 });
    }
    return NextResponse.json({ error: "internal", detail: msg }, { status: 500 });
  }
}
```

- [ ] **Step 2: Commit**

```bash
git add src/app/api/r/tenant/route.ts
git commit -m "feat(raas): POST /api/r/tenant — tenant creation w/ rate limit"
```

### Task 8: Onboarding wizard UI (single component, multi-step)

**Files:**
- Create: `src/components/raas/OnboardingWizard.tsx`
- Create: `src/app/r/onboard/page.tsx`

For MVP, keep the wizard as ONE client component with internal step state, rather than splitting into separate step files (faster to ship; the per-step file structure was aspirational). Splitting can come in Plan 3 if step count grows.

- [ ] **Step 1: Implement the wizard component**

```tsx
// src/components/raas/OnboardingWizard.tsx
"use client";

import { useState } from "react";
import { useWallet } from "@solana/wallet-adapter-react";
import { useRouter } from "next/navigation";
import { slugify, isValidSlug } from "@/lib/raas/slug";

type Step = "wallet" | "brand" | "style" | "review";

const FONT_PAIRS = [
  { id: "space-grotesk", label: "Space Grotesk (default)" },
  { id: "inter", label: "Inter" },
  { id: "archivo", label: "Archivo" },
  { id: "jetbrains-mono", label: "JetBrains Mono" },
] as const;

export function OnboardingWizard() {
  const { publicKey, connected } = useWallet();
  const router = useRouter();

  const [step, setStep] = useState<Step>("wallet");
  const [displayName, setDisplayName] = useState("");
  const [slug, setSlug] = useState("");
  const [contactEmail, setContactEmail] = useState("");
  const [primaryColor, setPrimaryColor] = useState("#88cfc4");
  const [accentColor, setAccentColor] = useState("#c9b5dc");
  const [fontPair, setFontPair] = useState<typeof FONT_PAIRS[number]["id"]>(
    "space-grotesk",
  );
  const [tosAccepted, setTosAccepted] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  function nextFromWallet() {
    if (!connected || !publicKey) return;
    setStep("brand");
  }

  function nextFromBrand() {
    setError(null);
    if (displayName.trim().length < 3) {
      setError("Name must be at least 3 characters");
      return;
    }
    const finalSlug = slug || slugify(displayName);
    if (!isValidSlug(finalSlug)) {
      setError("Slug must be 3-32 lowercase letters/numbers/dashes");
      return;
    }
    setSlug(finalSlug);
    if (!contactEmail.includes("@")) {
      setError("Valid email required");
      return;
    }
    setStep("style");
  }

  function nextFromStyle() {
    setStep("review");
  }

  async function submit() {
    if (!publicKey) return;
    setSubmitting(true);
    setError(null);
    try {
      const res = await fetch("/api/r/tenant", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          slug,
          display_name: displayName,
          owner_wallet: publicKey.toBase58(),
          contact_email: contactEmail,
          primary_color: primaryColor,
          accent_color: accentColor,
          font_pair: fontPair,
        }),
      });
      if (res.status === 409) {
        setError("That slug is already taken. Pick another.");
        setStep("brand");
        return;
      }
      if (!res.ok) {
        const body = await res.json().catch(() => ({}));
        setError(body.error ?? "Something went wrong. Try again.");
        return;
      }
      router.push(`/r/${slug}/admin`);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="max-w-xl mx-auto p-8 space-y-6">
      <h1 className="text-3xl font-bold">Run your own raffle</h1>
      <p className="text-sm opacity-70">Step: {step}</p>

      {error && (
        <div className="rounded-md bg-red-500/10 border border-red-500/30 p-3 text-red-200">
          {error}
        </div>
      )}

      {step === "wallet" && (
        <div className="space-y-4">
          <p>First, connect the wallet that will own this raffle space. That wallet receives all creator fees.</p>
          <p className="opacity-60 text-sm">{connected ? `Connected: ${publicKey?.toBase58().slice(0, 8)}…` : "Not connected"}</p>
          <button
            disabled={!connected}
            onClick={nextFromWallet}
            className="px-4 py-2 rounded-md bg-mint text-black disabled:opacity-30"
          >
            Continue
          </button>
        </div>
      )}

      {step === "brand" && (
        <div className="space-y-4">
          <label className="block">
            <span className="block text-sm mb-1">Display name</span>
            <input
              type="text"
              value={displayName}
              onChange={(e) => setDisplayName(e.target.value)}
              className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
              placeholder="MrBeast Raffles"
            />
          </label>
          <label className="block">
            <span className="block text-sm mb-1">URL slug</span>
            <input
              type="text"
              value={slug || slugify(displayName)}
              onChange={(e) => setSlug(e.target.value)}
              className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2 font-mono"
              placeholder="mrbeast"
            />
            <span className="block text-xs opacity-50 mt-1">
              tombola.app/r/{slug || slugify(displayName) || "your-slug"}
            </span>
          </label>
          <label className="block">
            <span className="block text-sm mb-1">Contact email</span>
            <input
              type="email"
              value={contactEmail}
              onChange={(e) => setContactEmail(e.target.value)}
              className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
              placeholder="you@yourbrand.com"
            />
          </label>
          <button onClick={nextFromBrand} className="px-4 py-2 rounded-md bg-mint text-black">
            Continue
          </button>
        </div>
      )}

      {step === "style" && (
        <div className="space-y-4">
          <label className="block">
            <span className="block text-sm mb-1">Primary color</span>
            <input type="color" value={primaryColor} onChange={(e) => setPrimaryColor(e.target.value)} />
            <span className="ml-2 font-mono text-sm">{primaryColor}</span>
          </label>
          <label className="block">
            <span className="block text-sm mb-1">Accent color</span>
            <input type="color" value={accentColor} onChange={(e) => setAccentColor(e.target.value)} />
            <span className="ml-2 font-mono text-sm">{accentColor}</span>
          </label>
          <label className="block">
            <span className="block text-sm mb-1">Font</span>
            <select
              value={fontPair}
              onChange={(e) => setFontPair(e.target.value as typeof fontPair)}
              className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
            >
              {FONT_PAIRS.map((f) => (
                <option key={f.id} value={f.id}>{f.label}</option>
              ))}
            </select>
          </label>
          <button onClick={nextFromStyle} className="px-4 py-2 rounded-md bg-mint text-black">
            Continue
          </button>
        </div>
      )}

      {step === "review" && (
        <div className="space-y-4">
          <div className="rounded-md border border-neutral-700 p-4 bg-neutral-900">
            <p><strong>Name:</strong> {displayName}</p>
            <p><strong>URL:</strong> tombola.app/r/{slug}</p>
            <p><strong>Email:</strong> {contactEmail}</p>
            <p><strong>Owner wallet:</strong> {publicKey?.toBase58().slice(0, 16)}…</p>
            <div className="flex gap-3 mt-3">
              <div className="w-12 h-12 rounded-md border border-white/30" style={{ background: primaryColor }} />
              <div className="w-12 h-12 rounded-md border border-white/30" style={{ background: accentColor }} />
            </div>
          </div>
          <label className="flex items-start gap-2 text-sm">
            <input type="checkbox" checked={tosAccepted} onChange={(e) => setTosAccepted(e.target.checked)} className="mt-1" />
            <span>I confirm I'm legally authorized to run raffles in my jurisdiction and accept the Tombola Terms of Service. Tombola is not responsible for any regulatory consequences of raffles I run.</span>
          </label>
          <button
            onClick={submit}
            disabled={!tosAccepted || submitting}
            className="px-4 py-2 rounded-md bg-mint text-black disabled:opacity-30"
          >
            {submitting ? "Creating…" : "Create raffle space"}
          </button>
        </div>
      )}
    </div>
  );
}
```

- [ ] **Step 2: Onboarding page**

```tsx
// src/app/r/onboard/page.tsx
import { OnboardingWizard } from "@/components/raas/OnboardingWizard";

export default function OnboardPage() {
  return <OnboardingWizard />;
}
```

- [ ] **Step 3: Manual smoke test**

```bash
npm run dev
# Visit http://localhost:3000/r/onboard
# Walk through: wallet → brand → style → review → submit
# Verify redirect to /r/[slug]/admin (will 404 in MVP if /admin doesn't exist yet; Task 11 stubs it)
```

- [ ] **Step 4: Commit**

```bash
git add src/components/raas/OnboardingWizard.tsx src/app/r/onboard/page.tsx
git commit -m "feat(raas): onboarding wizard (4 steps: wallet, brand, style, review)"
```

---

## Phase D — Tenant landing page

### Task 9: Tenant public landing

**Files:**
- Create: `src/app/r/[tenant]/page.tsx`
- Create: `src/components/raas/BrandedHeader.tsx`
- Create: `src/components/raas/PoweredByTombolaFooter.tsx`

- [ ] **Step 1: Branded header**

```tsx
// src/components/raas/BrandedHeader.tsx
import type { Tenant } from "@/types/raas";

export function BrandedHeader({ tenant }: { tenant: Tenant }) {
  return (
    <header className="border-b border-white/10 px-6 py-4 flex items-center justify-between">
      <div className="flex items-center gap-3">
        {tenant.branding.logo_url ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={tenant.branding.logo_url}
            alt={tenant.display_name}
            className="h-8 w-8 rounded-md"
          />
        ) : (
          <div
            className="h-8 w-8 rounded-md"
            style={{ background: tenant.branding.primary_color }}
          />
        )}
        <span className="font-semibold">{tenant.display_name}</span>
      </div>
    </header>
  );
}
```

- [ ] **Step 2: "Powered by Tombola" footer**

```tsx
// src/components/raas/PoweredByTombolaFooter.tsx
import Link from "next/link";

export function PoweredByTombolaFooter() {
  return (
    <footer className="border-t border-white/10 px-6 py-3 text-center text-xs opacity-60">
      Powered by{" "}
      <Link href="/" className="underline hover:opacity-100">
        Tombola
      </Link>
    </footer>
  );
}
```

- [ ] **Step 3: Tenant public landing page**

```tsx
// src/app/r/[tenant]/page.tsx
import { getTenant } from "@/lib/raas/tenant";
import { listTenantPools } from "@/lib/raas/pool-attribution";
import { notFound } from "next/navigation";
import { BrandedHeader } from "@/components/raas/BrandedHeader";
import { PoweredByTombolaFooter } from "@/components/raas/PoweredByTombolaFooter";
import Link from "next/link";

export const dynamic = "force-dynamic";

export default async function TenantPublicPage({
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
      <main className="px-6 py-12 max-w-4xl mx-auto space-y-12">
        <section className="text-center space-y-3">
          <h1
            className="text-4xl font-bold"
            style={{ color: tenant.branding.primary_color }}
          >
            {tenant.branding.hero_headline}
          </h1>
          <p className="opacity-80">{tenant.branding.hero_tagline}</p>
        </section>

        <section>
          <h2 className="text-xl font-semibold mb-4">Active raffles</h2>
          {pools.length === 0 ? (
            <p className="opacity-60">No active raffles yet.</p>
          ) : (
            <ul className="grid grid-cols-1 md:grid-cols-2 gap-4">
              {pools.map((p) => (
                <li
                  key={p}
                  className="rounded-md border border-white/10 p-4 hover:border-white/30"
                >
                  <Link href={`/r/${slug}/pool/${p}`} className="font-mono text-sm">
                    {p.slice(0, 16)}…
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </section>
      </main>
      <PoweredByTombolaFooter />
    </>
  );
}
```

- [ ] **Step 4: Commit**

```bash
git add src/app/r/[tenant]/page.tsx src/components/raas/BrandedHeader.tsx src/components/raas/PoweredByTombolaFooter.tsx
git commit -m "feat(raas): tenant public landing + branded header + Tombola attribution footer"
```

### Task 10: Tenant admin stub

**Files:**
- Create: `src/app/r/[tenant]/admin/page.tsx`

For MVP, the admin page is a minimal landing with a "Create raffle" CTA. Full dashboard is Plan 3.

- [ ] **Step 1: Implement stub**

```tsx
// src/app/r/[tenant]/admin/page.tsx
import { getTenant } from "@/lib/raas/tenant";
import { listTenantPools } from "@/lib/raas/pool-attribution";
import { notFound } from "next/navigation";
import { BrandedHeader } from "@/components/raas/BrandedHeader";
import { PoweredByTombolaFooter } from "@/components/raas/PoweredByTombolaFooter";
import Link from "next/link";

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
      <main className="px-6 py-12 max-w-3xl mx-auto space-y-8">
        <h1 className="text-2xl font-bold">{tenant.display_name} — Admin</h1>
        <p className="opacity-70">
          You're signed up. Use the link below to create your first raffle. The
          public can buy tickets from any raffle you create at{" "}
          <code className="font-mono">tombola.app/r/{slug}</code>.
        </p>
        <Link
          href={`/r/${slug}/create`}
          className="inline-block px-4 py-2 rounded-md bg-mint text-black font-semibold"
        >
          Create a raffle
        </Link>

        <section className="pt-6 border-t border-white/10">
          <h2 className="font-semibold mb-3">Your raffles ({pools.length})</h2>
          {pools.length === 0 ? (
            <p className="opacity-60 text-sm">None yet.</p>
          ) : (
            <ul className="space-y-2">
              {pools.map((p) => (
                <li key={p}>
                  <Link
                    href={`/r/${slug}/pool/${p}`}
                    className="font-mono text-sm hover:underline"
                  >
                    {p.slice(0, 24)}…
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </section>
      </main>
      <PoweredByTombolaFooter />
    </>
  );
}
```

- [ ] **Step 2: Commit**

```bash
git add src/app/r/[tenant]/admin/page.tsx
git commit -m "feat(raas): tenant admin stub w/ create-raffle CTA + pool list"
```

---

## Phase E — Create pool flow (Public mode only)

### Task 11: Create pool wizard

**Files:**
- Create: `src/app/r/[tenant]/create/page.tsx`
- Create: `src/components/raas/CreatePoolWizard.tsx`
- Create: `src/lib/raas/sol-usd.ts`

For MVP, Public mode only. Whitelisted mode is Plan 3.

- [ ] **Step 1: SOL/USD helper**

```ts
// src/lib/raas/sol-usd.ts
import "server-only";

/**
 * Fetch the current SOL/USD spot. Cached at 60s. Returns 0 on failure
 * (caller can fall back to "SOL only" display).
 */
let _cache: { price: number; at: number } | null = null;
const TTL_MS = 60_000;

export async function getSolUsd(): Promise<number> {
  if (_cache && Date.now() - _cache.at < TTL_MS) {
    return _cache.price;
  }
  try {
    const r = await fetch(
      "https://api.coingecko.com/api/v3/simple/price?ids=solana&vs_currencies=usd",
      { next: { revalidate: 60 } },
    );
    if (!r.ok) return 0;
    const body = (await r.json()) as { solana?: { usd?: number } };
    const price = body.solana?.usd ?? 0;
    _cache = { price, at: Date.now() };
    return price;
  } catch {
    return 0;
  }
}
```

- [ ] **Step 2: Create-pool wizard (Public mode)**

```tsx
// src/components/raas/CreatePoolWizard.tsx
"use client";

import { useState } from "react";
import { useWallet } from "@solana/wallet-adapter-react";
import { useRouter } from "next/navigation";
import type { Tenant } from "@/types/raas";

interface Props {
  tenant: Tenant;
  solUsd: number; // 0 if unavailable
}

const DURATIONS = [
  { label: "1 hour", seconds: 3600 },
  { label: "6 hours", seconds: 21600 },
  { label: "24 hours", seconds: 86400 },
  { label: "3 days", seconds: 259200 },
  { label: "7 days", seconds: 604800 },
];

const LAMPORTS_PER_SOL = 1_000_000_000;

export function CreatePoolWizard({ tenant, solUsd }: Props) {
  const { publicKey, signTransaction } = useWallet();
  const router = useRouter();

  const [name, setName] = useState("");
  const [prizeDesc, setPrizeDesc] = useState("");
  const [priceSol, setPriceSol] = useState(0.05);
  const [duration, setDuration] = useState(DURATIONS[2].seconds); // 24h default
  const [creatorFeeBps, setCreatorFeeBps] = useState(1500); // 15% default
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const priceUsd = (priceSol * solUsd).toFixed(2);
  const creatorFeePct = (creatorFeeBps / 100).toFixed(1);

  async function submit() {
    if (!publicKey || !signTransaction) {
      setError("Connect your wallet first.");
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      // 1) Build + sign + submit on-chain create_private_pool tx (Public mode = invite_root = zeros)
      // The exact construction depends on the sdk-v2 RaffleClient surface.
      // Conceptually:
      //   const client = new RaffleClient({ rpc });
      //   const ix = await client.createPrivatePool({
      //     creator: walletAdapterSigner,
      //     poolId: BigInt(Date.now()),
      //     ticketPrice: BigInt(Math.round(priceSol * LAMPORTS_PER_SOL)),
      //     duration: BigInt(duration),
      //     creatorFeeBps,
      //     accessMode: { whitelistMode: {} }, // codama union variant
      //     merkleRoot: new Uint8Array(32),    // zeros = no gating in MVP semantic
      //   });
      //   const sig = await sendKitTx(wallet, ix);
      //
      // Then derive the pool PDA and POST attribution:
      //   await fetch(`/api/r/pool/${poolPubkey}/attribute`, { ... });
      //
      // For Plan 2, the implementer should use the project's existing
      // sdk-v2 + kit-to-web3 bridge pattern (see src/lib/kit-to-web3.ts +
      // BuyTicketPrivateButton.tsx for the reference flow).
      throw new Error(
        "STUB: see Task 12 for the actual on-chain submit path. Replace this throw with the real client call.",
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="space-y-6">
      <h1 className="text-2xl font-bold">Create a raffle</h1>

      <label className="block">
        <span className="text-sm">Raffle name</span>
        <input
          type="text"
          value={name}
          onChange={(e) => setName(e.target.value)}
          className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
          placeholder="Weekly #1"
        />
      </label>

      <label className="block">
        <span className="text-sm">Prize description</span>
        <textarea
          value={prizeDesc}
          onChange={(e) => setPrizeDesc(e.target.value)}
          className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
          rows={2}
          placeholder="50 SOL prize pot — winner takes all"
        />
      </label>

      <label className="block">
        <span className="text-sm">Ticket price (SOL)</span>
        <input
          type="number"
          step="0.001"
          min="0.001"
          value={priceSol}
          onChange={(e) => setPriceSol(parseFloat(e.target.value) || 0)}
          className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
        />
        {solUsd > 0 && (
          <span className="text-xs opacity-60">≈ ${priceUsd} USD</span>
        )}
      </label>

      <label className="block">
        <span className="text-sm">Duration</span>
        <select
          value={duration}
          onChange={(e) => setDuration(parseInt(e.target.value))}
          className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
        >
          {DURATIONS.map((d) => (
            <option key={d.seconds} value={d.seconds}>
              {d.label}
            </option>
          ))}
        </select>
      </label>

      <label className="block">
        <span className="text-sm">
          Your cut: <strong>{creatorFeePct}%</strong>
        </span>
        <input
          type="range"
          min="0"
          max="3000"
          step="50"
          value={creatorFeeBps}
          onChange={(e) => setCreatorFeeBps(parseInt(e.target.value))}
          className="w-full"
        />
        <span className="text-xs opacity-60">
          On a 100 SOL pot, you'd earn {(100 * (creatorFeeBps / 10000)).toFixed(1)} SOL.
          Tombola takes 1% ({(100 * 0.01).toFixed(1)} SOL).
          Winner gets {(100 * (1 - 0.01 - creatorFeeBps / 10000)).toFixed(1)} SOL.
        </span>
      </label>

      {error && (
        <div className="rounded-md bg-red-500/10 border border-red-500/30 p-3 text-red-200 text-sm">
          {error}
        </div>
      )}

      <button
        onClick={submit}
        disabled={submitting || !publicKey || !name}
        className="px-4 py-2 rounded-md bg-mint text-black font-semibold disabled:opacity-30"
      >
        {submitting ? "Creating…" : "Create raffle"}
      </button>
    </div>
  );
}
```

- [ ] **Step 3: Create-pool page**

```tsx
// src/app/r/[tenant]/create/page.tsx
import { getTenant } from "@/lib/raas/tenant";
import { getSolUsd } from "@/lib/raas/sol-usd";
import { notFound } from "next/navigation";
import { BrandedHeader } from "@/components/raas/BrandedHeader";
import { PoweredByTombolaFooter } from "@/components/raas/PoweredByTombolaFooter";
import { CreatePoolWizard } from "@/components/raas/CreatePoolWizard";

export default async function CreatePoolPage({
  params,
}: {
  params: Promise<{ tenant: string }>;
}) {
  const { tenant: slug } = await params;
  const tenant = await getTenant(slug);
  if (!tenant) notFound();
  const solUsd = await getSolUsd();

  return (
    <>
      <BrandedHeader tenant={tenant} />
      <main className="px-6 py-12 max-w-xl mx-auto">
        <CreatePoolWizard tenant={tenant} solUsd={solUsd} />
      </main>
      <PoweredByTombolaFooter />
    </>
  );
}
```

- [ ] **Step 4: Commit (stub form, no chain yet)**

```bash
git add src/app/r/[tenant]/create/page.tsx src/components/raas/CreatePoolWizard.tsx src/lib/raas/sol-usd.ts
git commit -m "feat(raas): create-raffle wizard UI scaffold (Public mode; chain submit stubbed)"
```

### Task 12: Wire CreatePoolWizard to sdk-v2

**Files:**
- Modify: `src/components/raas/CreatePoolWizard.tsx`
- Create: `src/app/api/r/pool/[pubkey]/attribute/route.ts`

This is the integration step. Read `src/components/BuyTicketPrivateButton.tsx` for the canonical "wallet adapter → kit instruction → submit tx" flow. Mirror its structure but for `createPrivatePool`.

- [ ] **Step 1: Read existing transaction-submission pattern**

```bash
cat src/components/BuyTicketPrivateButton.tsx | head -80
cat src/lib/kit-to-web3.ts | head -60
```

The pattern (paraphrased):
1. Build Kit instruction via the RaffleClient method
2. Convert to web3.js `TransactionInstruction` using `kit-to-web3.ts`
3. Wrap in a `Transaction`, set fee payer + blockhash
4. `signTransaction` → `sendRawTransaction` → confirm

- [ ] **Step 2: Implement the submit function in CreatePoolWizard**

Replace the `throw new Error("STUB:...")` block with the real submission:

```ts
async function submit() {
  if (!publicKey || !signTransaction) {
    setError("Connect your wallet first.");
    return;
  }
  setSubmitting(true);
  setError(null);
  try {
    const { RaffleClient } = await import("@tombola/sdk-v2");
    const { Connection, PublicKey, Transaction } = await import("@solana/web3.js");
    const { createSolanaRpcFromTransport, createDefaultRpcTransport } = await import("@solana/kit");
    const { kitInstructionToWeb3 } = await import("@/lib/kit-to-web3");

    const rpcUrl = process.env.NEXT_PUBLIC_SOLANA_RPC_URL ?? "https://api.devnet.solana.com";
    const rpc = createSolanaRpcFromTransport(createDefaultRpcTransport({ url: rpcUrl }));
    const conn = new Connection(rpcUrl, "confirmed");

    const client = new RaffleClient({ rpc });

    const poolId = BigInt(Date.now() & 0x7fffffff); // pool_id unique-per-creator; ms truncated to fit u64 safely
    const ticketPriceLamports = BigInt(Math.round(priceSol * LAMPORTS_PER_SOL));
    const durationSeconds = BigInt(duration);

    const kitIx = await client.createPrivatePool({
      creator: { address: publicKey.toBase58() } as any,   // wallet-adapter shim — match RaffleClient's signer typing
      poolId,
      ticketPrice: ticketPriceLamports,
      duration: durationSeconds,
      creatorFeeBps,
      // Public mode = WhitelistMode with all-zeros merkle root (any wallet can buy_ticket_private once whitelisted, but we never whitelist anyone — see plan note below)
      // ALTERNATIVE: AccessMode.WhitelistMode but never gate; v2 program accepts this. For true Public-without-whitelist, the spec called for invite_root=None semantics; the on-chain program currently requires a Merkle root field. Using zeros is the agreed sentinel.
      accessMode: { whitelistMode: {} } as any,
      merkleRoot: new Uint8Array(32),
    });

    const web3Ix = kitInstructionToWeb3(kitIx);
    const tx = new Transaction().add(web3Ix);
    tx.feePayer = publicKey;
    tx.recentBlockhash = (await conn.getLatestBlockhash()).blockhash;

    const signed = await signTransaction(tx);
    const sig = await conn.sendRawTransaction(signed.serialize());
    await conn.confirmTransaction(sig, "confirmed");

    // Derive pool PDA for attribution
    const [poolPda] = PublicKey.findProgramAddressSync(
      [
        Buffer.from("private_pool"),
        publicKey.toBuffer(),
        Buffer.from(new BigInt64Array([poolId]).buffer),
      ],
      new PublicKey("AVbducCFnioqM8j8S6DVe6xK3DS79Bf7ciVVv8d37XLQ"),  // v2 program ID
    );

    await fetch(`/api/r/pool/${poolPda.toBase58()}/attribute`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ tenant_slug: tenant.slug }),
    });

    router.push(`/r/${tenant.slug}/pool/${poolPda.toBase58()}`);
  } catch (e) {
    setError(e instanceof Error ? e.message : String(e));
  } finally {
    setSubmitting(false);
  }
}
```

**Note on the `as any` shims:** the wallet-adapter signer and kit's TransactionSigner have different shapes. The existing `src/lib/kit-to-web3.ts` handles the instruction-side translation; the signer-side is the responsibility of the caller. Look at how `BuyTicketPrivateButton.tsx` handles this and mirror that exact approach — copy the wrapper pattern even if it requires more lines than the shorthand above.

- [ ] **Step 3: Attribution API endpoint**

```ts
// src/app/api/r/pool/[pubkey]/attribute/route.ts
import { NextResponse } from "next/server";
import { attributePool } from "@/lib/raas/pool-attribution";
import { getTenant } from "@/lib/raas/tenant";

export async function POST(
  request: Request,
  { params }: { params: Promise<{ pubkey: string }> },
) {
  const { pubkey } = await params;
  let body: { tenant_slug?: string };
  try {
    body = await request.json();
  } catch {
    return NextResponse.json({ error: "invalid_json" }, { status: 400 });
  }
  if (!body.tenant_slug) {
    return NextResponse.json({ error: "missing_tenant_slug" }, { status: 400 });
  }
  const tenant = await getTenant(body.tenant_slug);
  if (!tenant || tenant.status !== "active") {
    return NextResponse.json({ error: "tenant_not_found" }, { status: 404 });
  }

  await attributePool({
    pool_pubkey: pubkey,
    tenant_slug: body.tenant_slug,
    created_via: "manual",
  });
  return NextResponse.json({ ok: true }, { status: 201 });
}
```

- [ ] **Step 4: Smoke test (devnet or local validator required)**

If v2 is deployed to devnet:
```bash
NEXT_PUBLIC_SOLANA_RPC_URL=https://api.devnet.solana.com npm run dev
# Visit /r/onboard, sign up, then /r/[slug]/create, submit a raffle.
# Verify the tx confirms and the page redirects to /r/[slug]/pool/[pubkey].
```

If v2 not yet deployed: skip the on-chain submit and verify the UI renders + form validation works without errors. Mark Step 4 as "manual UAT pending devnet deploy."

- [ ] **Step 5: Commit**

```bash
git add src/components/raas/CreatePoolWizard.tsx src/app/api/r/pool/[pubkey]/attribute/route.ts
git commit -m "feat(raas): wire CreatePoolWizard to sdk-v2 createPrivatePool + attribution"
```

---

## Phase F — Branded pool detail + buy flow + fee transparency

### Task 13: Fee breakdown panel

**Files:**
- Create: `src/components/raas/FeeBreakdownPanel.tsx`

Per spec §8.4: every buy surface MUST display ticket price + creator fee % + 1% protocol fee + net-to-pot, in equal visual weight to the buy button. Values read from on-chain `pool.creator_fee_bps`, never from KV.

- [ ] **Step 1: Implement**

```tsx
// src/components/raas/FeeBreakdownPanel.tsx
"use client";

const PROTOCOL_FEE_BPS = 100;

export function FeeBreakdownPanel({
  ticketPriceLamports,
  creatorFeeBps,
  tenantDisplayName,
}: {
  ticketPriceLamports: bigint;
  creatorFeeBps: number;
  tenantDisplayName: string;
}) {
  const LAMPORTS_PER_SOL = 1_000_000_000n;
  const priceSol = Number(ticketPriceLamports) / Number(LAMPORTS_PER_SOL);
  const creatorPct = creatorFeeBps / 100;
  const protocolPct = PROTOCOL_FEE_BPS / 100;
  const netPct = 100 - creatorPct - protocolPct;

  const creatorLamports = (ticketPriceLamports * BigInt(creatorFeeBps)) / 10_000n;
  const protocolLamports = (ticketPriceLamports * BigInt(PROTOCOL_FEE_BPS)) / 10_000n;
  const netLamports = ticketPriceLamports - creatorLamports - protocolLamports;

  const fmtSol = (lamports: bigint) =>
    (Number(lamports) / Number(LAMPORTS_PER_SOL)).toFixed(4);

  return (
    <div className="rounded-md border border-white/10 bg-neutral-900 p-4 space-y-1.5 text-sm font-mono">
      <div className="flex justify-between">
        <span className="opacity-70">Ticket</span>
        <span>{priceSol.toFixed(4)} SOL</span>
      </div>
      <div className="flex justify-between">
        <span className="opacity-70">
          Creator fee ({creatorPct.toFixed(1)}% → {tenantDisplayName})
        </span>
        <span>{fmtSol(creatorLamports)} SOL</span>
      </div>
      <div className="flex justify-between">
        <span className="opacity-70">
          Protocol fee ({protocolPct.toFixed(1)}% → Tombola)
        </span>
        <span>{fmtSol(protocolLamports)} SOL</span>
      </div>
      <div className="flex justify-between border-t border-white/10 pt-1.5 mt-1.5 font-semibold">
        <span>To prize pot ({netPct.toFixed(1)}%)</span>
        <span>{fmtSol(netLamports)} SOL</span>
      </div>
    </div>
  );
}
```

- [ ] **Step 2: Unit test**

```ts
// src/components/raas/FeeBreakdownPanel.test.tsx
import { describe, it, expect } from "vitest";
import { render } from "@testing-library/react";
import { FeeBreakdownPanel } from "./FeeBreakdownPanel";

describe("FeeBreakdownPanel", () => {
  it("renders fee math for 0.05 SOL ticket at 15% creator fee", () => {
    const { container } = render(
      <FeeBreakdownPanel
        ticketPriceLamports={50_000_000n}
        creatorFeeBps={1500}
        tenantDisplayName="Acme"
      />,
    );
    const text = container.textContent ?? "";
    expect(text).toContain("0.0500 SOL");                    // Ticket
    expect(text).toContain("Creator fee (15.0% → Acme)");
    expect(text).toContain("0.0075 SOL");                    // creator share
    expect(text).toContain("Protocol fee (1.0% → Tombola)");
    expect(text).toContain("0.0005 SOL");                    // protocol share
    expect(text).toContain("To prize pot (84.0%)");
    expect(text).toContain("0.0420 SOL");                    // net share
  });
});
```

- [ ] **Step 3: Run test**

```bash
npx vitest run src/components/raas/FeeBreakdownPanel.test.tsx 2>&1 | tail -10
```
Expected: PASS.

- [ ] **Step 4: Commit**

```bash
git add src/components/raas/FeeBreakdownPanel.tsx src/components/raas/FeeBreakdownPanel.test.tsx
git commit -m "feat(raas): mandatory FeeBreakdownPanel — on-chain-sourced fee transparency"
```

### Task 14: Branded pool detail page

**Files:**
- Create: `src/app/r/[tenant]/pool/[pubkey]/page.tsx`
- Create: `src/lib/raas/pool-fetch.ts`

The page fetches pool state from on-chain via sdk-v2 + RPC, renders the branded layout, and includes the `FeeBreakdownPanel` plus a buy button that delegates to the existing `BuyTicketPrivateButton` (re-imported, not edited).

- [ ] **Step 1: Pool-fetch helper**

```ts
// src/lib/raas/pool-fetch.ts
import "server-only";
import { Connection, PublicKey } from "@solana/web3.js";

const RPC_URL = process.env.NEXT_PUBLIC_SOLANA_RPC_URL ?? "https://api.devnet.solana.com";

export interface PoolFetchedState {
  pool_pubkey: string;
  creator: string;
  ticket_price_lamports: string;     // BigInt as string for serialization
  close_time: number;                // unix seconds
  total_tickets: number;
  total_pot_lamports: string;
  creator_fee_bps: number;
  state: "Open" | "AwaitingVrf" | "Resolved";
  winner: string | null;
  winning_ticket: number | null;
}

export async function fetchPoolState(
  pool_pubkey: string,
): Promise<PoolFetchedState | null> {
  // For Plan 2, use sdk-v2's decoded-account fetcher.
  // Pattern: const acc = await fetchPrivatePoolAccount(rpc, address(pool_pubkey));
  // Codama generates a typed fetcher for each account type.
  //
  // The implementer should consult sdk-v2/src/generated/accounts/privatePool.ts
  // (or equivalent) for the exact API.
  //
  // Below is a placeholder skeleton — replace with the real fetch.

  const conn = new Connection(RPC_URL, "confirmed");
  const acc = await conn.getAccountInfo(new PublicKey(pool_pubkey));
  if (!acc) return null;

  // TODO during implementation: replace with sdk-v2 fetchPrivatePoolAccount + decode.
  // For now, return a stub so the page can render with shape-correct data.
  return {
    pool_pubkey,
    creator: "<decode from acc.data>",
    ticket_price_lamports: "50000000",
    close_time: Math.floor(Date.now() / 1000) + 86400,
    total_tickets: 0,
    total_pot_lamports: "0",
    creator_fee_bps: 1500,
    state: "Open",
    winner: null,
    winning_ticket: null,
  };
}
```

**Note to implementer:** the stub above MUST be replaced with the real sdk-v2 decoding before this task is considered complete. Codama generates account fetchers — find the appropriate `fetchPrivatePoolAccount` (exact name TBD by codegen output) and use it. The plan can't predict the exact name; check `sdk-v2/src/generated/accounts/` and use whichever symbol Codama produced for `PrivatePool`. If the fetcher returns a typed object, the conversion to `PoolFetchedState` should be a simple field-mapping.

- [ ] **Step 2: Pool detail page**

```tsx
// src/app/r/[tenant]/pool/[pubkey]/page.tsx
import { getTenant } from "@/lib/raas/tenant";
import { fetchPoolState } from "@/lib/raas/pool-fetch";
import { notFound } from "next/navigation";
import { BrandedHeader } from "@/components/raas/BrandedHeader";
import { PoweredByTombolaFooter } from "@/components/raas/PoweredByTombolaFooter";
import { FeeBreakdownPanel } from "@/components/raas/FeeBreakdownPanel";
import { BrandedBuyButton } from "@/components/raas/BrandedBuyButton";

export const dynamic = "force-dynamic";

export default async function PoolDetailPage({
  params,
}: {
  params: Promise<{ tenant: string; pubkey: string }>;
}) {
  const { tenant: slug, pubkey } = await params;
  const tenant = await getTenant(slug);
  if (!tenant) notFound();
  const pool = await fetchPoolState(pubkey);
  if (!pool) notFound();

  const closeAt = new Date(pool.close_time * 1000);
  const now = Date.now();
  const remainingMs = closeAt.getTime() - now;

  return (
    <>
      <BrandedHeader tenant={tenant} />
      <main className="px-6 py-12 max-w-2xl mx-auto space-y-8">
        <section className="space-y-3">
          <h1 className="text-2xl font-bold">{tenant.display_name} Raffle</h1>
          <p className="font-mono text-xs opacity-50">{pubkey}</p>
        </section>

        <section className="rounded-md border border-white/10 p-4 bg-neutral-900 grid grid-cols-2 gap-3 text-sm">
          <div>
            <span className="opacity-60 block">Pot</span>
            <span className="text-lg font-semibold">
              {(Number(pool.total_pot_lamports) / 1e9).toFixed(3)} SOL
            </span>
          </div>
          <div>
            <span className="opacity-60 block">Tickets sold</span>
            <span className="text-lg font-semibold">{pool.total_tickets}</span>
          </div>
          <div className="col-span-2">
            <span className="opacity-60 block">Closes</span>
            <span className="text-lg font-semibold">
              {remainingMs > 0
                ? `in ${Math.floor(remainingMs / 1000 / 60)} min`
                : "closed"}
            </span>
          </div>
        </section>

        <FeeBreakdownPanel
          ticketPriceLamports={BigInt(pool.ticket_price_lamports)}
          creatorFeeBps={pool.creator_fee_bps}
          tenantDisplayName={tenant.display_name}
        />

        {pool.state === "Open" && remainingMs > 0 && (
          <BrandedBuyButton
            poolPubkey={pubkey}
            ticketPriceLamports={pool.ticket_price_lamports}
            tenantPrimaryColor={tenant.branding.primary_color}
          />
        )}

        {pool.winner && (
          <div className="rounded-md border border-yellow-500/30 bg-yellow-500/10 p-4">
            <p className="font-semibold">Winner: <span className="font-mono">{pool.winner.slice(0, 16)}…</span></p>
          </div>
        )}
      </main>
      <PoweredByTombolaFooter />
    </>
  );
}
```

- [ ] **Step 3: Branded buy button wrapper**

```tsx
// src/components/raas/BrandedBuyButton.tsx
"use client";

import { useState } from "react";
// Re-import the existing buy primitive UNEDITED.
import { BuyTicketPrivateButton } from "@/components/BuyTicketPrivateButton";

interface Props {
  poolPubkey: string;
  ticketPriceLamports: string;
  tenantPrimaryColor: string;
}

/**
 * Thin wrapper around the existing BuyTicketPrivateButton. Passes through
 * required props and applies tenant branding via inline style on the
 * outer container. The underlying button component is reused unchanged —
 * any visual deviation here is intentional and additive.
 */
export function BrandedBuyButton({ poolPubkey, ticketPriceLamports, tenantPrimaryColor }: Props) {
  const [quantity, setQuantity] = useState(1);

  return (
    <div className="space-y-3" style={{ accentColor: tenantPrimaryColor }}>
      <label className="block">
        <span className="text-sm opacity-80">Quantity</span>
        <input
          type="number"
          min={1}
          max={1000}
          value={quantity}
          onChange={(e) => setQuantity(Math.max(1, parseInt(e.target.value) || 1))}
          className="w-full rounded-md bg-neutral-900 border border-neutral-700 px-3 py-2"
        />
      </label>
      <BuyTicketPrivateButton
        poolPubkey={poolPubkey}
        quantity={quantity}
        ticketPriceLamports={BigInt(ticketPriceLamports)}
      />
    </div>
  );
}
```

**Note on the BuyTicketPrivateButton interface:** the exact prop names of the existing component may differ. The implementer must read `src/components/BuyTicketPrivateButton.tsx` and either (a) match its existing prop names exactly or (b) add a passthrough wrapper. Do NOT edit `BuyTicketPrivateButton.tsx`. If its current props don't accept a generic pool pubkey, the wrapper's job is to bridge the API gap.

- [ ] **Step 4: Commit**

```bash
git add src/app/r/[tenant]/pool/[pubkey]/page.tsx src/lib/raas/pool-fetch.ts src/components/raas/BrandedBuyButton.tsx
git commit -m "feat(raas): branded pool detail page + buy wrapper + on-chain pool fetch"
```

---

## Phase G — Auto-generated OG image

### Task 15: OG image route

**Files:**
- Create: `src/app/api/r/og/pool/[pubkey]/route.ts`

Uses `next/og` (Next 13+ App Router's built-in `ImageResponse`).

- [ ] **Step 1: Implement**

```ts
// src/app/api/r/og/pool/[pubkey]/route.ts
import { ImageResponse } from "next/og";
import { getPoolTenant } from "@/lib/raas/pool-attribution";
import { getTenant } from "@/lib/raas/tenant";
import { fetchPoolState } from "@/lib/raas/pool-fetch";

export const runtime = "nodejs";

export async function GET(
  _request: Request,
  { params }: { params: Promise<{ pubkey: string }> },
) {
  const { pubkey } = await params;

  const attribution = await getPoolTenant(pubkey);
  const tenant = attribution ? await getTenant(attribution.tenant_slug) : null;
  const pool = await fetchPoolState(pubkey);

  const title = tenant ? `${tenant.display_name} Raffle` : "Tombola Raffle";
  const subtitle = pool
    ? `${(Number(pool.total_pot_lamports) / 1e9).toFixed(2)} SOL pot · ${pool.total_tickets} tickets`
    : "Tap in";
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
        }}
      >
        <div
          style={{
            width: 80,
            height: 80,
            borderRadius: 16,
            background: primary,
            marginBottom: 24,
          }}
        />
        <div style={{ fontSize: 64, fontWeight: 700, color: primary }}>{title}</div>
        <div style={{ fontSize: 32, opacity: 0.7, marginTop: 12 }}>{subtitle}</div>
        <div style={{ fontSize: 18, opacity: 0.4, marginTop: 40 }}>
          Powered by Tombola
        </div>
      </div>
    ),
    { width: 1200, height: 630 },
  );
}
```

- [ ] **Step 2: Reference the OG in pool detail page metadata**

Add to `src/app/r/[tenant]/pool/[pubkey]/page.tsx`:

```tsx
import type { Metadata } from "next";

export async function generateMetadata({
  params,
}: {
  params: Promise<{ tenant: string; pubkey: string }>;
}): Promise<Metadata> {
  const { tenant: slug, pubkey } = await params;
  const tenant = await getTenant(slug);
  const title = tenant ? `${tenant.display_name} Raffle` : "Tombola Raffle";
  return {
    title,
    openGraph: {
      title,
      images: [`/api/r/og/pool/${pubkey}`],
    },
    twitter: {
      card: "summary_large_image",
      images: [`/api/r/og/pool/${pubkey}`],
    },
  };
}
```

- [ ] **Step 3: Smoke test**

```bash
npm run dev
# Visit http://localhost:3000/api/r/og/pool/anypubkey
# Expect a 1200×630 PNG response.
```

- [ ] **Step 4: Commit**

```bash
git add src/app/api/r/og/pool/[pubkey]/route.ts src/app/r/[tenant]/pool/[pubkey]/page.tsx
git commit -m "feat(raas): auto-generated OG image per pool + metadata wiring"
```

---

## Phase H — Hygiene + final acceptance

### Task 16: TypeScript build + lint

- [ ] **Step 1: Full TypeScript build**

```bash
npx tsc --noEmit 2>&1 | tail -10
```
Expected: clean. If the existing main branch has pre-existing type errors unrelated to RaaS, surface them — but do NOT fix them in this plan.

- [ ] **Step 2: ESLint**

```bash
npm run lint 2>&1 | tail -20
```
Expected: clean. Address any new RaaS-related warnings.

- [ ] **Step 3: All unit tests**

```bash
npm run test 2>&1 | tail -20
```
Expected: all tests pass — existing + new RaaS tests.

### Task 17: Frozen-source constraint check

- [ ] **Step 1: Confirm no v1 file modifications**

```bash
git diff --stat main..HEAD -- src/app/page.tsx src/app/layout.tsx src/components/ src/lib/ vendor/sdk/ 2>&1 | head
```
Expected: only `tsconfig.json` (additive paths) and `src/middleware.ts` (new) should show changes. Specifically `src/app/page.tsx`, `src/app/layout.tsx`, and any file under `src/components/`, `src/lib/`, `vendor/sdk/` must show ZERO modifications.

If any frozen file shows changes, revert that part and re-check.

- [ ] **Step 2: Commit acceptance log**

If everything passes, no commit is needed — the work is done. Just verify and report.

If anything was reverted in Step 1:
```bash
git status
git add -A
git commit -m "chore(raas): restore frozen v1 files (acceptance gate)"
```

### Task 18: Manual UAT (requires v2 deployed somewhere)

**Prerequisite:** v2 program deployed to devnet (Plan 1 Phase E) OR a local validator with `raffle_v2.so` loaded.

- [ ] **Step 1: Tenant onboarding**

Walk through `/r/onboard` end-to-end. Verify:
- Wallet connects
- Slug validation works (try a reserved slug — see error)
- Tenant created in KV (verify via Upstash console)
- Redirect to `/r/[slug]/admin`

- [ ] **Step 2: Pool creation**

From admin, click "Create raffle". Submit. Verify:
- On-chain tx confirms
- Pool attribution written to KV
- Redirect to `/r/[slug]/pool/[pubkey]`

- [ ] **Step 3: Buy flow**

Open `/r/[slug]/pool/[pubkey]` in an incognito window. Connect a different wallet (the "audience"). Verify:
- Fee breakdown displays correctly with on-chain values
- Buy 1 ticket — tx confirms
- Pool stats update on refresh

- [ ] **Step 4: Settlement (manual or via Tombola keeper)**

If using devnet with the existing keeper enabled: wait for close_time + commit/settle. If local: manually advance the clock + trigger settle via `cargo run` from Project Tombola.

Verify:
- Winner banner appears on the pool page
- Pot was paid out per on-chain math (winner share + creator share + 1% protocol fee)

- [ ] **Step 5: Document UAT result**

If all four steps pass: Plan 2 MVP is shipped. Update `tombola-frontend/SESSION_HANDOFF.md` or create one if absent:

```markdown
## RaaS Plan 2 — Frontend MVP (COMPLETE)

End-to-end demo verified on [devnet | local validator]:
- Onboarding: <video/screenshot ref>
- Create raffle: <on-chain sig>
- Audience buy: <on-chain sig>
- Settle + winner pay: <on-chain sig>

Plan 3 (frontend depth — Whitelisted mode, void codes, recurring, operator admin, full dashboard, share-asset polish) is next.
```

If anything fails: log the specific failure mode, surface to user, don't claim done.

---

## Out of scope (deferred to Plan 3)

- Whitelisted pool mode (codes, redeem, void)
- Recurring raffle scheduler + delegated hot key
- Operator admin surface (`/r/_ops`)
- Creator dashboard depth (audience, code manager, schedules, settings tabs)
- Friends invite flow
- Winner card OG image (only pool OG in MVP)
- Anti-abuse limits enforcement (KV values exist; limits not checked at create-pool endpoint in MVP)
- Branded notification titles (existing `WinnerBanner` re-used as-is — tenant branding via wrapping deferred)
- Discord webhook integrations
- Per-tenant feature flag overrides via operator
- Tenant deletion / soft-delete flow

## Risks specific to Plan 2

1. **Wallet adapter signer ↔ kit signer type mismatch.** The existing `BuyTicketPrivateButton` already solves this for the buy path. The `CreatePoolWizard` may need to mirror that solution. The `as any` shims in Task 12 are placeholders to be replaced by the canonical pattern.

2. **Pool fetch helper stub.** `src/lib/raas/pool-fetch.ts` currently returns stub data. Real implementation needs Codama's generated `fetchPrivatePoolAccount` (exact name in `sdk-v2/src/generated/`). Must be replaced before manual UAT.

3. **`accessMode: WhitelistMode + zero merkle root` semantic.** Plan 2 uses this as the "Public mode" representation. The v2 program accepts it — but no wallet can be whitelisted (the root is zeros and verify_proof will fail for any code). Therefore Public-mode pools cannot use `redeem_invite_code` at all. This is fine because Public pools don't gate entry. **Document this explicitly to the auditor in Plan 3 if questions arise.** Alternative: add a true `Public` variant to the on-chain AccessMode enum in v3 if it becomes a friction point.

4. **No middleware → KV lookup in MVP.** The middleware only attaches a header; the page layout does the actual KV check. This is two round-trips' worth of latency on every tenant page request. Acceptable for MVP; consider Upstash REST adapter in Plan 3 for Edge-side resolution.

5. **`force-dynamic` on every tenant page.** Tenant pages can't be statically generated because tenant content varies. Acceptable cost for MVP; consider partial prerendering / ISR in Plan 3.

---

**Estimated total Plan 2 build:** ~3-4 weeks single dev. Devnet pilot ready after Task 18.
