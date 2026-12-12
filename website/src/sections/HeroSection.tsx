import { createSignal, For } from 'solid-js'
import mark from '../../../assets/icon/mark.svg?raw'
import { IconArrowUp } from '../components/Icons'
import { en, REPO_URL, say, setLocale } from '../i18n'
import { useDownloadLink } from '../release'

export function Brand() {
  return <a class="brand" href="#top" aria-label="Slowpage">
    <span aria-hidden="true" innerHTML={mark} />slowpage
  </a>
}

export function Download() {
  const download = useDownloadLink()
  return <a class="download" href={download.href()} target={download.target()}
    rel="noopener noreferrer" data-track="download_click">
    <IconArrowUp />{say('下载 macOS 版', 'Download for macOS')}
  </a>
}

export function Navbar() {
  return <header id="top" class="wrap">
    <nav class="masthead" aria-label={say('主导航', 'Main')}>
      <Brand />
      <div class="index">
        <a href="#typography">{say('试读', 'Read')}</a>
        <a href="#marginalia">{say('页边笔记', 'Margin notes')}</a>
        <a href="#library">{say('书库', 'Library')}</a>
      </div>
      <div class="links">
        <button lang={en() ? 'zh-CN' : 'en'} onClick={() => setLocale(en() ? 'zh' : 'en')}>
          {say('English', '中文')}
        </button>
        <a href={REPO_URL} data-track="github_click" target="_blank" rel="noopener noreferrer">
          GitHub<IconArrowUp class="out" />
        </a>
      </div>
    </nav>
  </header>
}

const covers = [
  ['walden', 'Walden'],
  ['gatsby', 'The Great Gatsby'],
  ['pride', 'Pride and Prejudice'],
]

type ShowcaseProps = { select: (id: string) => void }

function Showcase(props: ShowcaseProps) {
  const [front, setFront] = createSignal(0)
  function choose(i: number) {
    setFront(i)
    props.select(covers[i][0])
  }
  const turn = (by: number) => choose((front() + by + covers.length) % covers.length)
  return <div class="showcase" role="group" aria-label={say('书衣展示', 'Book jackets')}
    onKeyDown={event => {
      if (event.key === 'ArrowLeft') turn(-1)
      if (event.key === 'ArrowRight') turn(1)
    }}>
    <For each={covers}>{([id, title], i) =>
      <button class="paperback" data-slot={(i() - front() + 3) % 3}
        aria-label={front() === i() ? say('试读封面书 ', 'Open featured book ') + title : title}
        onClick={() => {
          const open = front() === i()
          choose(i())
          if (open) document.getElementById('typography')?.scrollIntoView()
        }}>
        <img src={'/books/' + id + '.webp'} alt={title} width="810" height="1215" draggable={false} />
      </button>
    }</For>
    <div class="arrows">
      <button aria-label={say('上一本', 'Previous book')} onClick={() => turn(-1)}><IconArrowUp class="left" /></button>
      <span aria-live="polite" aria-atomic="true"><span class="sr">{covers[front()][1]}</span>0{front() + 1} / 03</span>
      <button aria-label={say('下一本', 'Next book')} onClick={() => turn(1)}><IconArrowUp class="right" /></button>
    </div>
  </div>
}

export function HeroSection(props: ShowcaseProps) {
  return <section class="hero wrap">
    <div class="intro">
      <h1>{say('从上次那句', 'Pick up where')}<br />{say('接着读', 'you left off')}<span>{say('。', '.')}</span></h1>
      <p>{say('为 Mac 打造的 EPUB 与 PDF 阅读器。', 'An EPUB and PDF reader for Mac.')}</p>
      <div class="actions">
        <Download />
        <a class="try" href="#typography">{say('试读一页', 'Try a page')}<IconArrowUp class="down" /></a>
      </div>
      <small>{say('macOS 14+ · Apple 芯片 · 免费开源', 'macOS 14+ · Apple silicon · Free and open source')}</small>
    </div>
    <Showcase select={props.select} />
  </section>
}
