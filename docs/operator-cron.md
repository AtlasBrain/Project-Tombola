# Devnet draw cron — operator setup

The repo ships a GitHub Actions workflow at
[`.github/workflows/draw.yml`](../.github/workflows/draw.yml) that runs
`yarn draw:devnet -- --once` every 5 minutes against the live devnet
deployment. Each run polls all four public pools and submits one
state-machine transition per pool (commit / settle / retry / reopen)
as conditions are met — see D-067 in
[`DESIGN_DECISIONS.md`](../DESIGN_DECISIONS.md) for the model.

This is the production keeper for devnet. Once the secrets below are
configured, pools auto-progress without human intervention.

## Why GitHub Actions cron (vs. an always-on VM)

- The smallest pool cadence is **7 days** (Weekly). The strictest internal
  deadline is `RETRY_TIMEOUT_SECS = 3600` (1 hour between commit and
  retry). Any cadence faster than ~30 min is overkill; 5 min is safe with
  hours of slack.
- $0/month on public repos; ≤1440 runner-min/month on private repos
  (well under the 2000-min free tier).
- Public audit trail of every progression in the Actions tab.
- Failure-isolated: if devnet RPC blips on one tick, the next tick (5 min
  later) tries again. No manual intervention.
- Stateless: the daemon (D-070) has no on-disk state to lose between runs.

For mainnet, use a Squads-signed daemon on a long-lived VM instead — the
operator key on mainnet should never sit in a CI runner secret.

## Required secrets

In the GitHub UI: **Settings → Secrets and variables → Actions → New
repository secret**.

### `RAFFLE_DEVNET_KEYPAIR` (required)

The operator keypair JSON. This pubkey must be the program's upgrade
authority (currently `EaALFp4ZsPrP23UoSwmHzMdTM1Yc7pVyS1FfrSUFpLBt`),
because it doubles as the treasury and signs every commit / settle /
retry / reopen tx.

```bash
# Print the keypair JSON to copy into the GH secret form
cat ~/.config/solana/id.json
```

Paste the entire output (a JSON array like `[123, 45, ...]`) as the
secret value. Do **not** wrap it in quotes; do not add a trailing
newline.

> **Safety note:** this keypair holds the operator wallet's devnet SOL
> *and* program upgrade authority. Anyone with the secret value can
> upgrade the program. For production, rotate to a multisig before
> deploying to mainnet (D-009).

### `RAFFLE_DEVNET_RPC_URL` (optional, recommended)

A dedicated devnet RPC endpoint (e.g., from Helius). If unset, the
daemon uses the public `https://api.devnet.solana.com`, which is rate-
limited and occasionally drops requests.

Helius URL format:

```
https://devnet.helius-rpc.com/?api-key=YOUR_API_KEY
```

QuickNode, Triton, and other providers also work — the daemon hits
standard JSON-RPC; no provider-specific APIs are used.

## Verify the setup

1. Add both secrets in the GitHub UI.
2. Go to **Actions → devnet-draw → Run workflow** (manual trigger). Pick
   `main` as the branch and click "Run workflow". This invokes the
   workflow immediately rather than waiting for the next 5-min cron
   tick.
3. Watch the run. Expected output (last lines):

   ```
   [draw] cluster=devnet rpc=... operator=EaALFp...
   [draw] Weekly r=2 state=Open close=2026-... tickets=0 → WAIT (...s to close)
   [draw] Biweekly r=1 state=Open close=2026-... tickets=0 → WAIT (...s to close)
   [draw] Triweekly r=1 state=Open close=2026-... tickets=0 → WAIT (...s to close)
   [draw] Monthly r=1 state=Open close=2026-... tickets=0 → WAIT (...s to close)
   Done in ~10s.
   ```

   "WAIT" on every pool is the steady-state output until a pool's
   `close_time` elapses or someone buys a ticket. Any other output (a
   "→ COMMIT", "→ SETTLE", etc.) indicates the keeper actually drove a
   transition — which is also normal, just less frequent.

4. Confirm scheduled runs: after merging this workflow to `main`, GitHub
   schedules the next cron tick. The first scheduled run lands within
   ~5–15 minutes of the merge.

## Disable / resume

- **Pause:** Actions → devnet-draw → … menu (top right) → "Disable workflow".
- **Resume:** same place, "Enable workflow".
- **One-off only:** keep the workflow disabled and use **Run workflow**
  manually whenever you want a sweep.

## Troubleshooting

| Symptom | Cause + fix |
| --- | --- |
| `RAFFLE_DEVNET_KEYPAIR secret is not set` | Add the secret per "Required secrets" above. |
| `Error: Couldn't read RAFFLE_KEYPAIR` mid-run | Secret value got mangled (quotes, newlines, partial paste). Re-paste the raw `cat ~/.config/solana/id.json` output. |
| `Custom program error: #6011 (RandomnessNotReady)` on a settle attempt | Slot drift between sim and landing. The daemon retries automatically next tick (5 min). If persistent for ≥1 hour past close_time, the daemon will fall through to RETRY and reset the round. No action needed. |
| `RpcError: 429 Too Many Requests` | Public devnet rate-limited the runner. Configure `RAFFLE_DEVNET_RPC_URL` with a Helius / QuickNode endpoint. |
| Runs queue but never start | GH Actions backlog under high load. They eventually run; if delayed >1h consistently, escalate to GH support or fall back to a VM-hosted daemon. |
| Pool stuck in `AwaitingVrf` for >1h | Daemon will detect this and call `retry_draw_public` to reset to `Open`. Expected behavior, not an error. |

## Cost / quota

- **Public repo:** GH Actions is unlimited and free. No quota concerns.
- **Private repo:** 2000 free minutes/month on the free tier. The cron
  schedule is 8640 runs/month at ~10s each = ~1440 minutes. Comfortable
  margin. If you exceed the free tier, GH bills $0.008/min for Linux
  runners.
- **Helius API quota:** the daemon does ~5–8 RPC calls per pool per tick
  × 4 pools × 8640 ticks = ~250k calls/month. Well within the Helius
  free tier (1M req/day).

## Future work

- **Telemetry** — emit a Prometheus metric per transition. Push to
  Grafana Cloud / Better Stack. Would let us alert on "no progression
  in 2h while a pool is past close_time".
- **Mainnet variant** — fork to a Squads-signed flow when the program
  rotates to multi-sig. Keypair never sits in a runner secret on
  mainnet.
- **Frontend trigger as fallback** — if a user visits the page and a
  transition is pending, submit it client-side. Free auxiliary keeper
  layer; complements (doesn't replace) this cron.
