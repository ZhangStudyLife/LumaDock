const motionPreference = window.matchMedia('(prefers-reduced-motion: reduce)')

function replay(element, keyframes, duration) {
  for (const animation of element.getAnimations()) {
    if (animation.id === 'icon-click') animation.cancel()
  }
  element.animate(keyframes, {
    id: 'icon-click',
    duration,
    easing: 'cubic-bezier(.22,.7,.3,1)',
  })
}

export function playIconClick(button, enabled) {
  if (!enabled || motionPreference.matches) return
  const ring = button.querySelector('.click-ring')
  const icon = button.querySelector('.art, [data-click-glyph], svg, time') ?? button
  replay(icon, [
    { scale: ring ? '.89' : '.86' },
    { scale: ring ? '1.065' : '1.08', offset: .42 },
    { scale: '1' },
  ], ring ? 245 : 185)

  if (ring) {
    replay(ring, [
      { transform: 'scale(.78)', opacity: .72 },
      { transform: 'scale(1.16)', opacity: 0 },
    ], 290)
  }
}
