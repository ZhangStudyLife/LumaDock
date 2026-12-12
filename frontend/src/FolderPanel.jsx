import React, { useEffect, useState } from 'react'
import { Folder, FolderPlus, Minus, Plus, X } from 'lucide-react'

export default function FolderPanel({ paths, shortcut, call }) {
  const [busy, setBusy] = useState(false)
  const [message, setMessage] = useState('')
  const [preview, setPreview] = useState(null)
  const previewPath = paths.includes(preview) ? preview : paths[0]
  async function act(action, path) {
    if (busy) return
    setBusy(true)
    setMessage('')
    try {
      const result = await call('folder-shortcut', { action, path })
      if (result?.message) setMessage(result.message)
    } catch {
      setMessage('操作未完成，请重试。')
    } finally {
      setBusy(false)
    }
  }

  useEffect(() => {
    function openByNumber(event) {
      if (event.defaultPrevented || event.isComposing || event.repeat || busy ||
          event.ctrlKey || event.altKey || event.metaKey || event.shiftKey || !/^[1-9]$/.test(event.key)) return
      const path = paths[Number(event.key) - 1]
      if (path) {
        event.preventDefault()
        act('open', path)
      }
    }
    window.addEventListener('keydown', openByNumber)
    return () => window.removeEventListener('keydown', openByNumber)
  }, [paths, busy, call])

  return <section className="panel-content folder-panel" aria-label="常用文件夹">
    <header className="folder-heading">
      <h1>常用文件夹</h1>
      {shortcut && <kbd title="打开或收起面板">{shortcut}</kbd>}
      {paths.length > 0 && <button className="folder-add" title="添加文件夹" aria-label="添加文件夹"
        disabled={busy} onClick={() => act('add')}><Plus size={16}/></button>}
      <button title="关闭" aria-label="关闭" onClick={() => call('dismiss')}><X size={15}/></button>
    </header>
    {paths.length ? <ul className="folder-list" style={{gridTemplateRows: `repeat(${Math.ceil(paths.length / 2)}, 30px)`}}>
      {paths.map((path, i) => {
        const name = path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path
        return <li key={path} onMouseEnter={() => setPreview(path)} onFocus={() => setPreview(path)}>
          <button className="folder-open" title={path} aria-label={name + '，' + path} disabled={busy}
            onClick={() => act('open',path)}>
            {i < 9 ? <kbd aria-hidden="true">{i + 1}</kbd> : <Folder size={14}/>}
            <strong>{name}</strong>
          </button>
          <button className="folder-remove" title="从列表移除" aria-label={'移除 ' + name} disabled={busy}
            onClick={() => act('remove',path)}><Minus size={13}/></button>
        </li>
      })}
    </ul> : <button className="folder-empty folder-add" disabled={busy} onClick={() => act('add')}>
      <FolderPlus size={16}/>添加文件夹
    </button>}
    {message ? <div role="status" className="folder-message" title={message}>{message}</div> :
      previewPath && <div className="folder-path" title={previewPath}><Folder size={12}/><span>{previewPath}</span></div>}
  </section>
}
