export function moveBarItem(layout, id, side, index) {
  const next = {
    ...layout,
    left: layout.left.filter(key => key !== id),
    right: layout.right.filter(key => key !== id),
  }
  if (next.positions && Object.hasOwn(next.positions, id)) {
    next.positions = { ...next.positions }
    delete next.positions[id]
  }
  next[side].splice(index, 0, id)
  return next
}
