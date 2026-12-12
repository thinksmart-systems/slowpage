// Real IconMCP outline icons from Slowpage's `assets/icons/` (stroke-width 1.25, radius 2).

import type { JSX } from '@solidjs/web'

type IconProps = { class?: string }

const base = {
  width: '16',
  height: '16',
  viewBox: '0 0 16 16',
  fill: 'none',
  stroke: 'currentColor',
  'stroke-width': '1.25',
  'stroke-linecap': 'round' as const,
  'stroke-linejoin': 'round' as const,
  'aria-hidden': 'true' as const,
}

export function IconArrowUp(props: IconProps): JSX.Element {
  return (
    <svg {...base} class={props.class}>
      <g transform="rotate(-90 8 8)">
        <line x1="2.75" y1="8" x2="13.25" y2="8" />
        <path d="M8.5 3.25 L13.25 8 L8.5 12.75" />
      </g>
    </svg>
  )
}
