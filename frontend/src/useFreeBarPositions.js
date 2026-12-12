import { useLayoutEffect } from 'react'

// Keep saved centers proportional to the bar. Reserve enough room for the
// remaining controls when a display shrinks or a track title gets longer.
export default function useFreeBarPositions(ref, enabled, layout, centered, inset) {
  const layoutKey = JSON.stringify(layout)
  useLayoutEffect(() => {
    if (!enabled) return
    const bar = ref.current
    const groups = [...bar.querySelectorAll('[data-side]')]
    const items = groups.flatMap(group => [...group.querySelectorAll('[data-action]')])
    const clock = centered && bar.querySelector(':scope > [data-action=calendar]')
    function clear() {
      for (const el of items) el.style.removeProperty('--bar-offset')
    }
    function fit() {
      if (bar.dataset.dragging) return
      clear()
      const bounds = bar.getBoundingClientRect()
      const clockRect = clock?.getBoundingClientRect?.()
      const entries = items.map(el => {
        const group = el.closest('[data-side]')
        const rect = el.getBoundingClientRect()
        return { el, side: group.dataset.side, rect,
          scale: group.offsetWidth ? group.getBoundingClientRect().width / group.offsetWidth : 1 }
      }).filter(item => item.rect.width > 0 && item.scale > 0)
      function place(list, start, end) {
        let remaining = list.reduce((sum, item) => sum + item.rect.width, 0)
        if (remaining > end - start + 1) return
        for (const { el, rect, scale } of list) {
          const fraction = layout.positions?.[el.dataset.action]
          const wanted = fraction == null ? rect.left : bounds.left + bounds.width * fraction - rect.width / 2
          const left = Math.max(start, Math.min(wanted, end - remaining))
          el.style.setProperty('--bar-offset', (left - rect.left) / scale + 'px')
          start = left + rect.width
          remaining -= rect.width
        }
      }
      if (clockRect) {
        place(entries.filter(i => i.side === 'left'), bounds.left + inset, clockRect.left - 4)
        place(entries.filter(i => i.side === 'right'), clockRect.right + 4, bounds.right - inset)
      } else {
        place(entries, bounds.left + inset, bounds.right - inset)
      }
    }
    fit()
    const observer = new ResizeObserver(fit)
    for (const node of [bar, ...groups, ...items]) observer.observe(node)
    if (clock) observer.observe(clock)
    return () => { observer.disconnect(); clear() }
  }, [ref, enabled, layoutKey, centered, inset])
}
