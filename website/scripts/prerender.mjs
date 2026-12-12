import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const __dirname = path.dirname(fileURLToPath(import.meta.url))
const assetsDir = path.resolve(__dirname, '../.cloudflare/output/v1/workers/default/assets')
const zhHtmlPath = path.join(assetsDir, 'index.html')
const enHtmlPath = path.join(assetsDir, '_i18n/en.html')

import solid from '@solidjs/vite-plugin'
import { createServer } from 'vite'

// Compile the actual Solid components for the static document, keeping the
// initial book, release links and translated controls in sync with the client.
const server = await createServer({
  configFile: false,
  plugins: [solid()],
  server: { middlewareMode: true, hmr: false, watch: null },
  optimizeDeps: { noDiscovery: true },
})
let zh, en
try {
  const { renderPage } = await server.ssrLoadModule('/src/prerender.tsx')
  zh = renderPage('zh')
  en = renderPage('en')
} finally {
  await server.close()
}

// The static handoff must show the same complete, single reader as the client.
for (const [markup, title, passage] of [
  [zh, '从上次那句', '我常想在紛擾中'],
  [en, 'Pick up where', 'It is a truth universally acknowledged'],
]) {
  assert.ok(markup.includes(title) && markup.includes(passage), 'Missing localized opening or sample')
  assert.equal(markup.match(/class="sheet"/g)?.length, 1, 'Use one reader for both entry points')
  for (const id of ['typography', 'marginalia', 'library']) {
    assert.ok(markup.includes(`href="#${id}"`) && markup.includes(`id="${id}"`), 'Missing destination ' + id)
  }
  for (const [, asset] of markup.matchAll(/src="(\/books\/[^"]+)"/g)) {
    await fs.access(path.join(assetsDir, asset))
  }
}

const EN_HEAD_META = {
  title: 'Slowpage — Pick up where you left off.',
  description: 'An EPUB and PDF reader for Mac. Return to a saved passage, keep notes beside the text and browse your local library.',
  ogDescription: 'Read EPUB and PDF on Mac with book typography, margin notes and Alan.',
  ogImage: 'https://slowpage.app/og-en.png',
}

function replaceRequired(source, pattern, replacement, label) {
  const next = source.replace(pattern, replacement)
  if (next === source) {
    throw new Error(`[prerender] failed to replace ${label}`)
  }
  return next
}

function localizeHtmlForEn(template) {
  let out = template
  out = replaceRequired(out, '<html lang="zh-CN">', '<html lang="en">', 'html lang')
  out = replaceRequired(
    out,
    /<title>[^<]*<\/title>/,
    `<title>${EN_HEAD_META.title}</title>`,
    'title',
  )
  out = replaceRequired(
    out,
    /(<meta\s+name="description"\s+content=")[^"]*(")/,
    `$1${EN_HEAD_META.description}$2`,
    'meta description',
  )
  out = replaceRequired(
    out,
    /(<meta\s+property="og:locale"\s+content=")zh_CN(")/,
    '$1en_US$2',
    'og:locale',
  )
  out = replaceRequired(
    out,
    /(<meta\s+property="og:title"\s+content=")[^"]*(")/,
    `$1${EN_HEAD_META.title}$2`,
    'og:title',
  )
  out = replaceRequired(
    out,
    /(<meta\s+property="og:description"\s+content=")[^"]*(")/,
    `$1${EN_HEAD_META.ogDescription}$2`,
    'og:description',
  )
  out = replaceRequired(
    out,
    /(<meta\s+property="og:image"\s+content=")https:\/\/slowpage\.app\/og\.png(")/,
    `$1${EN_HEAD_META.ogImage}$2`,
    'og:image',
  )
  out = replaceRequired(
    out,
    /(<meta\s+name="twitter:image"\s+content=")https:\/\/slowpage\.app\/og\.png(")/,
    `$1${EN_HEAD_META.ogImage}$2`,
    'twitter:image',
  )
  out = replaceRequired(
    out,
    /("description":\s*")[^"]*(")/,
    `$1${EN_HEAD_META.description}$2`,
    'json-ld description',
  )
  out = replaceRequired(
    out,
    /("inLanguage":\s*")zh-CN(")/,
    '$1en$2',
    'json-ld inLanguage',
  )
  out = replaceRequired(
    out,
    /("image":\s*")https:\/\/slowpage\.app\/og\.png(")/,
    `$1${EN_HEAD_META.ogImage}$2`,
    'json-ld image',
  )
  return out
}

const ROOT_PLACEHOLDER = '<div id="root"></div>'
const STYLESHEET_RE = /<link\s+rel="stylesheet"[^>]*href="(\/assets\/[^"]+\.css)"[^>]*>/

const rawHtml = await fs.readFile(zhHtmlPath, 'utf8')
if (!rawHtml.includes(ROOT_PLACEHOLDER)) {
  throw new Error(`[prerender] ${zhHtmlPath} does not contain ${ROOT_PLACEHOLDER}`)
}

const cssMatch = STYLESHEET_RE.exec(rawHtml)
if (!cssMatch) {
  throw new Error(`[prerender] ${zhHtmlPath} missing built stylesheet <link>`)
}
const cssPath = path.join(assetsDir, cssMatch[1].replace(/^\//, ''))
const inlineCss = (await fs.readFile(cssPath, 'utf8')).replaceAll('</style>', '<\\/style>')

const template = rawHtml.replace(cssMatch[0], `<style>${inlineCss}</style>`)

const zhHtml = template.replace(ROOT_PLACEHOLDER, `<div id="root">${zh}</div>`)
await fs.writeFile(zhHtmlPath, zhHtml, 'utf8')

const enHtml = localizeHtmlForEn(template).replace(
  ROOT_PLACEHOLDER,
  `<div id="root">${en}</div>`,
)
await fs.mkdir(path.dirname(enHtmlPath), { recursive: true })
await fs.writeFile(enHtmlPath, enHtml, 'utf8')

console.log(
  `[prerender] inlined ${cssMatch[1]} and wrote ${path.relative(process.cwd(), zhHtmlPath)} + ${path.relative(process.cwd(), enHtmlPath)}`,
)
