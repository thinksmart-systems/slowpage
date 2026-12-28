# Slowpage Website (`slowpage.app`)

Official landing page and interactive typesetting / marginalia preview for **Slowpage**, deployed to Cloudflare Workers at `https://slowpage.app`.

## Design and implementation

The [brand and website guide](../docs/design/brand-and-website.md) connects the three-page mark, editorial covers and reading interactions to their native counterparts.

- UI SDK for Solid supplies single-select toggle groups for sample language, font size, trim and shelf view, plus the controlled note editor. Keep the @ui-sdk/core and @ui-sdk/solid versions in sync.
- Solid 2 and Vite 8 render the same components for both static documents and the interactive page. CSS lives under `src/styles/`. The only client entry is `index.html`.
- `scripts/prerender.mjs` inlines compiled CSS and renders the complete page in Chinese and English. The typography comparison loads its line breaker on demand. It uses the reader's vendored Knuth–Plass and hyphenation code.
- The two links `#typography` and `#marginalia` address one reader. Try dragging across text, opening a margin marker and switching books. Preview notes are held in memory for this page only.
- `src/release.ts` supplies the static release fallback and refreshes the download from `/latest.json` (with a GitHub Releases API fallback). The separate Beta link goes to the rolling prerelease.
- The Cloudflare Vite plugin builds the Worker and assets. See `worker/index.js` and `cloudflare.config.ts`.

## Local Development

Run commands from `website/`:

```bash
pnpm install
pnpm dev        # Start local Vite dev server
pnpm typecheck  # Run TypeScript check (tsc --noEmit)
pnpm build      # Typecheck + Vite build + bilingual prerender
pnpm preview    # Preview the built Cloudflare Worker + assets locally
```

## Single-URL i18n & Shared Conventions (Alan · M3 · Slowpage)

`slowpage.app` shares product-family conventions with `alanworks.app` (Alan) and `m3.thinksmart.systems` (M3):

- **Single-URL edge language negotiation & in-place switching**: `https://slowpage.app/` is the single canonical URL for both Chinese (`zh-CN`) and English (`en`).
  - `scripts/prerender.mjs` generates `assets/index.html` (`zh-CN`) and `assets/_i18n/en.html` (`en`) from the same Vite build output.
  - `cloudflare.config.ts` sets `assets.runWorkerFirst: ['/', '/en', '/en/', '/_i18n/*', '/latest.json', '/beta.json']`.
  - `worker/index.js` redirects `www.slowpage.app` -> `https://slowpage.app` (301), returns `404` for direct `/_i18n/*` requests, redirects legacy `/en` and `/en/` to `/` (302) with `Set-Cookie: sp_lang=en; Path=/; Max-Age=31536000; SameSite=Lax`, serves an ANSI banner to `curl` / `wget` / `httpie` on `/`, and negotiates browser locale on `/` (`sp_lang` cookie > `Accept-Language` q-value comparison of `en` vs `zh` > default `zh`) with `Vary: Accept-Language, Cookie, User-Agent`, `Content-Language`, and `Cache-Control: private, no-cache`.
  - In the browser, `src/i18n.ts` exposes a reactive `locale` signal and `setLocale()` so the Navbar button switches between Chinese and English in place without reloading, updating the `sp_lang` cookie, `<html lang>`, `document.title`, and PostHog `locale`.
- **Anonymous PostHog analytics**: `public/ph.js` and `src/analytics.ts` load PostHog lazily after `load` via `requestIdleCallback` with `disable_session_recording: true` and `person_profiles: 'identified_only'`. Shared event names across the family: `$pageview`, `download_click`, `github_click`, `scroll_75`.
- **Social cards**: `1200×630` Open Graph and Twitter summary cards at `public/og.png` (`zh-CN`) and `public/og-en.png` (`en`).
- **Family footer**: `src/sections/Footer.tsx` cross-links Alan and M3 alongside the privacy disclosure and MIT / Apache-2.0 credits.

## Cloudflare Deployment

### Automatic deploy on `main` (Cloudflare Workers Builds)

`slowpage-website` is connected directly to **Cloudflare Workers Builds** for `thinksmart-systems/slowpage` on `main` — no GitHub deployment secrets are required:

- **Root directory**: `/website`
- **Build command**: `pnpm run build`
- **Deploy command**: `pnpm exec cf deploy --prebuilt --mode production`
- **Watched paths (`path_includes`)**: `website/*`, `spikes/justify/vendor/*`
- **Build environment variables**: `PNPM_VERSION=12.21.0`, `CF_SEND_TELEMETRY=false`

[`.github/workflows/website.yml`](../.github/workflows/website.yml) runs `build` for verification on pull requests, pushes to `main` affecting `website/**`, `assets/icon/mark.svg`, `spikes/justify/vendor/**`, or the workflow file, and manual `workflow_dispatch`.

### Manual deploy

```bash
cd website
pnpm install --frozen-lockfile
pnpm build
pnpm exec cf deploy
```
