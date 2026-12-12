import { useEffect, useRef, useState } from 'react'
import { Disc3 } from 'lucide-react'

function identity({ source, title, artist, album }) {
  return { source, title, artist, album }
}

export function Cover({ media, call }) {
  const [image, setImage] = useState(null)
  const { source, title, artist, album } = media
  useEffect(() => {
    let active = true, timer
    async function read(retry) {
      const cover = await call('media-cover', { source, title, artist, album }).catch(() => null)
      if (!active) return
      setImage(cover)
      if (!cover && retry) timer = setTimeout(() => read(false), 2500)
    }
    read(true)
    return () => { active = false; clearTimeout(timer) }
  }, [source, title, artist, album, call])
  return <div className="media-cover">
    {image ? <img src={image} alt="专辑封面" onError={() => setImage(null)}/> : <Disc3 size={34} aria-hidden="true"/>}
  </div>
}

function time(seconds) {
  const total = Math.max(0, Math.floor(seconds))
  const minutes = Math.floor(total / 60)
  return (minutes >= 60 ? Math.floor(minutes / 60) + ':' + String(minutes % 60).padStart(2, '0') : minutes) +
    ':' + String(total % 60).padStart(2, '0')
}

export function Progress({ media, call }) {
  const [now, setNow] = useState(Date.now)
  const [draft, setDraft] = useState(null)
  const [error, setError] = useState(false)
  const dragging = useRef(false)
  const pending = useRef(false)
  const { playing, duration, updatedAt, rate, position, seek, seekMin, seekMax } = media
  useEffect(() => {
    if (!playing || !(duration > 0)) return
    setNow(Date.now())
    const timer = setInterval(() => setNow(Date.now()), 250)
    return () => clearInterval(timer)
  }, [playing, duration])
  if (!(duration > 0)) return <p className="media-no-progress">播放应用未提供进度</p>

  const delta = playing && updatedAt > 0 ? Math.max(0, now - updatedAt) / 1000 * (rate ?? 1) : 0
  const current = Math.min(duration, Math.max(0, position + delta))
  const value = draft ?? current
  const limit = n => Math.max(seekMin, Math.min(seekMax, n))
  async function commit(n) {
    if (!seek || pending.current) return
    const seconds = limit(n)
    pending.current = true
    setDraft(seconds)
    try { setError(!await call('media', { action:'seek', ...identity(media), seconds })) }
    catch { setError(true) }
    finally { pending.current = false; setDraft(null); setNow(Date.now()) }
  }
  function cancel() {
    if (dragging.current) { dragging.current = false; setDraft(null) }
  }
  return <div className="media-progress">
    <input type="range" aria-label="播放进度" aria-valuetext={time(value) + ' / ' + time(duration)}
      min={0} max={duration} step={1} value={value} disabled={!seek || media.busy}
      title={seek ? '拖动调整播放进度' : '播放应用不支持跳转'}
      onPointerDown={e => {
        if (!e.isPrimary || e.button !== 0) return
        e.currentTarget.setPointerCapture(e.pointerId)
        dragging.current = true
        setDraft(current)
      }}
      onChange={e => {
        const n = limit(e.currentTarget.valueAsNumber)
        if (dragging.current) setDraft(n)
        else commit(n)
      }}
      onPointerUp={e => {
        if (!dragging.current || !e.isPrimary) return
        dragging.current = false
        commit(e.currentTarget.valueAsNumber)
      }}
      onPointerCancel={cancel} onLostPointerCapture={cancel} onBlur={cancel}/>
    <div className="media-times"><span>{time(value)}</span>
      {error && <span role="status">跳转未完成</span>}<span>{time(duration)}</span></div>
  </div>
}
