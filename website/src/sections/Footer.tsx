import { ALAN_URL, BETA_RELEASE_URL, ISSUES_URL, M3_URL, REPO_URL, say } from '../i18n'
import { useDownloadLink, useReleaseVersion } from '../release'
import { Brand, Download } from './HeroSection'
import { IconArrowUp } from '../components/Icons'

export function Footer() {
  const download = useDownloadLink()
  const version = useReleaseVersion()
  return <>
    <section id="download" class="closing" aria-label={say('下载', 'Download')}>
      <div class="wrap">
        <Brand />
        <div class="release">
          <Download />
          <p>{version()}{download.size() && ' · ' + download.size()}</p>
          <a href={BETA_RELEASE_URL} data-track="github_click">Beta<IconArrowUp class="out" /></a>
          <a href={REPO_URL} data-track="github_click">GitHub<IconArrowUp class="out" /></a>
        </div>
      </div>
    </section>
    <footer class="wrap">
      <div>
        <strong>Slowpage</strong>
        <a href={REPO_URL + '/releases'} data-track="download_click">{say('全部版本', 'All releases')}</a>
        <a href={ISSUES_URL}>{say('反馈建议', 'Feedback')}</a>
        <a href={ALAN_URL}>Alan</a>
        <a href={M3_URL}>M3</a>
      </div>
      <p>{say('本站展示新版设计，已发布版本的界面可能有所不同。','This site previews a redesign. Released builds may look different.')}</p>
      <p>{say('本站使用 PostHog 统计匿名访问和下载点击，不录屏，不建立个人档案。','PostHog counts anonymous visits and download clicks. No recordings or personal profiles.')}</p>
      <p><a href={REPO_URL + '/blob/main/LICENSE-MIT'}>MIT</a> / <a href={REPO_URL + '/blob/main/LICENSE-APACHE'}>Apache-2.0</a> · <a href="https://iconmcp.com/licence">IconMCP</a></p>
    </footer>
  </>
}
