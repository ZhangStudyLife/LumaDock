import test from 'node:test'
import assert from 'node:assert/strict'
import { installBridge } from './bridge.mjs'

function host(hash, webgl = true) {
  const messages = []
  const events = {}
  const send = json => messages.push(JSON.parse(json))
  const page = { location: { hash }, addEventListener: (key, fn) => { events[key] = fn } }
  if (hash === '#dock') {
    page.chrome = { webview: {
      postMessage: send,
      addEventListener(key, fn) { events['native-' + key] = fn },
      postMessageWithAdditionalObjects(json, files) { send(json); this.files = files },
    }}
  } else {
    page.webkit = { messageHandlers: { luma: { postMessage: send } } }
  }
  installBridge(page, () => webgl ? {} : null)
  return { page, messages, events }
}

test('WebView2 keeps replies correlated and transfers dropped files out of band', async () => {
  const { page, messages } = host('#dock')
  const ready = page.dock.call('ready')
  const files = [{ name: 'app.lnk' }]
  const drop = page.dock.drop(files)
  assert.deepEqual(messages, [
    {seq: 1, cmd: 'ready', arg: null}, {seq: 2, cmd: 'drop', arg: null},
  ])
  assert.equal(page.chrome.webview.files, files)
  page.lumaReceive({type: 'reply', seq: 2, data: false})
  page.lumaReceive({type: 'reply', seq: 1, data: 'ok'})
  assert.deepEqual(await Promise.all([ready, drop]), ['ok', false])
})

test('Finder keeps both state subscribers and audio feedback; renderer failure is reported once', () => {
  const { page, messages } = host('#finder', false)
  const log = []
  page.dock.listen(state => log.push(state.devices.volume))
  page.dock.listen(state => log.push(state.active))
  page.dock.onVolumeFeedback(value => log.push(value))
  const data = {devices: {volume: 35}, active: '桌面'}
  page.lumaReceive({type: 'state', data})
  page.lumaReceive({type: 'volume-feedback', data: 40})
  page.lumaReceive({type: 'state', data})
  assert.deepEqual(log, [35, '桌面', 40, 35, '桌面'])
  assert.deepEqual(messages, [{seq: 1, cmd: 'graphics', arg: {webgl2: false}}])
})

test('Escape in a child view returns to the control center before dismissing', () => {
  const { page, messages, events } = host('#quick')
  page.lumaReceive({type: 'state', data: {quickOpen: true, fromCenter: true}})
  assert.deepEqual(messages.shift(), {seq: 1, cmd: 'graphics', arg: {webgl2: true}})
  page.lumaReceive({type: 'escape'})
  page.lumaReceive({type: 'state', data: {quickOpen: true, fromCenter: false}})
  events.keydown({key: 'Escape', repeat: true})
  events.keydown({key: 'Escape', repeat: false})
  page.lumaReceive({type: 'state', data: {quickOpen: false}})
  page.lumaReceive({type: 'escape'})
  assert.deepEqual(messages, [
    {seq: 2, cmd: 'center-page', arg: 'controls'}, {seq: 3, cmd: 'dismiss', arg: null},
  ])
})


test('native WebView2 updates carry icons by path without resending unchanged data', () => {
  const { page, events } = host('#dock')
  let current
  page.dock.listen(data => { current = data })
  const publish = (paths, icons) => events['native-message']({
    data: {type: 'state', data: {items: paths.map(path => ({path}))}, icons},
  })
  publish(['a', 'b'], {a: 'image A'})
  assert.deepEqual(current.items.map(item => item.icon), ['image A', ''])
  publish(['b', 'a'], {b: 'image B'})
  assert.deepEqual(current.items.map(item => item.icon), ['image B', 'image A'])
  publish(['a'])
  publish(['a', 'b'])
  assert.deepEqual(current.items.map(item => item.icon), ['image A', ''])
  assert.equal(events.message, undefined)
  page.lumaReceive({type: 'state', data: {items: [{path: 'a', icon: 'legacy'}]}})
  assert.equal(current.items[0].icon, 'legacy')
})

import { iconPose, pointerSlot, bounceFrames } from './src/dock-motion.mjs'
test('Dock preserves centre scale, interpolates continuously and bounces away from its edge', () => {
  const geometry = { w: 324, h: 286, step: 62, span: 224 }
  assert.equal(pointerSlot(geometry, 100, 280, 3), 0)
  assert.equal(pointerSlot(geometry, 131, 280, 3), 0.5)
  assert.equal(pointerSlot({ ...geometry, side:true, h:324 }, 10, 131, 3), 0.5)
  assert.equal(iconPose(0,'left',52,1.7).scale, 1.7)
  for (const side of ['left','right','bottom']) {
    const a = iconPose(-.5,side,52,1.7)
    const b = iconPose(.5,side,52,1.7)
    assert.equal(a.scale,b.scale)
    assert.ok(a.scale>1 && a.scale<1.7)
    assert.equal(bounceFrames(side).at(-1).translate,bounceFrames(side)[0].translate)
  }
  assert.equal(bounceFrames('left')[1].translate, '32% 0')
  assert.equal(bounceFrames('right')[1].translate, '-32% 0')
  assert.equal(bounceFrames('bottom')[1].translate, '0 -32%')
})
