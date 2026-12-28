import { createSignal } from 'solid-js'

import { RELEASES_URL } from './i18n'

/** Human label for a release tag, e.g. `v0.1.1` → `v0.1.1`, `v0.1.1-beta.6` → `Beta 6`. */
export function releaseLabel(tag: string): string {
  const pre = /-(beta|rc)\.?(\d+)?$/i.exec(tag)
  if (!pre) return tag.startsWith('v') ? tag : `v${tag}`
  const kind = pre[1].toLowerCase()
  const name = kind === 'rc' ? 'RC' : kind[0].toUpperCase() + kind.slice(1)
  return pre[2] ? `${name} ${pre[2]}` : name
}

export type Release = {
  /** Short label such as `v0.1.1`. */
  label: string
  /** Direct link to the macOS disk image, when the latest release has one. */
  dmgUrl: string | null
  /** Disk image size in bytes. */
  dmgSize: number | null
}

type GitHubRelease = {
  tag_name?: unknown
  assets?: Array<{ name?: unknown; size?: unknown; browser_download_url?: unknown }>
}

type DistributionTarget = {
  url?: unknown
  size?: unknown
  signed?: unknown
  notarized?: unknown
}

type DistributionManifest = {
  schema_version?: unknown
  product?: unknown
  tag?: unknown
  version?: unknown
  targets?: Record<string, unknown>
}

export const LATEST_MANIFEST_URL = '/latest.json'
export const GITHUB_LATEST_API_URL =
  'https://api.github.com/repos/thinksmart-systems/slowpage/releases/latest'

const GITHUB_RELEASES_DOWNLOAD_PREFIX = '/thinksmart-systems/slowpage/releases/download/'

export function isValidSlowpageDmgUrl(value: unknown): value is string {
  if (typeof value !== 'string') return false
  let parsed: URL
  try {
    parsed = new URL(value)
  } catch {
    return false
  }
  return (
    parsed.protocol === 'https:' &&
    parsed.hostname === 'github.com' &&
    !parsed.username &&
    !parsed.password &&
    !parsed.search &&
    !parsed.hash &&
    parsed.pathname.startsWith(GITHUB_RELEASES_DOWNLOAD_PREFIX) &&
    parsed.pathname.endsWith('.dmg')
  )
}

function isPositiveFiniteNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value > 0
}

/** Parse and strictly validate a `distribution.json` manifest from `/latest.json`. */
export function parseDistributionManifest(data: unknown): Release | null {
  if (!data || typeof data !== 'object' || Array.isArray(data)) return null
  const manifest = data as DistributionManifest
  if (manifest.schema_version !== 1 || manifest.product !== 'slowpage') return null

  const rawTag =
    typeof manifest.tag === 'string' && manifest.tag.trim().length > 0
      ? manifest.tag.trim()
      : typeof manifest.version === 'string' && manifest.version.trim().length > 0
        ? manifest.version.trim()
        : null
  if (!rawTag) return null

  const targets = manifest.targets
  if (!targets || typeof targets !== 'object' || Array.isArray(targets)) return null
  const darwin = targets['aarch64-apple-darwin']
  if (!darwin || typeof darwin !== 'object' || Array.isArray(darwin)) return null
  const target = darwin as DistributionTarget

  if (target.signed !== true || target.notarized !== true) return null
  if (!isValidSlowpageDmgUrl(target.url)) return null
  if (!isPositiveFiniteNumber(target.size)) return null

  return {
    label: releaseLabel(rawTag),
    dmgUrl: target.url,
    dmgSize: target.size,
  }
}

/** Parse the GitHub Releases API response used as a fallback when `/latest.json` is unavailable. */
export function parseGitHubRelease(data: unknown): Release | null {
  if (!data || typeof data !== 'object' || Array.isArray(data)) return null
  const releaseData = data as GitHubRelease
  if (typeof releaseData.tag_name !== 'string' || releaseData.tag_name.trim().length === 0) {
    return null
  }
  const assets = Array.isArray(releaseData.assets) ? releaseData.assets : []
  const dmg = assets.find(
    (a) =>
      a &&
      typeof a === 'object' &&
      typeof a.name === 'string' &&
      a.name.endsWith('.dmg') &&
      isValidSlowpageDmgUrl(a.browser_download_url),
  )
  return {
    label: releaseLabel(releaseData.tag_name.trim()),
    dmgUrl: dmg && isValidSlowpageDmgUrl(dmg.browser_download_url) ? dmg.browser_download_url : null,
    dmgSize: dmg && isPositiveFiniteNumber(dmg.size) ? dmg.size : null,
  }
}

/** Fetch the latest release from `/latest.json`, falling back to the GitHub API if unavailable. */
export async function fetchLatestRelease(
  fetchImpl: typeof fetch = fetch,
): Promise<Release | null> {
  try {
    const res = await fetchImpl(LATEST_MANIFEST_URL, {
      headers: { accept: 'application/json' },
    })
    if (res.ok) {
      const parsed = parseDistributionManifest(await res.json())
      if (parsed) return parsed
    }
  } catch {
    // Fall back to GitHub API when `/latest.json` is unavailable (e.g. local dev without Worker).
  }

  try {
    const res = await fetchImpl(GITHUB_LATEST_API_URL, {
      headers: { accept: 'application/vnd.github+json' },
    })
    if (!res.ok) return null
    return parseGitHubRelease(await res.json())
  } catch {
    return null
  }
}

// Baked fallback matches the latest published stable release at build time, and
// scripts/prerender.mjs bakes the same values into the static HTML. The edge
// `/latest.json` proxy (with GitHub API fallback) replaces them once a newer release ships.
export const FALLBACK_RELEASE: Release = {
  label: 'v0.1.6',
  dmgUrl: 'https://github.com/thinksmart-systems/slowpage/releases/download/v0.1.6/Slowpage-0.1.6.dmg',
  dmgSize: null,
}

const [release, setRelease] = createSignal<Release>(FALLBACK_RELEASE)
let requested = false

/** The latest published release, refreshed once from `/latest.json` (falling back to GitHub). */
export function useRelease() {
  if (!requested && typeof window !== 'undefined') {
    requested = true
    void fetchLatestRelease().then((next) => {
      if (next) setRelease(next)
    })
  }
  return release
}

/** The latest release label, e.g. `v0.1.1`. */
export function useReleaseVersion() {
  const current = useRelease()
  return () => current().label
}

/** Link props for a download button: the disk image itself, or the releases page. */
export function useDownloadLink() {
  const current = useRelease()
  return {
    href: () => current().dmgUrl ?? RELEASES_URL,
    // A direct download stays on this page; the releases page opens a new tab.
    target: () => (current().dmgUrl ? undefined : '_blank'),
    size: () => {
      const bytes = current().dmgSize
      return bytes ? `DMG ${(bytes / 1_000_000).toFixed(1)} MB` : null
    },
  }
}
