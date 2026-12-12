// Interpolate the original icon and neighbour scales between slot centres.
function ease(t) {
  const x = Math.min(1, Math.max(0, t))
  return x * x * (3 - 2 * x)
}

export function pointerSlot(g, x, y, count) {
  const axis = g.side ? y : x
  const start = ((g.side ? g.h : g.w) - g.span) / 2 + 19
  return Math.min(count - 1, Math.max(0, (axis - start) / g.step - 0.5))
}

export function iconPose(distance, direction, size, zoom) {
  const d = Math.abs(distance)
  const factor = 1 - .64 * ease(d) - .36 * ease(d - 1)
  const shift = Math.sign(distance) * (.57 * ease(d) + .16 * ease(d - 1)) * size * (zoom - 1)
  const scale = 1 + factor * (zoom - 1)
  const lift = size * (scale - 1) / 2
  if (direction === 'bottom') return { x: shift, y: -lift, scale }
  return { x: direction === 'left' ? lift : -lift, y: shift, scale }
}

export function bounceFrames(position) {
  const vector = n => position === 'left' ? n + '% 0'
    : position === 'right' ? -n + '% 0' : '0 ' + -n + '%'
  return [
    { translate: vector(0), offset: 0, easing: 'cubic-bezier(.16,.8,.4,1)' },
    { translate: vector(32), offset: .31, easing: 'cubic-bezier(.58,0,.8,.55)' },
    { translate: vector(0), offset: .57, easing: 'ease-out' },
    { translate: vector(9), offset: .72, easing: 'cubic-bezier(.42,0,1,1)' },
    { translate: vector(0), offset: .87, easing: 'ease-out' },
    { translate: vector(2), offset: .93 },
    { translate: vector(0), offset: 1 },
  ]
}
