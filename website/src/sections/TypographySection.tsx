import { Toggle, ToggleGroup } from '@ui-sdk/solid/toggle'
import { createEffect, createSignal, For, onSettled, Show } from 'solid-js'

import { FactLine } from '../components/FactLine'
import { locale, say } from '../i18n'
import type { LayoutMetrics, SetLine } from '../typeset/knuthPlass'

type LangKey = 'en' | 'zh'
type TrimKey = '32kai' | 'paperback' | 'trade'

type TrimSpec = {
  key: TrimKey
  labelZh: string
  labelEn: string
  dimensions: string
  measure: string
}

const TRIMS: readonly TrimSpec[] = [
  {
    key: '32kai',
    labelZh: '32 开',
    labelEn: 'Pocket',
    dimensions: '130 × 184 mm',
    measure: '340px',
  },
  {
    key: 'paperback',
    labelZh: '平装',
    labelEn: 'Paperback',
    dimensions: '129 × 198 mm',
    measure: '430px',
  },
  {
    key: 'trade',
    labelZh: '大开本',
    labelEn: 'Trade',
    dimensions: '140 × 216 mm',
    measure: '500px',
  },
]

const EN_TEXT = [
  'It is a truth universally acknowledged, that a single man in possession of a good fortune, must be in want of a wife.',
  'However little known the feelings or views of such a man may be on his first entering a neighbourhood, this truth is so well fixed in the minds of the surrounding families, that he is considered the rightful property of some one or other of their daughters.',
]

// 鲁迅《范爱农》, from 朝花夕拾. The romanized name is in the original.
const ZH_TEXT = [
  '在东京的客店里，我们大抵一起来就看报。学生所看的多是《朝日新闻》和《读卖新闻》，专爱打听社会上琐事的就看《二六新闻》。一天早晨，辟头就看见一条从中国来的电报，大概是：“安徽巡抚恩铭被JoShikiRin刺杀，刺客就擒。”',
  '大家一怔之后，便容光焕发地互相告语，并且研究这刺客是谁，汉字是怎样三个字。但只要是绍兴人，又不专看教科书的，却早已明白了。',
]

function formatWordSpacing(ws: number): string {
  const rounded = Math.abs(ws) < 0.05 ? 0 : ws
  const sign = rounded > 0 ? '+' : rounded < 0 ? '−' : ''
  return `${sign}${Math.abs(rounded).toFixed(1)} px`
}

/** One page of English, set either by the browser or by the reader's line breaker. */
function EnglishPage(props: {
  mode: 'browser' | 'slowpage'
  trim: TrimKey
  onMetrics?: (metrics: LayoutMetrics | null) => void
}) {
  let root: HTMLDivElement | undefined
  // Loaded on demand: the hyphenation patterns are ~40 kB.
  let knuth:
    | {
        setParagraph: (text: string, font: string, width: number, indent: number) => SetLine[] | null
        measureLayoutMetrics: (paragraphs: SetLine[][]) => LayoutMetrics
      }
    | undefined
  let disposed = false
  let rafId = 0

  // Static copy only, so building HTML strings is safe here.
  const layout = () => {
    if (disposed || !root || props.mode !== 'slowpage' || !knuth) return
    const width = root.clientWidth
    if (width <= 0) return
    const style = getComputedStyle(root)
    const font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`
    const indent = parseFloat(style.fontSize) * 1.4
    const html: string[] = []
    const allParagraphs: SetLine[][] = []
    let fallback = false

    for (const para of EN_TEXT) {
      const lines = knuth.setParagraph(para, font, width - 0.5, indent)
      if (!lines) {
        fallback = true
        html.push(`<p class="sp-cmp-p sp-cmp-browser">${para}</p>`)
        continue
      }
      allParagraphs.push(lines)
      const rows = lines.map(
        (line, i) =>
          `<span class="sp-cmp-line" style="word-spacing:${line.wordSpacing.toFixed(2)}px${
            i === 0 ? `;padding-left:${indent}px` : ''
          }">${line.text}</span>`,
      )
      html.push(`<p class="sp-cmp-p">${rows.join('')}</p>`)
    }

    root.innerHTML = html.join('')
    props.onMetrics?.(fallback ? null : knuth.measureLayoutMetrics(allParagraphs))
  }

  onSettled(() => {
    if (props.mode !== 'slowpage' || !root) return
    const ro = new ResizeObserver(layout)
    const onFontsLoaded = () => layout()
    document.fonts?.addEventListener?.('loadingdone', onFontsLoaded)
    // Load and run the line breaker only when the section comes near the viewport.
    const io = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting)) return
        io.disconnect()
        import('../typeset/knuthPlass').then((mod) => {
          if (disposed || !root) return
          knuth = {
            setParagraph: mod.setParagraph,
            measureLayoutMetrics: mod.measureLayoutMetrics,
          }
          layout()
          document.fonts?.ready.then(() => {
            if (!disposed) layout()
          })
          ro.observe(root)
        })
      },
      { rootMargin: '200px 0px' },
    )
    io.observe(root)
    return () => {
      disposed = true
      if (rafId) cancelAnimationFrame(rafId)
      document.fonts?.removeEventListener?.('loadingdone', onFontsLoaded)
      io.disconnect()
      ro.disconnect()
      props.onMetrics?.(null)
    }
  })

  createEffect(
    () => props.trim,
    () => {
      if (props.mode !== 'slowpage' || !knuth) return
      if (rafId) cancelAnimationFrame(rafId)
      rafId = requestAnimationFrame(() => {
        rafId = 0
        layout()
      })
    },
  )

  return (
    <div
      ref={(el) => {
        root = el
      }}
      lang="en"
      class="sp-reading-en"
    >
      <Show when={props.mode === 'browser'}>
        <For each={EN_TEXT}>{(para) => <p class="sp-cmp-p sp-cmp-browser">{para}</p>}</For>
      </Show>
    </div>
  )
}

function ChinesePage(props: { mode: 'browser' | 'slowpage' }) {
  return (
    <div lang="zh-CN" class="sp-reading-zh">
      <For each={ZH_TEXT}>
        {(para) => <p class={`sp-cmp-p ${props.mode === 'browser' ? 'sp-cmp-zh-naive' : 'sp-cmp-zh-set'}`}>{para}</p>}
      </For>
    </div>
  )
}

function Page(props: {
  mode: 'browser' | 'slowpage'
  lang: LangKey
  trim: TrimSpec
  onMetrics?: (metrics: LayoutMetrics | null) => void
}) {
  return (
    <div class="comparison-page">
      <div style={{ "max-width": props.trim.measure }}>
        <Show when={props.lang === 'en'} fallback={<ChinesePage mode={props.mode} />}>
          <EnglishPage mode={props.mode} trim={props.trim.key} onMetrics={props.onMetrics} />
        </Show>
      </div>
    </div>
  )
}

export function TypographySection() {
  const [override, setLanguage] = createSignal<LangKey>()
  const language = () => override() ?? locale()
  const [trim, setTrim] = createSignal(TRIMS[1])
  const [metrics, setMetrics] = createSignal<LayoutMetrics | null>(null)
  const caption = () => {
    const m = metrics()
    return [trim().dimensions, ...(language() === 'en' && m
      ? [m.lines + say(' 行', ' lines'), say('最大词距微调 ', 'Max word adjustment ') + formatWordSpacing(m.maxWordSpacing)]
      : [])]
  }
  return <details class="typesetting">
    <summary>{say('对照中英文排印', 'Compare typesetting')}</summary>
    <div class="settings">
      <ToggleGroup class="options" aria-label={say('排印语言', 'Typesetting language')} deselectable={false}
        value={[language()]} onValueChange={([lang]) => setLanguage(lang === 'zh' ? 'zh' : 'en')}>
        <Toggle lang="zh-CN" value="zh">中文</Toggle>
        <Toggle lang="en" value="en">English</Toggle>
      </ToggleGroup>
      <ToggleGroup class="options" aria-label={say('开本', 'Trim size')} deselectable={false}
        value={[trim().key]} onValueChange={([key]) => setTrim(TRIMS.find(t => t.key === key) ?? trim())}>
        <For each={TRIMS}>{item => <Toggle value={item.key}>{say(item.labelZh,item.labelEn)}</Toggle>}</For>
      </ToggleGroup>
    </div>
    <div class="comparison">
      <figure>
        <figcaption>{say('浏览器默认', 'Browser default')}</figcaption>
        <Page mode="browser" lang={language()} trim={trim()} />
      </figure>
      <figure>
        <figcaption>Slowpage</figcaption>
        <Page mode="slowpage" lang={language()} trim={trim()} onMetrics={setMetrics} />
      </figure>
    </div>
    <p><FactLine items={caption()} /></p>
  </details>
}
