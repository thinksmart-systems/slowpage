export type Passage = { start: number; quote: string }
export type Note = Passage & { id: number; body: string }

// Store offsets in the original text (one newline per paragraph), never pixels.
// A DOM selection may span paragraphs, or start in the middle of a repeated word.
export function selectedPassage(root: HTMLElement, text: string): Passage | undefined {
  const selection = window.getSelection()
  if (!selection?.rangeCount || selection.isCollapsed) return
  const range = selection.getRangeAt(0)
  if (!root.contains(range.commonAncestorContainer)) return
  const offset = (node: Node, index: number) => {
    let cursor = 0
    for (const [i, paragraph] of Array.from(root.children).entries()) {
      if (node === root && i === index) return cursor
      if (paragraph.contains(node)) {
        const before = document.createRange()
        before.selectNodeContents(paragraph)
        before.setEnd(node, index)
        return cursor + before.toString().length
      }
      cursor += (paragraph.textContent?.length ?? 0) + 1
    }
    return text.length
  }
  const from = offset(range.startContainer, range.startOffset)
  const raw = text.slice(from, offset(range.endContainer, range.endOffset))
  const quote = raw.trim()
  if (quote) return { start: from + raw.indexOf(quote), quote }
}

function locate(root: HTMLElement, passage: Passage) {
  const range = document.createRange()
  let offset = 0
  for (const p of root.children) {
    const node = p.firstChild
    if (!node) continue
    const end = offset + (node.textContent?.length ?? 0)
    if (passage.start >= offset && passage.start <= end) range.setStart(node, passage.start - offset)
    const last = passage.start + passage.quote.length
    if (last <= end) {
      range.setEnd(node, last - offset)
      return range
    }
    offset = end + 1
  }
}

// Mirror marker_centers in apps/macos/src/form/quiet.rs, including separate
// targets for two passages on one line. The highlight never changes wrapping.
export function placeNotes(root: HTMLElement, notes: Note[], active?: Passage) {
  const page = root.parentElement!.getBoundingClientRect()
  const positions: Record<number, number> = {}
  let y = 48
  for (const note of [...notes].sort((a, b) => a.start - b.start)) {
    const line = locate(root, note)?.getClientRects()[0]
    if (line) positions[note.id] = y = Math.max(y + 24, line.top - page.top + line.height / 2)
  }
  let bottom = page.height - 60
  for (const id of Object.keys(positions).map(Number).sort((a, b) => positions[b] - positions[a])) {
    positions[id] = Math.min(positions[id], bottom)
    bottom = positions[id] - 24
    if (positions[id] < 60) delete positions[id]
  }
  if (CSS.highlights) {
    const range = active && locate(root, active)
    if (range) CSS.highlights.set('passage', new Highlight(range))
    else CSS.highlights.delete('passage')
  }
  return positions
}
