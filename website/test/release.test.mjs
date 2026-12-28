import assert from 'node:assert/strict'
import path from 'node:path'
import { after, afterEach, before, describe, it } from 'node:test'
import { fileURLToPath } from 'node:url'
import solid from '@solidjs/vite-plugin'
import { createServer } from 'vite'

import worker from '../worker/index.js'

const __dirname = path.dirname(fileURLToPath(import.meta.url))
const websiteRoot = path.resolve(__dirname, '..')

const VALID_STABLE_MANIFEST = {
  schema_version: 1,
  product: 'slowpage',
  channel: 'stable',
  version: '0.1.6',
  tag: 'v0.1.6',
  installation: 'manual-dmg',
  targets: {
    'aarch64-apple-darwin': {
      url: 'https://github.com/thinksmart-systems/slowpage/releases/download/v0.1.6/Slowpage-0.1.6.dmg',
      sha256: '4a041e732e90cf4da05feb31f8d615a19130a4c771109c5c7e1a272fb4cfa67d',
      size: 56573564,
      signed: true,
      notarized: true,
    },
  },
}

const VALID_BETA_MANIFEST = {
  schema_version: 1,
  product: 'slowpage',
  channel: 'beta',
  version: '0.1.6-beta.20261228.149',
  tag: 'beta',
  installation: 'manual-dmg',
  targets: {
    'aarch64-apple-darwin': {
      url: 'https://github.com/thinksmart-systems/slowpage/releases/download/beta/Slowpage-0.1.6-beta.20261228.149.dmg',
      sha256: 'e53452fde158691b2ff8f834b5a19a4c1b47b57f9117426283d5b80e6d94823b',
      size: 56573555,
      signed: true,
      notarized: true,
    },
  },
}

const VALID_GITHUB_API_RELEASE = {
  tag_name: 'v0.1.7',
  assets: [
    {
      name: 'Slowpage-0.1.7.dmg',
      size: 58000000,
      browser_download_url:
        'https://github.com/thinksmart-systems/slowpage/releases/download/v0.1.7/Slowpage-0.1.7.dmg',
    },
  ],
}

function createFakeCache(clock) {
  const entries = new Map()
  return {
    entries,
    async match(request) {
      const key = typeof request === 'string' ? request : request.url
      const entry = entries.get(key)
      if (!entry) return undefined
      if (entry.expiresAt <= clock.now) {
        entries.delete(key)
        return undefined
      }
      return new Response(entry.body, {
        status: entry.status,
        headers: new Headers(entry.headers),
      })
    },
    async put(request, response) {
      const key = typeof request === 'string' ? request : request.url
      const cacheControl = response.headers.get('cache-control') || ''
      const maxAgeMatch = /max-age=(\d+)/.exec(cacheControl)
      const ttlMs = maxAgeMatch ? Number(maxAgeMatch[1]) * 1000 : 0
      const body = await response.text()
      entries.set(key, {
        body,
        status: response.status,
        headers: [...response.headers.entries()],
        expiresAt: clock.now + ttlMs,
      })
    },
  }
}

describe('release.ts parsing and fallback', () => {
  let viteServer
  let releaseMod

  before(async () => {
    viteServer = await createServer({
      root: websiteRoot,
      configFile: false,
      plugins: [solid()],
      server: { middlewareMode: true, hmr: false, watch: null },
      optimizeDeps: { noDiscovery: true },
    })
    releaseMod = await viteServer.ssrLoadModule('/src/release.ts')
  })

  after(async () => {
    await viteServer?.close()
  })

  it('bakes v0.1.6 DMG fallback', () => {
    assert.deepEqual(releaseMod.FALLBACK_RELEASE, {
      label: 'v0.1.6',
      dmgUrl:
        'https://github.com/thinksmart-systems/slowpage/releases/download/v0.1.6/Slowpage-0.1.6.dmg',
      dmgSize: null,
    })
  })

  it('parses valid distribution.json manifest', () => {
    assert.deepEqual(releaseMod.parseDistributionManifest(VALID_STABLE_MANIFEST), {
      label: 'v0.1.6',
      dmgUrl:
        'https://github.com/thinksmart-systems/slowpage/releases/download/v0.1.6/Slowpage-0.1.6.dmg',
      dmgSize: 56573564,
    })
  })

  it('rejects invalid or unnotarized distribution.json manifests', () => {
    const badCases = [
      { ...VALID_STABLE_MANIFEST, schema_version: 2 },
      { ...VALID_STABLE_MANIFEST, product: 'other' },
      { ...VALID_STABLE_MANIFEST, targets: {} },
      {
        ...VALID_STABLE_MANIFEST,
        targets: {
          'aarch64-apple-darwin': {
            ...VALID_STABLE_MANIFEST.targets['aarch64-apple-darwin'],
            signed: false,
          },
        },
      },
      {
        ...VALID_STABLE_MANIFEST,
        targets: {
          'aarch64-apple-darwin': {
            ...VALID_STABLE_MANIFEST.targets['aarch64-apple-darwin'],
            notarized: false,
          },
        },
      },
      {
        ...VALID_STABLE_MANIFEST,
        targets: {
          'aarch64-apple-darwin': {
            ...VALID_STABLE_MANIFEST.targets['aarch64-apple-darwin'],
            url: 'https://evil.example/Slowpage-0.1.6.dmg',
          },
        },
      },
      {
        ...VALID_STABLE_MANIFEST,
        targets: {
          'aarch64-apple-darwin': {
            ...VALID_STABLE_MANIFEST.targets['aarch64-apple-darwin'],
            url: 'https://github.com/thinksmart-systems/slowpage/releases/download/v0.1.6/Slowpage-0.1.6.zip',
          },
        },
      },
      {
        ...VALID_STABLE_MANIFEST,
        targets: {
          'aarch64-apple-darwin': {
            ...VALID_STABLE_MANIFEST.targets['aarch64-apple-darwin'],
            size: 0,
          },
        },
      },
    ]

    for (const candidate of badCases) {
      assert.equal(releaseMod.parseDistributionManifest(candidate), null)
    }
  })

  it('parses GitHub Releases API fallback and rejects untrusted asset URLs', () => {
    assert.deepEqual(releaseMod.parseGitHubRelease(VALID_GITHUB_API_RELEASE), {
      label: 'v0.1.7',
      dmgUrl:
        'https://github.com/thinksmart-systems/slowpage/releases/download/v0.1.7/Slowpage-0.1.7.dmg',
      dmgSize: 58000000,
    })

    assert.deepEqual(
      releaseMod.parseGitHubRelease({
        tag_name: 'v0.1.7',
        assets: [
          {
            name: 'Slowpage-0.1.7.dmg',
            size: 58000000,
            browser_download_url: 'https://evil.example/Slowpage-0.1.7.dmg',
          },
        ],
      }),
      {
        label: 'v0.1.7',
        dmgUrl: null,
        dmgSize: null,
      },
    )
  })

  it('prefers /latest.json without hitting GitHub API when available', async () => {
    const seenUrls = []
    const result = await releaseMod.fetchLatestRelease(async (url) => {
      seenUrls.push(String(url))
      return new Response(JSON.stringify(VALID_STABLE_MANIFEST), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      })
    })

    assert.deepEqual(seenUrls, ['/latest.json'])
    assert.equal(result.label, 'v0.1.6')
    assert.equal(result.dmgSize, 56573564)
  })

  it('falls back to GitHub API when /latest.json is unavailable or invalid', async () => {
    const seenUrls = []
    const result = await releaseMod.fetchLatestRelease(async (url) => {
      const target = String(url)
      seenUrls.push(target)
      if (target === '/latest.json') {
        return new Response('Not Found', { status: 404 })
      }
      return new Response(JSON.stringify(VALID_GITHUB_API_RELEASE), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      })
    })

    assert.deepEqual(seenUrls, [
      '/latest.json',
      'https://api.github.com/repos/thinksmart-systems/slowpage/releases/latest',
    ])
    assert.equal(result.label, 'v0.1.7')
    assert.equal(
      result.dmgUrl,
      'https://github.com/thinksmart-systems/slowpage/releases/download/v0.1.7/Slowpage-0.1.7.dmg',
    )
  })

  it('returns null when both /latest.json and GitHub API fail', async () => {
    const result = await releaseMod.fetchLatestRelease(async () => {
      throw new Error('network down')
    })
    assert.equal(result, null)
  })
})

describe('worker/index.js release manifest proxy', () => {
  const originalFetch = globalThis.fetch
  const originalCachesDescriptor = Object.getOwnPropertyDescriptor(globalThis, 'caches')
  const env = {
    ASSETS: {
      async fetch() {
        throw new Error('ASSETS.fetch should not be called for release proxy routes')
      },
    },
  }

  afterEach(() => {
    globalThis.fetch = originalFetch
    if (originalCachesDescriptor) {
      Object.defineProperty(globalThis, 'caches', originalCachesDescriptor)
    } else {
      delete globalThis.caches
    }
  })

  function installEnv(clock, fetchHandler) {
    const cache = createFakeCache(clock)
    Object.defineProperty(globalThis, 'caches', {
      configurable: true,
      writable: true,
      value: { default: cache },
    })
    globalThis.fetch = fetchHandler
    return cache
  }

  function makeCtx() {
    const pending = []
    return {
      waitUntil(promise) {
        pending.push(promise)
      },
      async flush() {
        await Promise.all(pending)
      },
    }
  }

  it('caches /latest.json for 300s and /beta.json for 60s across GET and HEAD', async () => {
    const clock = { now: 1_000_000 }
    const upstreamCalls = []
    installEnv(clock, async (url) => {
      upstreamCalls.push(String(url))
      const payload = String(url).includes('/beta/') ? VALID_BETA_MANIFEST : VALID_STABLE_MANIFEST
      return new Response(JSON.stringify(payload), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      })
    })

    const ctx = makeCtx()
    const res1 = await worker.fetch(new Request('https://slowpage.app/latest.json'), env, ctx)
    await ctx.flush()
    assert.equal(res1.status, 200)
    assert.equal(res1.headers.get('x-cache'), 'MISS')
    assert.match(res1.headers.get('cache-control') || '', /max-age=300/)
    const body1 = await res1.json()
    assert.equal(body1.version, '0.1.6')

    // Second GET (even with cache-busting query string) hits edge cache.
    const res2 = await worker.fetch(
      new Request('https://slowpage.app/latest.json?bust=1'),
      env,
      ctx,
    )
    assert.equal(res2.status, 200)
    assert.equal(res2.headers.get('x-cache'), 'HIT')
    assert.equal((await res2.json()).version, '0.1.6')

    // HEAD on cached route returns empty body with matching Content-Length.
    const headHit = await worker.fetch(
      new Request('https://slowpage.app/latest.json', { method: 'HEAD' }),
      env,
      ctx,
    )
    assert.equal(headHit.status, 200)
    assert.equal(headHit.headers.get('x-cache'), 'HIT')
    assert.equal(await headHit.text(), '')
    assert.equal(
      Number(headHit.headers.get('content-length')),
      Buffer.byteLength(JSON.stringify(VALID_STABLE_MANIFEST)),
    )

    // HEAD on uncached /beta.json populates cache with 60s TTL and returns empty body.
    const betaHead = await worker.fetch(
      new Request('https://slowpage.app/beta.json', { method: 'HEAD' }),
      env,
      ctx,
    )
    await ctx.flush()
    assert.equal(betaHead.status, 200)
    assert.equal(betaHead.headers.get('x-cache'), 'MISS')
    assert.match(betaHead.headers.get('cache-control') || '', /max-age=60/)
    assert.equal(await betaHead.text(), '')

    const betaGet = await worker.fetch(new Request('https://slowpage.app/beta.json'), env, ctx)
    assert.equal(betaGet.status, 200)
    assert.equal(betaGet.headers.get('x-cache'), 'HIT')
    assert.equal((await betaGet.json()).channel, 'beta')

    assert.deepEqual(upstreamCalls, [
      'https://github.com/thinksmart-systems/slowpage/releases/latest/download/distribution.json',
      'https://github.com/thinksmart-systems/slowpage/releases/download/beta/distribution.json',
    ])
  })

  it('serves stale cached manifest on upstream 429, 5xx, malformed JSON, body-read error, or network errors', async () => {
    const clock = { now: 1_000_000 }
    let mode = 'ok'
    installEnv(clock, async () => {
      if (mode === 'ok') {
        return new Response(JSON.stringify(VALID_STABLE_MANIFEST), {
          status: 200,
          headers: { 'content-type': 'application/json' },
        })
      }
      if (mode === '429') return new Response('rate limited', { status: 429 })
      if (mode === '503') return new Response('unavailable', { status: 503 })
      if (mode === 'html') return new Response('<html>oops</html>', { status: 200 })
      if (mode === 'stream-error') {
        return new Response(
          new ReadableStream({
            start(controller) {
              controller.error(new Error('connection reset while reading body'))
            },
          }),
          { status: 200, headers: { 'content-type': 'application/json' } },
        )
      }
      throw new Error('upstream timeout')
    })

    const ctx = makeCtx()
    const seed = await worker.fetch(new Request('https://slowpage.app/latest.json'), env, ctx)
    await ctx.flush()
    assert.equal(seed.status, 200)

    // Expire fresh 300s entry while stale 86400s entry remains valid.
    clock.now += 301_000

    for (const nextMode of ['429', '503', 'html', 'stream-error', 'throw']) {
      mode = nextMode
      const res = await worker.fetch(new Request('https://slowpage.app/latest.json'), env, ctx)
      assert.equal(res.status, 200, `expected stale 200 for mode=${nextMode}`)
      assert.equal(res.headers.get('x-cache'), 'STALE')
      assert.equal((await res.json()).version, '0.1.6')

      const head = await worker.fetch(
        new Request('https://slowpage.app/latest.json', { method: 'HEAD' }),
        env,
        ctx,
      )
      assert.equal(head.status, 200)
      assert.equal(head.headers.get('x-cache'), 'STALE')
      assert.equal(await head.text(), '')
    }

    // 404 is not a transient 429/5xx failure and must not serve stale data.
    globalThis.fetch = async () => new Response('missing', { status: 404 })
    const notFound = await worker.fetch(new Request('https://slowpage.app/latest.json'), env, ctx)
    assert.equal(notFound.status, 404)
    assert.equal(notFound.headers.get('cache-control'), 'no-store')
  })

  it('returns uncached error when upstream fails without stale cache and rejects non-GET/HEAD', async () => {
    const clock = { now: 1_000_000 }
    installEnv(clock, async () => new Response('rate limited', { status: 429 }))

    const ctx = makeCtx()
    const errRes = await worker.fetch(new Request('https://slowpage.app/latest.json'), env, ctx)
    assert.equal(errRes.status, 429)
    assert.equal(errRes.headers.get('cache-control'), 'no-store')

    const postRes = await worker.fetch(
      new Request('https://slowpage.app/latest.json', { method: 'POST' }),
      env,
      ctx,
    )
    assert.equal(postRes.status, 405)
    assert.equal(postRes.headers.get('allow'), 'GET, HEAD')
  })
})
