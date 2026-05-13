# Raffle-as-a-Service (RaaS) — Design Spec

- **Date:** 2026-05-13
- **Author:** AtlasBrain (with Claude collaboration)
- **Status:** Draft, awaiting user review before implementation planning
- **Predecessor docs:** `PROTOCOL_SPEC.md`, `DESIGN_DECISIONS.md` (D-001..D-065), `THREAT_MODEL.md`, `tombola-frontend/PLAN.md`

---

## 1. Context

Tombola today is a single-tenant on-chain raffle product: one Anchor program, one frontend, one brand. The codebase is audit-ready (12/12 steps complete, ~70 integration tests + fuzz coverage). Step-state captured in `SESSION_HANDOFF.md`.

We are pivoting to **Raffle-as-a-Service (RaaS)**: white-label raffle infrastructure for third-party operators — streamers, influencers, crypto casinos, exchanges, trading apps — who bring their own audience and want branded raffles without building the on-chain infra themselves.

**v1 scope: paid-entry raffles** (Mode 1 — audience buys tickets). Earned-entry raffles (Mode 2 — casinos grant tickets as rewards) are a separate v2 spec.

## 2. Hard constraint

**Do not destroy or alter the code of the current Tombola platform.**

Interpretation:
- Existing Anchor program (v1) is untouched. RaaS uses a **new v2 program** deployed to a new program ID. v1 and v2 coexist on mainnet/devnet indefinitely.
- Existing `tombola-frontend/src/app/*` and `src/components/*` files are not edited.
- All RaaS code lives in **additive new folders**: `src/app/r/*`, `src/components/raas/*`, `src/lib/raas/*`, `src/app/api/r/*`.
- Two minor additive edits are accepted as unavoidable:
  - `src/middleware.ts` — add a new matcher branch for `/r/*` (existing matchers untouched, or file created if absent)
  - `tailwind.config.ts` — add new CSS-variable utilities (`bg-raas-primary`, etc.) under `theme.extend` (existing utilities untouched)
  - SDK regeneration produces `vendor/sdk-v2/` (sibling to existing `vendor/sdk/`); the existing v1 SDK is not touched.

## 3. Goals

1. Allow any wallet to onboard as a tenant in <5 minutes, configure branding, and run a raffle.
2. Surface fee transparency to buyers (creator fee + 1% protocol fee, on-chain authoritative).
3. Support two pool gating modes: **Public** (1 link, 1 sig per buy) and **Whitelisted** (N single-use codes, 1 redeem + 1 sig per buy).
4. Recurring raffles (daily / weekly / biweekly / monthly) auto-create pools without per-run tenant interaction.
5. Creator dashboard with revenue, raffle history, void unused invite codes, send codes to friends.
6. Operator (Tombola-side) admin for reactive moderation, audit log, kill-switch on delegated hot keys.
7. v1 monetization: 1% on-chain protocol fee only. No Stripe, no tiers.
8. Ship devnet pilot in ~9-10 weeks.

## 4. Non-goals (explicit deferrals)

- Subdomain or custom-domain routing (v1.5)
- Earned-entry / sponsored-pot mode for casinos (v2 spec)
- Stripe / paid subscriptions / tiered pricing
- USDC raffles or non-SOL currencies
- Mobile native app
- Email/SMS notifications (Discord webhooks + in-app only)
- Multi-currency UI display beyond USD/SOL
- Public pools (4 Tombola cadences) being exposed to RaaS tenants
- Multi-admin / RBAC for a single tenant (one owner wallet per tenant in v1)
- Localization beyond English
- White-label widget / iframe embed
- Migrating existing v1 Tombola pools to v2

## 5. Architecture overview

### 5.1 Physical layout

```
tombola-frontend/
├── src/
│   ├── app/
│   │   ├── (existing routes)                # UNTOUCHED
│   │   ├── r/                               # NEW — RaaS surface
│   │   │   ├── layout.tsx                   # Tenant-aware layout
│   │   │   ├── page.tsx                     # RaaS marketing landing (creator-facing)
│   │   │   ├── onboard/                     # Onboarding wizard
│   │   │   ├── [tenant]/
│   │   │   │   ├── layout.tsx               # Resolves tenant, hydrates theme
│   │   │   │   ├── page.tsx                 # Tenant public landing (buyer-facing)
│   │   │   │   ├── create/                  # Create raffle wizard
│   │   │   │   ├── pool/[pubkey]/           # Branded pool detail
│   │   │   │   ├── invite/[code]/           # Branded invite redeem
│   │   │   │   └── admin/                   # Creator dashboard
│   │   │   └── _ops/                        # Operator admin
│   │   └── api/r/                           # NEW — RaaS APIs
│   ├── components/
│   │   ├── (existing)                       # UNTOUCHED, may be re-imported
│   │   └── raas/                            # NEW — branded wrappers + new UI
│   ├── lib/
│   │   ├── (existing)                       # UNTOUCHED
│   │   └── raas/                            # NEW — tenant/theming/recurring/attribution
│   └── middleware.ts                        # additive matcher for /r/*
├── tailwind.config.ts                       # additive utilities under theme.extend
└── vendor/
    ├── sdk/                                 # UNTOUCHED (v1 program SDK)
    └── sdk-v2/                              # NEW (v2 program SDK)
```

### 5.2 Routing

Path-based for v1: `tombola.app/r/[tenant_slug]/...`. Subdomain (`acme.tombola.app`) deferred to v1.5.

Middleware (`src/middleware.ts`) matches `/r/*` and `/api/r/*` only. For everything else, passes through — existing Tombola product is unaffected. On match:
1. Extract `[tenant_slug]` from path
2. Fetch `raas:tenant:${slug}` from KV (edge-cached 30s SWR)
3. If missing or `status = 'suspended'` → 404 (do not redirect, do not leak existence)
4. Attach tenant context via `x-raas-tenant-slug` request header
5. Rewrite to internal route

### 5.3 Two coexisting programs

| Program | ID | Used by | Lifecycle |
|---|---|---|---|
| v1 (current Tombola) | `<existing>` | `tombola-frontend` existing routes, `vendor/sdk/` | Frozen. No deploys, no upgrades, no migrations. |
| v2 (RaaS) | `<new>` | `tombola-frontend/src/app/r/*` routes, `vendor/sdk-v2/` | Deployed fresh. All RaaS pools live here. |

Both indexed independently by RPC. Frontend imports SDK v1 for legacy routes, SDK v2 for RaaS routes. No collision.

## 6. Program v2 changes

### 6.1 Diff vs v1

| File | Change |
|---|---|
| `programs/raffle/src/constants.rs` | `MAX_CREATOR_FEE_BPS: 500 → 3000` (5% → 30%) |
| `programs/raffle/src/constants.rs` | `PROTOCOL_FEE_BPS: 50 → 100` (0.5% → 1%) |
| `programs/raffle/src/lib.rs` | Register `void_invite_code` instruction |
| `programs/raffle/src/instructions/void_invite_code.rs` | **New file** — single instruction |
| `programs/raffle/src/errors.rs` | Add `CodeAlreadyRedeemed`, `NotPoolCreator` if absent |
| `Anchor.toml` | New `declare_id!` for v2 |

No struct changes. `PrivatePool.creator_fee_bps` field already exists, only the upper bound is raised.

### 6.2 `void_invite_code` instruction

**Purpose:** Pool creator marks an unredeemed invite code as permanently unusable.

**Accounts:**
- `pool: Account<PrivatePool>` — mut, must have `pool.creator == signer`
- `creator: Signer`
- `redeemed_code: Account<RedeemedCode>` — PDA `[REDEEMED_CODE_SEED, pool, code_hash]`, **init** (PDA-creation atomicity guarantees single-use)
- `system_program`

**Args:** `code_hash: [u8; 32]`, `merkle_proof: Vec<[u8; 32]>`

**Logic:**
1. Assert `signer == pool.creator` → else `NotPoolCreator`
2. Assert pool is in `Active` state (not drawing/settled)
3. Verify `code_hash` is a leaf of `pool.invite_root` via `merkle_proof` → else `InvalidProof`
4. Init `RedeemedCode` PDA with `redeemed_by = Pubkey::default()` (sentinel for "voided")
5. Emit `InviteCodeVoided` event

**Result:** subsequent `redeem_invite_code` for that hash fails because PDA exists.

### 6.3 Audit scope

Delta: 1 new instruction (~80 lines Rust) + 2 constant value changes. Quote target $10-15k, 2-3 weeks. All v1 tests re-run unchanged. New tests:

- Happy: creator voids unredeemed code → subsequent redeem fails
- Negative: non-creator → `NotPoolCreator`
- Negative: already-redeemed code → fails on PDA init collision
- Negative: invalid Merkle proof → `InvalidProof`
- Negative: void after pool drawing/settled → state error
- Fuzz: 256 cases of random `creator_fee_bps ∈ [0, 3000]` settle correctly with new protocol fee

### 6.4 Deploy strategy

1. Generate new program keypair → declare_id
2. Build + deploy to devnet
3. Run full LiteSVM + integration suite against v2
4. SDK regen (`yarn codegen`) → output to `vendor/sdk-v2/` (new directory, sibling to v1)
5. Devnet pilot with 1-2 design partners using RaaS frontend pointed at v2
6. Audit (parallel to frontend build)
7. Mainnet deploy after audit + legal sign-off
8. v1 program continues running for existing Tombola pools indefinitely

## 7. Tenant layer

### 7.1 KV schema (Upstash, namespaced `raas:*`)

```ts
// Tenant record
key: `raas:tenant:${slug}`
value: {
  slug: string,                    // lowercase, [a-z0-9-]{3,32}
  display_name: string,
  status: 'active' | 'suspended',  // no 'pending' — auto-approve in v1
  owner_wallet: string,            // base58, authoritative identity
  treasury_wallet: string,         // creator-fee destination; default = owner_wallet
  contact_email: string,
  created_at: ISO8601,
  branding: {
    logo_url: string | null,
    primary_color: string,         // hex
    accent_color: string,
    font_pair: 'space-grotesk' | 'inter' | 'archivo' | 'jetbrains-mono',
    hero_headline: string,
    hero_tagline: string,
    faq_overrides: Record<string, string>,
  },
  features: {
    recurring_enabled: boolean,    // default true; operator can flip off per-tenant
    custom_share_assets: boolean,  // default false; reserved for future
    friends_invite: boolean,       // default true
  },
  limits: {
    max_active_pools: number,             // anti-abuse cap, default 50
    max_monthly_pot_lamports: number,     // anti-abuse cap, default 1_000_000_000_000 (1k SOL)
  },
  delegated_signer: {                     // for recurring raffles
    pubkey: string | null,
    created_at: ISO8601 | null,
    revoked_at: ISO8601 | null,
  } | null,
}

// Pool → tenant attribution
key: `raas:pool:${pool_pubkey}`
value: { tenant_slug: string, created_at: ISO8601, created_via: 'manual' | 'recurring' }

// Recurring schedule
key: `raas:schedule:${schedule_id}`
value: {
  schedule_id: string,             // ulid
  tenant_slug: string,
  cadence: 'daily' | 'weekly' | 'biweekly' | 'monthly',
  day_of_week: 0..6 | null,
  hour_utc: 0..23,
  template: {
    name_template: string,         // supports {tenant} {n}
    ticket_price_lamports: number,
    duration_seconds: number,
    creator_fee_bps: number,       // 0..3000
    gating_mode: 'public' | 'whitelisted',
    invite_count: number | null,
    auto_distribute_to_friends: boolean | null,
  },
  next_run_at: ISO8601,
  status: 'active' | 'paused',
  run_count: number,
}

// Indexes
key: `raas:tenant:${slug}:schedules`   value: string[]   // schedule_ids
key: `raas:tenant:${slug}:pools`       value: string[]   // pool_pubkeys (prepend on create)
key: `raas:owner:${wallet}`            value: string[]   // tenant slugs
key: `raas:slug:${slug}`               value: { reserved_by_wallet, reserved_at }

// Invite codes (per pool, encrypted)
key: `raas:pool:${pubkey}:codes`
value: {
  encrypted_payload: string,       // AES-GCM, key derived from owner_wallet signed nonce
  count: number,
  created_at: ISO8601,
}
// decrypted payload shape:
// Array<{ code_hash, raw_code, status: 'unredeemed' | 'redeemed' | 'voided' | 'assigned',
//         assigned_to_friend?: string, redeemed_by_wallet?: string, redeemed_at?: ISO8601 }>

// Per-month metrics rollup (for limit enforcement + reporting)
key: `raas:tenant:${slug}:metrics:${YYYYMM}`
value: {
  pot_volume_lamports: number,
  ticket_count: number,
  pool_count: number,
  unique_buyers: number,           // approximate, HLL-style
  protocol_fees_collected_lamports: number,
}

// Audit log (operator actions)
key: `raas:audit:${ulid}`
value: { actor_wallet, action, target_slug, before, after, ts, reason }

// Operator notification queue
key: `raas:ops:notifications`     value: Array<{ ulid, kind, summary, created_at, read_at? }>
```

### 7.2 Theming hydration

Server-rendered in `src/app/r/[tenant]/layout.tsx`:

```tsx
const tenant = await getTenantOrNotFound(params.tenant);
return (
  <>
    <style>{`
      :root {
        --raas-primary: ${tenant.branding.primary_color};
        --raas-accent: ${tenant.branding.accent_color};
      }
    `}</style>
    <TenantContext.Provider value={tenant}>{children}</TenantContext.Provider>
  </>
);
```

Tailwind config additive utilities: `bg-raas-primary`, `text-raas-accent`, `border-raas-primary`. Components in `raas/*` use these classes; they cascade off the inline CSS vars.

## 8. Pool gating modes

### 8.1 Public

**Creator:** wizard → "Who can enter?" → Public → fill params → sign `create_private_pool(invite_root = None, ...)` → shareable link.

**Buyer:** open link → branded pool page → connect wallet → click "Buy N tickets" → 1 sig (`buy_ticket_private`) → done. No redeem step.

**On-chain:** existing v2 instruction, `invite_root = None`.

### 8.2 Whitelisted

**Creator:** wizard → Whitelisted → invite count N → fill params → SDK generates N random codes client-side, computes Merkle root → 1 sig (`create_private_pool(invite_root = Some(root))`) → codes stored encrypted in KV.

**Code distribution:** copy link per code, bulk CSV download, send to friends from existing friends graph (assigns code to friend in KV — off-chain hint, sends notification).

**Buyer (invitee):** opens invite link → branded "You're invited" page → connect wallet → 1 sig (`redeem_invite_code`) → locks code to wallet via `RedeemedCode` PDA → redirected to pool buy → 1 sig per `buy_ticket_private`. Unlimited buys after redeem.

**Voiding:** creator dashboard "Void" button for unredeemed codes → server returns unsigned `void_invite_code` instruction → creator signs → on-chain PDA created with sentinel `redeemed_by = Pubkey::default()` → KV status flipped. Invite link still resolves but page shows "This invite has been revoked."

### 8.3 Mode picker UX

Side-by-side cards in wizard. Plain language. No mention of Merkle, PDAs, roots.

```
┌─ Public ──────────────────┐  ┌─ Whitelisted ─────────────────┐
│ 1 shareable link          │  │ N single-use invite codes     │
│ Anyone can buy            │  │ Only invitees can buy         │
│ 1 sig per buy             │  │ 1 redeem tx, then 1 sig/buy   │
│ Best for: public hype     │  │ Best for: gated communities   │
└───────────────────────────┘  └───────────────────────────────┘
```

### 8.4 Fee transparency (mandatory, buyer-facing)

Every buy surface displays above the buy button, in equal visual weight to ticket price:

```
Ticket:        0.050 SOL
Creator fee:    12.0%   (0.0060 SOL → MrBeast)
Protocol fee:    1.0%   (0.0005 SOL → Tombola)
Net to pot:     87.0%   (0.0435 SOL)
```

Values read from on-chain `pool.creator_fee_bps` and `PROTOCOL_FEE_BPS` constant. Never from KV.

Component: `<FeeBreakdownPanel pool={pool} />` in `src/components/raas/`.

## 9. Creator features

### 9.1 Onboarding wizard (`/r/onboard`)

Six steps. Crypto-native skip path collapses to single form.

1. Connect wallet (Wallet Standard auto-discovery)
2. Brand identity: display name, slug (auto-suggested, live-checked), contact email, logo upload (Vercel Blob, 1MB max)
3. Brand styling: primary + accent color, font pair (4 curated options), live preview panel
4. Default pool params: USD/SOL toggle, suggested presets (Small/Medium/Big), creator fee slider with live earnings calculator, default duration dropdown
5. Review + ToS accept (jurisdiction acknowledgement, sweepstakes-vs-gambling disclaimer); IP geo-gate against restricted-jurisdiction list (TBD by legal — placeholder list in env var)
6. Auto-approve → `status = 'active'` → land on `/r/[slug]/admin`

Stores tenant in KV. No on-chain action.

### 9.2 Recurring raffles

UX: creator dashboard → Schedules tab → New schedule. Form: cadence, day/time (timezone picker), pool template with `{tenant}` and `{n}` variables.

Execution: Vercel cron every 5min hits `POST /api/r/cron/schedules`. Server queries due schedules, constructs pool-creation instruction, signs with **delegated hot key** (Section 9.3), submits, writes attribution + index updates, increments `run_count`, advances `next_run_at`. Idempotent on `schedule_id + run_count`.

Tolerance: ±5min drift acceptable. Failure: retry next tick, log to `raas:ops:notifications`.

### 9.3 Delegated hot key (recurring delegation)

**Decision:** Option 3 — tenant-owned hot key, stored encrypted in KV, narrow on-chain permissions enforced off-chain.

**Flow:**
1. First time tenant enables recurring: in-browser generates ed25519 keypair
2. Tenant signs a wrap message authorizing the hot key
3. Encrypted private key + wrap signature stored in `raas:tenant:${slug}.delegated_signer`
4. Cron handler decrypts hot key, signs `create_private_pool` on behalf of tenant
5. On-chain `creator` field set to **hot key pubkey**, not tenant wallet (v2 protocol does not include a delegate-signer field on `create_private_pool`; `creator_fee` therefore lands at the hot key, not at the tenant `treasury_wallet`)

**Mitigation for hot-key-as-creator:** sweeper job runs after every pool settles via the existing keeper. Sweeper enqueues an in-app notification + Discord webhook to the tenant: "Sweep N SOL from delegated key to treasury." On next dashboard visit (or webhook click-through), tenant signs a single SOL transfer from hot key → `treasury_wallet`. Alternatively, the tenant admin has a "Sweep delegated key" button always visible if the hot key balance > dust threshold. The hot key itself is never the canonical treasury — it is a transient signer.

**Compromise risk:** if hot key leaks, attacker can create raffles in tenant's name. Mitigations:
- Per-key rate limit: max 1 pool creation per `cadence_seconds` per schedule, enforced off-chain
- Operator kill-switch: `/r/_ops/tenants/[slug]/revoke-delegation` writes `revoked_at` → cron refuses to use key
- Tenant self-revoke in admin
- ToS discloses hot-key risk explicitly

**Open enhancement (future program rev, not v2):** add optional delegate signer to `create_private_pool` so `creator` can be tenant wallet while signer is hot key. Requires on-chain change beyond v2 scope — defer to v3 if needed, or remain at sweeper model indefinitely.

### 9.4 Creator dashboard (`/r/[tenant]/admin`)

Tabs:
1. **Overview** — KPI cards: total volume, raffles count, unique entrants, creator fees earned, next scheduled raffle
2. **Raffles** — pool list with filters (active/drawing/settled), inline expand for code manager
3. **Schedules** — recurring schedules CRUD
4. **Codes** — global view across pools, bulk void
5. **Audience** — buyers list, top buyers leaderboard
6. **Settings** — branding (re-run wizard), delegated key management, friends, danger zone (delete tenant)

Per-pool detail (`/r/[tenant]/admin/pool/[pubkey]`): state, stats, code table, manual actions (cancel empty pool, settle-now if eligible).

### 9.5 Friends invite

Reuses existing friends graph in KV. New component `FriendsInviteSender` wraps existing `FriendPicker` (re-imported, not edited). On send: codes assigned in KV, in-app notification + Discord webhook to friend's profile. Funnel view in dashboard (sent → redeemed).

## 10. Operator features

### 10.1 Surface

`/r/_ops/*` — gated by `RAAS_OPERATOR_WALLETS` env (separate from existing `ADMIN_WALLETS`). Slug validation forbids `_*` to prevent collision.

Routes:
- `/r/_ops` — global KPIs
- `/r/_ops/tenants` — tenant list with filters
- `/r/_ops/tenants/[slug]` — single tenant + actions
- `/r/_ops/pools` — cross-tenant pool view
- `/r/_ops/revenue` — protocol fees + per-tenant volume
- `/r/_ops/compliance` — flagged tenants, suspicious patterns
- `/r/_ops/audit-log` — operator action trail

### 10.2 Lifecycle (auto-approve model)

- New signup → auto `status = 'active'` → tenant can create pools immediately
- Operator receives in-app notification + optional Slack webhook
- Reactive moderation: operator can suspend, revoke delegation, force-revoke hot key, manual flag for review
- Audit log captures every operator action

### 10.3 Actions per tenant

- Suspend / reactivate
- Revoke delegated hot key (kill switch)
- Override feature flags (per-tenant `features.*`)
- Override limits (per-tenant `limits.*`)
- Impersonate (read-only)
- Manual flag with reason → surfaces in compliance queue

### 10.4 Hard anti-abuse limits (v1 defaults)

| Limit | Default | Override |
|---|---|---|
| Active pools per tenant | 50 | per-tenant |
| Monthly pot volume | 1,000 SOL | per-tenant |
| Whitelist codes per pool | 1,000 | per-tenant |
| Schedules per tenant | 10 | per-tenant |

Enforced at `POST /api/r/[tenant]/...` endpoints. Exceeded → 429 with explanation. Not paywall — anti-abuse.

### 10.5 Revenue reporting

Sources (v1):
1. On-chain 1% protocol fees from v2 program (only revenue source)

Reporting in `/r/_ops/revenue`:
- Time series: protocol fees (lamports → USD via daily-close SOL price), per-tenant breakdown, lifetime contribution
- Reconciliation job: settle-event scan vs Tombola treasury balance delta, alert on drift

### 10.6 Compliance dashboard

Lightweight. Surfaces:
- Inactive tenants (signal for cleanup)
- Outlier pot sizes (potential wash)
- Buyers clustering on young wallets (potential sybil)
- Geo mismatches (signup IP vs declared jurisdiction)
- Manual flags

No auto-actions in v1 — operator decides.

### 10.7 Notifications

- Slack webhook (`OPERATOR_SLACK_WEBHOOK` env): signups, settle events > $10k, flag triggers
- In-app banner: counts of unread notifications, suspended tenants
- (No email in v1)

## 11. Buyer experience

### 11.1 Branded landing per tenant (`/r/[tenant]`)

- Tenant logo + display name + headline + tagline
- Active raffles grid
- Past winners (last 10)
- "Powered by Tombola" footer (always-on in v1)

### 11.2 Branded pool detail

- Tenant brand, pool name, prize, pot live, countdown, ticket count
- FeeBreakdownPanel (Section 8.4)
- Buy or Redeem widget per mode
- Recent buyers feed (anonymized)
- Win-probability widget
- Post-draw: winner banner, claim CTA if connected wallet won
- Share buttons with auto-generated OG image

### 11.3 Branded invite redeem (`/r/[tenant]/invite/[code]`)

- "You're invited to [pool name]"
- Plain explainer: redeem is free except ~0.00008 SOL network fee
- Connect → Redeem → redirect to pool buy
- Already-claimed state: "This invite has already been claimed" (no fallback to public unless explicitly enabled per pool)

### 11.4 Winner experience

Keeper detects settle event → notification pipeline:
- In-app toast on next visit
- Branded `WinnerBanner` with tenant name
- Discord webhook to tenant's configured channel
- (Email/SMS deferred)

Claim page: sign attestation → on-chain redeem → SOL to winner wallet. 30-day claim window per existing protocol.

### 11.5 Share assets

**OG image per pool** (`/api/r/og/pool/[pubkey]`): `@vercel/og` server-rendered. Layout: tenant logo + brand bg + pool name + prize + countdown + short URL. Edge-cached 5min SWR. Referenced as `og:image` and `twitter:image`.

**Winner card** (`/api/r/og/winner/[pubkey]`): rendered post-settle. Tenant admin "Share winner announcement" button opens platform intent URLs.

## 12. Build sequencing

| Workstream | Weeks | Parallel? |
|---|---|---|
| Program v2 (constants + void_invite_code) | 1.5 | — |
| Audit | 2-3 | yes (with frontend) |
| Tenant layer + middleware + theming | 2 | — |
| Onboarding wizard + create flow + pool modes | 2 | — |
| Creator dashboard + recurring + delegation + friends invite + void | 2.5 | — |
| Operator admin + audit log + revenue + limits | 1 | — |
| OG share assets + winner cards + Discord webhooks | 0.5 | — |
| Polish + integration tests + devnet pilot | 1.5 | — |
| Legal (jurisdictional wrapper) | 4-6 | yes (parallel external) |

**Total build:** ~9-10 weeks single dev. Devnet pilot week 9-10. Mainnet pending legal sign-off (week 12-14 realistic).

## 13. Risks

### Existential
- **Legal classification** (sweepstakes vs raffle vs gambling). Devnet pilot can proceed; mainnet cannot launch without resolution. Three known paths: AMOE wrapper (US), Curaçao/Anjouan license, geo-block restricted jurisdictions.

### Operational
- **Delegated hot key compromise** — bounded blast radius (gas + reputation), revocable, rate-limited, ToS-disclosed
- **Tenant fraud / rigged pools** — Switchboard randomness mitigates rigging; reputational damage to Tombola remains
- **Invite code leakage from KV** — encrypted-at-rest with tenant-wallet-derived key, rate-limited decrypt, audit-logged

### Technical
- **Switchboard availability** — inherited from v1, existing retry instruction mitigates
- **KV outage** — middleware falls back to 503; tolerable
- **Vercel cron drift** — recurring scheduler idempotent on `schedule_id + run_count`
- **Two coexisting programs** — operational overhead, accepted for clean separation

## 14. Open questions (deferred)

1. **Legal jurisdiction stance** — deferred per user, "I'll check later." Spec assumes resolved before mainnet.
2. **Restricted jurisdiction list** — placeholder env var until legal lands.
3. **Tenant deletion** — soft-delete (set status to `'deleted'`, retain KV records for audit) or hard-delete? Default to soft for v1; revisit.
4. **Migration of existing v1 Tombola pools to v2** — out of scope for now. Revisit only if business reason emerges.
5. **Mode 2 (earned-entry for casinos/exchanges)** — separate spec post-v1 validation.

## 15. Decisions captured (for DESIGN_DECISIONS.md follow-up)

| # | Decision | Rejected alternative | Why |
|---|---|---|---|
| D-RaaS-01 | Two coexisting programs (v1 frozen, v2 new ID) | Upgrade v1 in place | Preserves audit, satisfies "don't alter platform" constraint, isolates risk |
| D-RaaS-02 | Path routing `/r/[tenant]` for v1 | Subdomain `acme.tombola.app` | Faster ship; subdomain deferred to v1.5 |
| D-RaaS-03 | Creator fee cap raised 5% → 30% on-chain | Stay at 5% with off-chain top-up | Top-up requires Stripe-style infra; on-chain is simpler and cleaner UX |
| D-RaaS-04 | Protocol fee raised 0.5% → 1% on-chain | Stay at 0.5% with Stripe sub | Eliminates billing infra entirely; aligned incentives; crypto-native |
| D-RaaS-05 | No Stripe / no tiers in v1 | Free/Starter $49/Pro $199 with Stripe | Premature; live on protocol fees, revisit if cold-start economics demand |
| D-RaaS-06 | Drop "one ticket per code" mode from RaaS surface | Keep all three modes | Confusing UX; Public + Whitelisted is sufficient |
| D-RaaS-07 | Whitelist redemption = unlimited buys | Limited buys per code | Matches existing on-chain behavior, no new on-chain code |
| D-RaaS-08 | Auto-approve new tenants | Manual approval queue | Faster GTM; reactive moderation + audit log is sufficient |
| D-RaaS-09 | Delegated hot key for recurring (Option 3) | Pre-signed nonces / on-chain delegate signer | No program change, revocable, acceptable risk for v1 |
| D-RaaS-10 | "Powered by Tombola" footer always-on in v1 | Remove for paid tenants | No paid tier yet |
| D-RaaS-11 | Path-routing middleware edits `src/middleware.ts` additively | Separate app / no middleware edits | Only practical way to do tenant resolution in Next.js |
| D-RaaS-12 | `tailwind.config.ts` gets additive new utilities | Separate Tailwind config | Avoids dual-pass build complexity |
| D-RaaS-13 | Fee display reads on-chain values, never KV | Cache fee values in KV | Buyer trust requires on-chain source of truth |
| D-RaaS-14 | Invite codes encrypted at rest in KV, never on-chain | Codes on-chain | Storage cost; on-chain Merkle root is sufficient for verification |

## 16. Out of scope / explicit non-goals

See Section 4. Restated for emphasis:
- No Stripe / billing / tiers in v1
- No subdomain / custom domain in v1
- No earned-entry / casino mode in v1
- No on-chain tenant attribution (off-chain KV only)
- No protocol changes beyond the three listed
- No edits to existing `tombola-frontend` source files beyond `middleware.ts` and `tailwind.config.ts` additive edits
- No migration of v1 Tombola pools

---

**End of spec.**
