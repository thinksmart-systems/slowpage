import { GlassButton } from 'solid-liquid-glass'

import { locale, REPO_URL, setLocale, t } from '../i18n'
import { useDownloadLink } from '../release'
import { useScrolled } from '../utils/motion'

export function Navbar() {
  const scrolled = useScrolled(10)
  const download = useDownloadLink()

  return (
    <header
      class={`sticky top-0 z-40 h-[52px] border-b transition-[background-color,border-color,backdrop-filter] duration-200 ease-out ${
        scrolled()
          ? 'border-black/[0.06] bg-white/78 backdrop-blur-2xl backdrop-saturate-180'
          : 'border-transparent bg-white/0'
      }`}
    >
      <nav
        aria-label={t.navLabel}
        class="mx-auto flex h-full max-w-[1120px] items-center justify-between px-5 sm:px-8"
      >
        <a
          href="#top"
          class="sp-pressable flex items-center gap-2 text-[14px] font-semibold tracking-[-0.015em] text-[var(--sp-ink)]"
        >
          <img
            src="/slowpage-icon.png"
            alt=""
            width="24"
            height="24"
            class="size-6 drop-shadow-[var(--sp-hairline-shadow)]"
          />
          <span>Slowpage</span>
        </a>

        <div class="hidden items-center gap-8 text-[12px] font-normal text-[var(--sp-chip-ink)] md:flex">
          <a href="#typography" class="transition-colors duration-150 hover:text-[var(--sp-ink)]">
            {t.navTypography}
          </a>
          <a href="#marginalia" class="transition-colors duration-150 hover:text-[var(--sp-ink)]">
            {t.navMarginalia}
          </a>
          <a href="#library" class="transition-colors duration-150 hover:text-[var(--sp-ink)]">
            {t.navLibrary}
          </a>
        </div>

        <div class="flex items-center gap-5 text-[12px] text-[var(--sp-chip-ink)]">
          <button
            type="button"
            onClick={() => setLocale(locale() === 'en' ? 'zh' : 'en')}
            lang={t.navOtherLocaleLang}
            aria-label={t.navOtherLocaleLabel}
            class="min-h-11 min-w-11 cursor-pointer transition-colors duration-150 hover:text-[var(--sp-ink)]"
          >
            {t.navOtherLocale}
          </button>
          <a
            href={REPO_URL}
            target="_blank"
            rel="noopener noreferrer"
            data-track="github_click"
            class="hidden transition-colors duration-150 hover:text-[var(--sp-ink)] sm:inline"
          >
            GitHub
          </a>
          <GlassButton
            size="sm"
            material="tinted"
            swell="subtle"
            class="h-7 bg-[var(--sp-ink)] px-3.5 text-[12px] font-medium text-white"
            href={download.href()}
            target={download.target()}
            rel="noopener noreferrer"
            data-track="download_click"
          >
            {t.navDownload}
          </GlassButton>
        </div>
      </nav>
    </header>
  )
}
