let context, idle, pending
let last = -Infinity

export function cancelVolumeFeedback() {
  clearTimeout(pending)
}

export function playVolumeFeedback(volume) {
  // Keep the first tick responsive and sample the newest level during long drags.
  cancelVolumeFeedback()
  const delay = context ? (last + 0.16 - context.currentTime) * 1000 : 0
  if (delay > 0) {
    pending = setTimeout(() => playVolumeFeedback(volume), Math.max(8, Math.ceil(delay)))
    return
  }
  try {
    context ??= new AudioContext({ latencyHint: 'interactive' })
    clearTimeout(idle)
    idle = setTimeout(() => {
      context.close().catch(() => {})
      context = null
    }, 4000)
    const t = context.currentTime
    const tone = context.createOscillator()
    const level = context.createGain()
    // Windows already scales the output. Only pitch varies with the slider.
    const pitch = 510 + volume * 2.6
    tone.frequency.setValueAtTime(pitch, t)
    tone.frequency.exponentialRampToValueAtTime(pitch * 0.93, t + 0.1)
    level.gain.setValueAtTime(0, t)
    level.gain.linearRampToValueAtTime(0.14, t + 0.006)
    level.gain.exponentialRampToValueAtTime(0.0001, t + 0.11)
    tone.connect(level).connect(context.destination)
    last = t
    tone.start(t)
    tone.stop(t + 0.115)
  } catch {
    // Unplugging the playback device must not interrupt volume controls.
    context?.close().catch(() => {})
    context = null
    clearTimeout(idle)
  }
}
