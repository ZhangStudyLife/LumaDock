const { spawn } = require('node:child_process')
const { createInterface } = require('node:readline')
const path = require('node:path')

let onEvent = () => {}
let host = null
let waiting = []
let lastStart = 0

function reset(child) {
  if (child !== host) return
  host = null
  try { child.kill() } catch {}
  for (const done of waiting.splice(0)) done(null)
  onEvent("restart")
}

function request(command) {
  if (!host) {
    if (Date.now() - lastStart < 3000) return Promise.resolve(null)
    lastStart = Date.now()
    const child = (host = spawn(path.join(__dirname, 'native', 'WindowHost.exe'), [], {
      windowsHide: true,
      stdio: ['pipe', 'pipe', 'ignore'],
    }))
    for (const event of ['exit', 'error']) child.once(event, () => reset(child))
    child.stdin.on('error', () => reset(child))
    createInterface({ input: child.stdout }).on('line', line => {
      if (child !== host) return
      try {
        const value = JSON.parse(line)
        if(value?.event){ onEvent(value.event);return }
        waiting.shift()?.(value)
      } catch {
        reset(child)
      }
    })
  }
  const child = host
  return new Promise(resolve => {
    const timer = setTimeout(() => reset(child), 3000)
    waiting.push(value => {
      clearTimeout(timer)
      resolve(value)
    })
    child.stdin.write(command + '\n')
  })
}

module.exports = { request, subscribe:fn=>{onEvent=fn}, stop: () => host && reset(host) }
