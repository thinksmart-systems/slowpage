import { Toggle, ToggleGroup } from '@ui-sdk/solid/toggle'
import { Textarea } from '@ui-sdk/solid/textarea'
import { createEffect, createMemo, createSignal, For, onSettled, Show } from 'solid-js'
import { books } from '../books'
import { IconArrowUp } from '../components/Icons'
import { en, say } from '../i18n'
import { createSwipePager } from '../utils/motion'
import { alignEntries, placeNotes, selectedPassage, type Note, type Passage } from '../utils/anchors'
import { TypographySection } from './TypographySection'
import '../styles/reader.css'

type Draft = Passage & { body: string; id?: number }

export function Reading(props: { selected?: string; select: (id: string) => void }) {
  const book = () => books.find(b => b.id === props.selected) ?? books[en() ? 1 : 2]
  const chinese = () => book().id === 'zhao'
  const [positions, setPositions] = createSignal<Record<string, number>>({})
  const index = () => positions()[book().id] ?? 0
  const page = () => book().pages[index()]
  const key = () => book().id + index()
  const [size, setSize] = createSignal(1)
  const [list, setList] = createSignal(false)
  const [contents, setContents] = createSignal(false)
  const [panel, setPanel] = createSignal(false)
  const [open, setOpen] = createSignal<number>()
  const [selection, setSelection] = createSignal<Passage>()
  const [saved, setSaved] = createSignal<Record<string, Note[]>>({})
  const [drafts, setDrafts] = createSignal<Record<string, Draft>>({})
  const [markers, setMarkers] = createSignal<Record<number, number>>({})
  let nextId = 1
  let sheet!: HTMLElement
  let prose!: HTMLDivElement

  const example = createMemo(() => {
    const { text, quote, note } = page()
    return { id: 0, start: text.indexOf(quote), quote, body: note[en() ? 1 : 0] }
  })
  const notes = createMemo(() => [...(saved()[key()] ?? []), example()])
  const readingOrder = createMemo(() => [...notes()].sort((a, b) => a.start - b.start || a.id - b.id))
  const current = () => notes().find(n => n.id === open())
  const draft = () => drafts()[key()]
  const pager = createSwipePager({
    pageIndex: index,
    pageCount: () => book().pages.length,
    width: () => sheet.clientWidth,
    onTurn: jump,
  })

  function close() {
    setContents(false)
    setSelection(undefined)
    setOpen(undefined)
    setPanel(false)
    window.getSelection()?.removeAllRanges()
  }
  function jump(i: number) {
    close()
    setPositions(p => ({ ...p, [book().id]: i }))
  }
  function openBook(id: string) {
    close()
    props.select(id)
  }
  function showNote(id: number) {
    close()
    setOpen(id)
  }
  function write(passage: Passage, editing?: Note) {
    setDrafts(prev => ({ ...prev, [key()]: { ...passage, id: editing?.id, body: editing?.body ?? '' } }))
    setSelection(undefined)
    setOpen(editing?.id)
    setPanel(true)
    requestAnimationFrame(() => sheet.querySelector('textarea')?.focus({ preventScroll: true }))
  }
  function cancel() {
    setDrafts(prev => {
      const copy = { ...prev }
      delete copy[key()]
      return copy
    })
  }
  function update(id: number, note?: Note) {
    const others = (saved()[key()] ?? []).filter(n => n.id !== id)
    setSaved(prev => ({ ...prev, [key()]: note ? [note, ...others] : others }))
    if (draft()?.id === id || note) cancel()
    setOpen(note?.id)
  }
  function save() {
    const d = draft()
    if (!d?.body.trim()) return
    const id = d.id ?? nextId++
    update(id, { ...d, id, body: d.body.trim() })
  }

  // Both navigation links enter this same reader, also on a direct fragment URL.
  onSettled(() => {
    function navigate(hash: string) {
      if (hash === '#marginalia') showNote(notes()[0].id)
      if (hash === '#typography') close()
    }
    const follow = () => navigate(location.hash)
    const click = (event: MouseEvent) => {
      const link = (event.target as Element)?.closest<HTMLAnchorElement>('a[href^="#"]')
      if (link && !event.metaKey && !event.ctrlKey) navigate(link.hash)
    }
    const select = () => {
      if (!prose.contains(window.getSelection()?.anchorNode ?? null)) {
        if (document.activeElement?.className !== 'annotate') setSelection(undefined)
        return
      }
      const passage = selectedPassage(prose, page().text)
      if (passage) setOpen(undefined)
      setSelection(passage)
    }
    follow()
    if (location.hash === '#marginalia' || location.hash === '#typography') {
      document.getElementById('typography')?.scrollIntoView({ behavior: 'instant' })
    }
    window.addEventListener('hashchange', follow)
    document.addEventListener('click', click)
    document.addEventListener('selectionchange', select)
    return () => {
      window.removeEventListener('hashchange', follow)
      document.removeEventListener('click', click)
      document.removeEventListener('selectionchange', select)
      CSS.highlights?.delete('passage')
    }
  })

  createEffect(
    () => [notes(), panel() ? draft() ?? current() : current(), size(), panel()] as const,
    ([items, active]) => {
      const entries = sheet.querySelector<HTMLElement>('.entries')
      const layout = () => {
        const positions = placeNotes(prose, items, active)
        setMarkers(positions)
        if (entries) alignEntries(entries, prose.parentElement!, positions)
      }
      const observer = new ResizeObserver(layout)
      if (entries) {
        observer.observe(entries)
        for (const entry of entries.children) observer.observe(entry)
      }
      observer.observe(prose)
      observer.observe(prose.parentElement!)
      document.fonts.addEventListener('loadingdone', layout)
      return () => {
        document.fonts.removeEventListener('loadingdone', layout)
        observer.disconnect()
      }
    },
  )

  return <>
    <section class="wrap chapter" id="typography">
      <div id="marginalia" />
      <div class="chapter-top">
        <h2><b>01</b>{say('试读一页', 'Try a page')}</h2>
        <div class="settings">
          <ToggleGroup class="options" aria-label={say('试读语言', 'Sample language')} deselectable={false}
            value={[chinese() ? 'zh' : 'en']} onValueChange={([lang]) => openBook(lang === 'zh' ? 'zhao' : 'pride')}>
            <Toggle lang="zh-CN" value="zh">中文</Toggle>
            <Toggle lang="en" value="en">English</Toggle>
          </ToggleGroup>
          <ToggleGroup class="sizes" aria-label={say('字号', 'Text size')} deselectable={false}
            value={[String(size())]} onValueChange={([next]) => setSize(Number(next))}>
            <For each={['A−','A','A+']}>{(label, i) =>
              <Toggle value={String(i())} aria-label={say(['小号','标准','大号'][i()],['Small','Default','Large'][i()])}>
                {label}
              </Toggle>
            }</For>
          </ToggleGroup>
        </div>
      </div>
      <div class="stage">
        <article ref={el => sheet = el} class="sheet" data-panel={panel() ? 'true' : 'false'} tabindex="0" aria-label={say('翻页试读','Reading sample')}
          onKeyDown={e => {
            if (e.isComposing) return
            if (e.key === 'Escape') { close(); sheet.focus({ preventScroll: true }); return }
            if (e.target instanceof HTMLTextAreaElement || e.shiftKey) return
            if (e.key === 'ArrowLeft') pager.triggerTurn(-1)
            if (e.key === 'ArrowRight') pager.triggerTurn(1)
          }}>
          <div class="sheet-page">
            <div class="titlebar">
              <i aria-hidden="true" />
              <button aria-label={say('目录', 'Contents')} aria-expanded={contents() ? 'true' : 'false'}
                onClick={() => setContents(!contents())}>
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.25" aria-hidden="true">
                  <path d="M6 4h8M6 8h8M6 12h8M2 4h1.5M2 8h1.5M2 12h1.5"/>
                </svg>
              </button>
              <a href="#library">{say('返回','Back')}</a>
              <strong>{book().title}</strong>
            </div>
            <Show when={contents()}>
              <div class="contents">
                <For each={book().pages}>{(sample, i) =>
                  <button onClick={() => jump(i())}>{i()+1}　{sample.text}</button>
                }</For>
              </div>
            </Show>
            <div class="paper" {...pager.handlers}>
              <div ref={el => prose = el} class="prose" lang={chinese() ? 'zh-Hant' : 'en'} data-size={size()}
                style={{ transform: 'translateX(' + pager.offsetX() + 'px)' }}>
                <For each={page().text.split('\n')}>{line => <p>{line}</p>}</For>
              </div>
              <Show when={!panel()}>
                <For each={notes()}>{n => <button class="marker" hidden={markers()[n.id] === undefined}
                  style={{top: markers()[n.id] + 'px'}} aria-expanded={open() === n.id ? 'true' : 'false'}
                  aria-label={open() === n.id ? say('收起笔记','Hide note') : say('查看笔记','View note')}
                  onClick={() => open() === n.id ? close() : showNote(n.id)} />}</For>
                <Show when={current()}>{item =>
                  <div class="peek" style={{ '--anchor': (markers()[item().id] ?? 0) + 'px' }}>
                    <p>{item().quote}</p><p>{item().body}</p>
                    <div>
                      <button onClick={() => setPanel(true)}>{say('本页笔记','Page notes')}</button>
                      <button onClick={close}>{say('收起','Close')}</button>
                    </div>
                  </div>
                }</Show>
              </Show>
            </div>
            <Show when={selection()}>{passage =>
              <button class="annotate" onMouseDown={e => e.preventDefault()}
                onClick={() => write(passage())}>{say('写笔记','Write a note')}</button>
            }</Show>
            <For each={[-1, 1] as const}>{step =>
              <button class="edge" data-step={step} hidden={!book().pages[index()+step]}
                aria-label={step === 1 ? say('下一页','Next page') : say('上一页','Previous page')}
                onClick={() => pager.triggerTurn(step)}>
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.25" aria-hidden="true">
                  <path d="M5.875 3.75 L10.125 8 L5.875 12.25" />
                </svg>
              </button>
            }</For>
            <div class="progress">
              <span aria-live="polite">{index()+1}/{book().pages.length}{say(' 页','')}</span>
              <span>{say('试读还剩' + (book().pages.length - index() - 1) + '页', index() === 0 ? '1 page left in sample' : 'End of sample')}</span>
            </div>
          </div>
          <Show when={panel()}>
            <aside class="notebook">
              <div><strong>{say('笔记','Notes')}</strong><button onClick={close}>{say('收起','Close')}</button></div>
              <div class="entries">
                <For each={readingOrder()}>{n =>
                  <div class="entry" data-note={n.id}>
                    <button aria-pressed={n.id === open() ? 'true' : 'false'} onClick={() => setOpen(n.id === open() ? undefined : n.id)}>
                      <span>{n.quote}</span><span class="thought">{n.body}</span>
                    </button>
                    <Show when={n.id === 0}><small>{say('示例笔记','Sample note')}</small></Show>
                    <Show when={n.id !== 0 && n.id === open() && !draft()}>
                      <button onClick={() => write(n,n)}>{say('编辑','Edit')}</button>
                      <button onClick={() => update(n.id)}>{say('删除','Delete')}</button>
                    </Show>
                  </div>
                }</For>
              </div>
              <div class="composer">
                <Show when={draft()} fallback={<span>{say('选中原文后写笔记','Select a passage to write a note')}</span>}>
                  <span>{draft()?.quote}</span>
                  <Textarea rows={2} aria-label={say('笔记','Note')} maxlength={500}
                    placeholder={say('写下你的想法…','Write down your thoughts…')}
                    value={draft()?.body ?? ''}
                    onValueChange={body => {
                      setDrafts(prev => ({ ...prev, [key()]: { ...prev[key()], body } }))
                    }}
                    onKeyDown={e => {
                      if (e.key !== 'Enter' || e.shiftKey || e.isComposing) return
                      e.preventDefault()
                      save()
                    }} />
                  <button onClick={cancel}>{say('取消','Cancel')}</button>
                  <button onClick={save} disabled={!draft()?.body.trim()}>{say('保存','Save')}</button>
                </Show>
              </div>
            </aside>
          </Show>
        </article>
      </div>
      <div class="reader-guide">
        <button aria-expanded={panel() || current() ? 'true' : 'false'}
          onClick={() => panel() || current() ? close() : showNote(notes()[0].id)}>
          {say('页边笔记','Margin notes')}<IconArrowUp class="out" />
        </button>
        <p>{say('移到页边翻页，选中原文写笔记。刷新后，试读笔记会清空。','Turn at the edges. Select text to write a note. Notes last until you reload.')}</p>
      </div>
      <TypographySection />
    </section>

    <section class="wrap chapter" id="library">
      <div class="chapter-top">
        <h2><b>02</b>{say('书库', 'Library')}</h2>
        <ToggleGroup class="options" aria-label={say('书库视图','Library view')} deselectable={false}
          value={[list() ? 'list' : 'jackets']} onValueChange={([mode]) => setList(mode === 'list')}>
          <Toggle value="jackets">{say('书衣','Jackets')}</Toggle>
          <Toggle value="list">{say('列表','List')}</Toggle>
        </ToggleGroup>
      </div>
      <div class={list() ? 'catalog' : 'jackets'}>
        <For each={books}>{(b, i) =>
          <a href="#typography" aria-label={say('试读 ', 'Read ') + b.title} onClick={() => openBook(b.id)}
            style={{ '--cover': b.paper }}>
            <span class="number">0{i()+1}</span><strong>{b.title}</strong>
            <span>{b.author}</span><img alt="" loading="lazy" width="300" height="240" src={'/books/' + b.id + '.svg'} />
            <IconArrowUp class="out" />
          </a>
        }</For>
      </div>
      <p class="sources">{say('在 Mac 上，直接从 Apple Books、calibre 和本地文件夹读取书籍。数字书衣保留原文件和封面。',
        'Read from Apple Books, calibre and local folders on your Mac. Digital jackets leave the original files and covers untouched.')}</p>
    </section>
  </>
}
