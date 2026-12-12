import { createContext, createSignal, useContext } from 'solid-js'

/**
 * Marketing copy for the two locales. Interactive product demos also read
 * `locale()` so UI chrome, sample notes, and library descriptions switch in place.
 *
 * The initial locale comes from the `sp_lang` cookie (set when toggling in-page
 * or hitting `/en`), falling back to `<html lang>` set at the Cloudflare edge.
 */
export type Locale = 'zh' | 'en'

export function detectInitialLocale(): Locale {
  if (typeof document === 'undefined') return 'zh'
  const match = document.cookie.match(/(?:^|;\s*)sp_lang=(en|zh)(?:;|$)/)
  if (match) return match[1] as Locale
  return document.documentElement.lang.startsWith('en') ? 'en' : 'zh'
}

const [browserLocale, setLocaleSignal] = createSignal<Locale>(detectInitialLocale())

export const Language = createContext<Locale>('zh')
export const locale = () => import.meta.env.SSR ? useContext(Language) : browserLocale()

function localizeDocument(lang: Locale) {
  document.documentElement.lang = lang === 'en' ? 'en' : 'zh-CN'
  document.title = lang === 'en'
    ? 'Slowpage — Pick up where you left off.'
    : 'Slowpage — 从上次那句接着读。'
}

// In dev both locales share the same HTML template.
if (import.meta.env.DEV && !import.meta.env.SSR) localizeDocument(detectInitialLocale())

export function setLocale(next: Locale) {
  if (typeof document !== 'undefined') {
    document.cookie = `sp_lang=${next}; Path=/; Max-Age=31536000; SameSite=Lax`
    localizeDocument(next)
  }
  if (typeof window !== 'undefined') {
    ;(
      window as unknown as {
        posthog?: { register?: (props: Record<string, unknown>) => void }
      }
    ).posthog?.register?.({ locale: next })
  }
  setLocaleSignal(next)
}

export const REPO_URL = 'https://github.com/thinksmart-systems/slowpage'
export const RELEASES_URL = `${REPO_URL}/releases/latest`
export const BETA_RELEASE_URL = `${REPO_URL}/releases/tag/beta`
export const ISSUES_URL = `${REPO_URL}/issues`
export const ALAN_URL = 'https://alanworks.app'
export const M3_URL = 'https://m3.thinksmart.systems'

export const en = () => locale() === 'en'
export const say = (zh: string, english: string) => en() ? english : zh
