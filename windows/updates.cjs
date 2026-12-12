const repo = 'ZhangStudyLife/LumaDock'
const endpoint = 'https://api.github.com/repos/' + repo + '/releases/latest'
const releases = 'https://github.com/' + repo + '/releases'
const version = require('./package.json').version

function compare(a, b) {
  const other = b.split('.').map(Number)
  return a.split('.').map((n, i) => Number(n) - other[i]).find(Boolean) || 0
}

const stableTag = /^v\d{1,8}\.\d{1,8}\.\d{1,8}$/

async function latestFromPage(request) {
  const response = await request(releases + '/latest', {
    method: 'HEAD', redirect: 'manual', signal: AbortSignal.timeout(10000),
  })
  const location = response.headers?.get('location')
  if (response.status < 300 || response.status >= 400 || !location) throw Error('Missing release redirect')
  const page = new URL(location, releases).href
  const tag = page.split('/').pop()
  if (!stableTag.test(tag) || page !== releases + '/tag/' + tag) throw Error('Invalid release redirect')

  const info = { version: tag.slice(1), page, download: null }
  const name = 'LumaDock-' + info.version + '-win-x64.zip'
  const download = releases + '/download/' + tag + '/' + name
  try {
    const signal = AbortSignal.timeout(12000)
    const [asset, checksum] = await Promise.all([
      request(download, { method: 'HEAD', signal }),
      request(download + '.sha256', { signal }),
    ])
    const size = Number(asset.headers.get('content-length'))
    if (!asset.ok || !checksum.ok || !Number.isSafeInteger(size) || size < 1 || size > 512 * 1024 * 1024) return info
    const parts = (await checksum.text()).trim().split(/\s+/)
    if (parts.length !== 2 || parts[1] !== name || !/^[a-f0-9]{64}$/i.test(parts[0])) return info
    return { ...info, download, size, digest: 'sha256:' + parts[0].toLowerCase() }
  } catch {
    // The tag still identifies the release if its attachments are unavailable.
    return info
  }
}

async function latest(request = fetch) {
  let response
  try {
    response = await request(endpoint, {
      headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'LumaDock/' + version },
      signal: AbortSignal.timeout(10000), redirect: 'error',
    })
  } catch {
    return latestFromPage(request)
  }
  if (response.status === 403 || response.status === 429 || response.status >= 500) {
    return latestFromPage(request)
  }

  if (!response.ok) throw Error('GitHub HTTP ' + response.status)
  const release = await response.json()
  const tag = release?.tag_name
  if (release?.draft !== false || release.prerelease !== false ||
      typeof tag !== 'string' || !stableTag.test(tag)) {
    throw Error('Invalid stable release')
  }
  const latestVersion = tag.slice(1)
  const name = 'LumaDock-' + latestVersion + '-win-x64.zip'
  const ready = release.assets?.find(a => a.name === name && a.state === 'uploaded' && a.size > 0)
  // Never launch arbitrary URLs supplied by a release body or asset.
  return {
    version: latestVersion,
    digest: ready?.digest,
    size: ready?.size,
    page: releases + '/tag/' + tag,
    download: ready ? releases + '/download/' + tag + '/' + name : null,
  }
}

function create({ check = latest, enabled, notify, changed, lastNotified, current = version }) {
  const state = { current, available: null, checking: false, failed: false }
  let timer, pending, stopped = false
  function schedule(ms) {
    clearTimeout(timer)
    if (!stopped && enabled()) timer = setTimeout(() => run(), ms)
  }
  function run(manual = false) {
    if (stopped || (!manual && !enabled())) return
    if (pending) return pending
    clearTimeout(timer)
    state.checking = true
    changed()
    pending = Promise.resolve().then(check).then(result => {
      if (stopped || (!manual && !enabled())) return
      state.failed = false
      state.available = compare(result.version, current) > 0 ? result : null
      if (state.available && lastNotified !== result.version) {
        notify(result, manual)
        lastNotified = result.version
      }
      return result
    }).catch(() => { state.failed = true }).finally(() => {
      pending = null
      state.checking = false
      if (!stopped) {
        changed()
        schedule(state.failed ? 30 * 60000 : 6 * 3600000)
      }
    })
    return pending
  }
  return {
    state, run,
    start: () => schedule(15000),
    configure: () => schedule(1000),
    stop() { stopped = true; clearTimeout(timer) },
  }
}

module.exports = { create, latest, releases, compare }
