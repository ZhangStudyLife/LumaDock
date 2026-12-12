import { useEffect, useState } from 'react'
import { playIconClick } from './icon-click'
import { Cover, Progress } from './MediaTimeline'
import { Music2, Pause, Play, SkipBack, SkipForward, X } from 'lucide-react'

function titleOf(media) {
  return media.title || (media.source ? '当前媒体' : media.error ? '媒体暂不可用' : '暂无播放')
}

function Transport({ media, size, call, clickMotion, onResult }) {
  const buttons = [
    ['previous', '上一首', SkipBack],
    media.playing ? ['pause', '暂停', Pause] : ['play', '播放', Play],
    ['next', '下一首', SkipForward],
  ]
  async function control(action) {
    try { onResult(!await call('media', { action, source: media.source })) }
    catch { onResult(true) }
  }
  return buttons.map(([action, label, Icon]) =>
    <button key={action === 'pause' ? 'play' : action} type="button" aria-label={label} title={label}
      disabled={media.busy || !media[action]} onClick={event => {
        playIconClick(event.currentTarget, clickMotion)
        control(action)
      }}><span data-click-glyph=""><Icon size={size}/></span></button>
  )
}

function useFailure(media) {
  const [failed, setFailed] = useState(false)
  useEffect(() => { setFailed(false) }, [media.source, media.title, media.playing])
  return [failed, setFailed]
}

export default function MediaPlayer({ media = {}, size, clickMotion, moving, expanded, onOpen, call }) {
  const [failed, setFailed] = useFailure(media)
  const track = [titleOf(media), media.artist].filter(Boolean).join(' · ')
  return <div role="group" aria-label="简易播放器" data-action="media" data-moving={moving || undefined}
    className="bar-player" onContextMenu={e => { e.preventDefault(); call('settings-link', 'media') }}>
    <button type="button" className="bar-track" title={track + ' · 点击查看详情，拖动调整位置'}
      aria-label={'查看播放详情，' + track} aria-expanded={expanded} onClick={event => {
        playIconClick(event.currentTarget, clickMotion)
        onOpen(event)
      }}>
      <Music2 size={size} aria-hidden="true" />
      <span>{failed ? '操作未完成' : track}</span>
    </button>
    {media.source && <Transport media={media} size={size} call={call} clickMotion={clickMotion} onResult={setFailed}/>}
  </div>
}

const statuses = { Playing:'正在播放', Paused:'已暂停', Stopped:'已停止', Changing:'正在切换', Opened:'已就绪' }

export function MediaDetails({ media = {}, clickMotion, call }) {
  const [failed, setFailed] = useFailure(media)
  const source = media.source?.split(/[\\/]/).pop()?.replace(/\.exe$/i, '')
  const trackKey = JSON.stringify([media.source, media.title, media.artist, media.album])
  return <section className="panel-content media-details" aria-label="播放详情">
    <header className="quick-heading"><Music2 size={17}/><h1>播放详情</h1>
      <button type="button" aria-label="关闭" onClick={event => {
        playIconClick(event.currentTarget, clickMotion)
        call('dismiss')
      }}><X size={16}/></button>
    </header>
    <div className="media-song">
      {media.source && <Cover key={trackKey} media={media} call={call}/>}
      <div><h2>{titleOf(media)}</h2>{media.artist && <p>{media.artist}</p>}</div>
    </div>
    {media.source && <>
      <dl>
        {media.album && <><dt>专辑</dt><dd>{media.album}</dd></>}
        <dt>来源</dt><dd title={media.source}>{source}</dd>
      </dl>
      <Progress key={trackKey} media={media} call={call}/>
      <div className="media-actions">
        <span role="status">{failed ? '操作未完成' : statuses[media.status]}</span>
        <Transport media={media} size={17} call={call} clickMotion={clickMotion} onResult={setFailed}/>
      </div>
    </>}
  </section>
}
