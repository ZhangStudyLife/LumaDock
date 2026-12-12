// Check the files that ship, including the two independent WebGL renderers.
// Reference: 807454213/LumaDock v0.13.5, win-x64 portable archive.
import { createHash } from 'node:crypto'
import { readFileSync, readdirSync } from 'node:fs'
import assert from 'node:assert/strict'
import { pathToFileURL } from 'node:url'
const assets = process.argv[2] ? pathToFileURL(process.argv[2] + '/') : new URL('../frontend/dist/assets/', import.meta.url)
const files = readdirSync(assets)
function asset(prefix, ext) {
  const names = files.filter(name => name.startsWith(prefix + '-') && name.endsWith(ext))
  assert.equal(names.length, 1, prefix)
  return readFileSync(new URL(names[0], assets))
}
function check(name, bytes, digest) {
  assert.equal(createHash('sha256').update(bytes).digest('hex'), digest, name)
  console.log('v0.13.5 match', name)
}
check('stylesheet', asset('index', '.css'), 'f3df8100f4f23a76acbccad1631dc85f87b5394892c851506e2de1682a1fb746')
for (const [chunk, vertex, fragment] of [
  ['index','655c244ab7ccf501775f354df686e623d04b0ac274b3386472de7c127afe5227','481c4051eecc623b95cc6b5d89a220efed27587559e43257b416b92d4ab5c44a'],
  ['runtime','691a301dc7f0e7ce66f933e144fadaa37d39b97a610721644f0a18da6e6dda37','39c65a27e6ed8e91921f5d511448d195812ea46f5bb4c144036df428d893349a']
]) {
  const shaders = asset(chunk, '.js').toString().match(/#version 300 es[^\x60]+/g)
  assert.equal(shaders?.length, 2, chunk)
  check(chunk + ' vertex', shaders[0], vertex)
  check(chunk + ' fragment', shaders[1], fragment)
}
