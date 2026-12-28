const P = '\x1b[38;2;255;77;0m'
const B = '\x1b[1m'
const D = '\x1b[2m'
const X = '\x1b[0m'

const BANNER = `
  ${B}${P}SLOWPAGE${X}  —  从上次那句接着读。 · Pick up where you left off.
  EPUB & PDF reader for macOS

  ${B}FEATURES${X}
    Paper-first      Opaque #FFFFFF reading sheet, warm serif proportions
    Margin notes       Line-anchored notes & in-process @alan reading companion
    Local library    Apple Books, Calibre, and local EPUB / PDF folders
    Typesetting      Paragraph-at-once (Knuth–Plass) justification, CJK kinsoku

  ${B}INSTALL / DOWNLOAD${X}
    Stable release   https://github.com/thinksmart-systems/slowpage/releases/latest
    Beta release     https://github.com/thinksmart-systems/slowpage/releases/tag/beta
    Source           git clone https://github.com/thinksmart-systems/slowpage.git

  ${D}https://slowpage.app · MIT OR Apache-2.0 · Powered by Alan (https://alanworks.app)${X}
`

const EN_COOKIE = 'sp_lang=en; Path=/; Max-Age=31536000; SameSite=Lax'
const ROOT_VARY = 'Accept-Language, Cookie, User-Agent'

const RELEASE_ROUTES = {
  '/latest.json': {
    upstream:
      'https://github.com/thinksmart-systems/slowpage/releases/latest/download/distribution.json',
    ttl: 300,
  },
  '/beta.json': {
    upstream:
      'https://github.com/thinksmart-systems/slowpage/releases/download/beta/distribution.json',
    ttl: 60,
  },
}

const STALE_TTL_SECONDS = 86400
const STALE_RESPONSE_TTL_SECONDS = 60

function getEdgeCache() {
  return typeof caches !== 'undefined' && caches && caches.default ? caches.default : null
}

async function safeCacheMatch(cache, key) {
  if (!cache) return undefined
  try {
    return await cache.match(key)
  } catch {
    return undefined
  }
}

async function handleReleaseManifest(request, url, route, ctx) {
  if (request.method !== 'GET' && request.method !== 'HEAD') {
    return new Response('Method Not Allowed\n', {
      status: 405,
      headers: {
        allow: 'GET, HEAD',
        'content-type': 'text/plain; charset=utf-8',
        'cache-control': 'no-store',
      },
    })
  }

  const isHead = request.method === 'HEAD'
  const cache = getEdgeCache()
  const freshKey = new Request(`${url.origin}${url.pathname}`, { method: 'GET' })
  const staleKey = new Request(`${url.origin}${url.pathname}?__stale=1`, { method: 'GET' })

  const cached = await safeCacheMatch(cache, freshKey)
  if (cached) {
    const headers = new Headers(cached.headers)
    headers.set('x-cache', 'HIT')
    if (isHead) {
      await cached.body?.cancel?.().catch(() => {})
      return new Response(null, { status: cached.status, headers })
    }
    return new Response(cached.body, { status: cached.status, headers })
  }

  let upstreamRes = null
  let upstreamBody = null
  let networkFailed = false
  try {
    upstreamRes = await fetch(route.upstream, {
      method: 'GET',
      redirect: 'follow',
      headers: {
        accept: 'application/json',
        'user-agent': 'slowpage-website-worker',
      },
    })
    if (upstreamRes.ok) {
      upstreamBody = await upstreamRes.text()
    } else {
      await upstreamRes.body?.cancel?.().catch(() => {})
    }
  } catch {
    networkFailed = true
    await upstreamRes?.body?.cancel?.().catch(() => {})
    upstreamRes = null
  }

  if (upstreamRes && upstreamRes.ok && upstreamBody !== null) {
    let parsed = null
    try {
      parsed = JSON.parse(upstreamBody)
    } catch {
      parsed = null
    }
    if (
      parsed &&
      typeof parsed === 'object' &&
      !Array.isArray(parsed) &&
      typeof parsed.schema_version === 'number' &&
      parsed.product === 'slowpage' &&
      parsed.targets &&
      typeof parsed.targets === 'object' &&
      !Array.isArray(parsed.targets)
    ) {
      const byteLength = String(new TextEncoder().encode(upstreamBody).byteLength)
      const baseHeaders = {
        'content-type': 'application/json; charset=utf-8',
        'content-length': byteLength,
        'access-control-allow-origin': '*',
        'x-content-type-options': 'nosniff',
      }
      const freshHeaders = new Headers({
        ...baseHeaders,
        'cache-control': `public, max-age=${route.ttl}, stale-if-error=${STALE_TTL_SECONDS}`,
      })
      const staleHeaders = new Headers({
        ...baseHeaders,
        'cache-control': `public, max-age=${STALE_TTL_SECONDS}`,
      })
      if (cache) {
        const store = Promise.all([
          cache.put(freshKey, new Response(upstreamBody, { status: 200, headers: freshHeaders })),
          cache.put(staleKey, new Response(upstreamBody, { status: 200, headers: staleHeaders })),
        ]).catch(() => {})
        if (ctx && typeof ctx.waitUntil === 'function') {
          ctx.waitUntil(store)
        } else {
          await store
        }
      }
      const responseHeaders = new Headers(freshHeaders)
      responseHeaders.set('x-cache', 'MISS')
      return new Response(isHead ? null : upstreamBody, { status: 200, headers: responseHeaders })
    }
    upstreamRes = null
  }

  const status = upstreamRes ? upstreamRes.status : 502
  const shouldFallback = networkFailed || !upstreamRes || status === 429 || status >= 500
  if (shouldFallback) {
    const stale = await safeCacheMatch(cache, staleKey)
    if (stale) {
      const headers = new Headers(stale.headers)
      headers.set('cache-control', `public, max-age=${STALE_RESPONSE_TTL_SECONDS}`)
      headers.set('x-cache', 'STALE')
      if (isHead) {
        await stale.body?.cancel?.().catch(() => {})
        return new Response(null, { status: 200, headers })
      }
      return new Response(stale.body, { status: 200, headers })
    }
  }

  const errorBody = JSON.stringify({ error: 'upstream_unavailable', status })
  return new Response(isHead ? null : errorBody, {
    status,
    headers: {
      'content-type': 'application/json; charset=utf-8',
      'content-length': String(new TextEncoder().encode(errorBody).byteLength),
      'cache-control': 'no-store',
      'access-control-allow-origin': '*',
      'x-content-type-options': 'nosniff',
    },
  })
}

function parseCookieLang(cookieHeader) {
  if (!cookieHeader) return null
  for (const part of cookieHeader.split(';')) {
    const eq = part.indexOf('=')
    if (eq === -1) continue
    if (part.slice(0, eq).trim() !== 'sp_lang') continue
    const val = part.slice(eq + 1).trim()
    if (val === 'en' || val === 'zh') return val
  }
  return null
}

function parseAcceptLanguage(header) {
  if (!header) return 'zh'
  let bestEn = 0
  let bestZh = 0
  let firstEnIdx = Infinity
  let firstZhIdx = Infinity
  const parts = header.split(',')
  for (let i = 0; i < parts.length; i++) {
    const segments = parts[i].trim().split(';')
    const tag = (segments[0] || '').trim().toLowerCase()
    if (!tag) continue
    let q = 1
    for (let j = 1; j < segments.length; j++) {
      const param = segments[j].trim().toLowerCase()
      if (param.startsWith('q=')) {
        const parsed = Number.parseFloat(param.slice(2))
        if (!Number.isNaN(parsed)) q = parsed
      }
    }
    if (q <= 0) continue
    if (tag === 'en' || tag.startsWith('en-')) {
      if (q > bestEn) {
        bestEn = q
        firstEnIdx = i
      }
    } else if (tag === 'zh' || tag.startsWith('zh-')) {
      if (q > bestZh) {
        bestZh = q
        firstZhIdx = i
      }
    }
  }
  if (bestEn > bestZh) return 'en'
  if (bestZh > bestEn) return 'zh'
  if (bestEn > 0 && bestEn === bestZh) return firstEnIdx < firstZhIdx ? 'en' : 'zh'
  return 'zh'
}

function negotiateLocale(request) {
  return (
    parseCookieLang(request.headers.get('cookie')) ??
    parseAcceptLanguage(request.headers.get('accept-language'))
  )
}

export default {
  async fetch(request, env, ctx) {
    const ua = (request.headers.get('user-agent') || '').toLowerCase()
    const url = new URL(request.url)

    if (url.hostname === 'www.slowpage.app') {
      return Response.redirect(`https://slowpage.app${url.pathname}${url.search}`, 301)
    }

    const releaseRoute = RELEASE_ROUTES[url.pathname]
    if (releaseRoute) {
      return handleReleaseManifest(request, url, releaseRoute, ctx)
    }

    if (url.pathname === '/_i18n' || url.pathname.startsWith('/_i18n/')) {
      return new Response('Not Found\n', {
        status: 404,
        headers: {
          'content-type': 'text/plain; charset=utf-8',
          'cache-control': 'no-store',
        },
      })
    }

    if (url.pathname === '/en' || url.pathname === '/en/') {
      return new Response(null, {
        status: 302,
        headers: {
          location: `${url.origin}/${url.search}`,
          'set-cookie': EN_COOKIE,
          'cache-control': 'no-store',
        },
      })
    }

    const isRoot = url.pathname === '/' || url.pathname === ''
    if (isRoot && (ua.includes('curl') || ua.includes('wget') || ua.includes('httpie'))) {
      return new Response(request.method === 'HEAD' ? null : BANNER, {
        headers: {
          'content-type': 'text/plain; charset=utf-8',
          'cache-control': 'public, max-age=300',
          vary: ROOT_VARY,
        },
      })
    }

    if (isRoot) {
      const lang = negotiateLocale(request)
      // Vite dev serves the client entry for both locales. The build emits two documents.
      const isDev = typeof import.meta.env !== 'undefined' && import.meta.env.DEV
      const targetPath = !isDev && lang === 'en' ? '/_i18n/en' : '/'
      const res = await env.ASSETS.fetch(new Request(new URL(targetPath, url), request))
      const headers = new Headers(res.headers)
      headers.set('vary', ROOT_VARY)
      headers.set('content-language', lang === 'en' ? 'en' : 'zh-CN')
      headers.set('cache-control', 'private, no-cache')
      return new Response(res.body, {
        status: res.status,
        statusText: res.statusText,
        headers,
      })
    }

    return env.ASSETS.fetch(request)
  },
}
