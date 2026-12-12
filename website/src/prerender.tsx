import { renderToString } from '@solidjs/web'
import { App } from './App'
import { Language, type Locale } from './i18n'

export function renderPage(lang: Locale) {
  return renderToString(() => <Language value={lang}><App /></Language>, { noScripts: true })
}
