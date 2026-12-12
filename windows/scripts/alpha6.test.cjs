const {test}=require('node:test')
const assert=require('node:assert/strict')
const {create}=require('../hardware.cjs')
test('only the last in-flight drag result may replace displayed brightness',async()=>{
  const replies=[], published=[]
  const api=create({notify(mode, action){if(action!=='pending')published.push(api.primary().value)},factory:()=>({
    ask:()=>new Promise(resolve=>replies.push(resolve)),stop(){},
  })})
  const answer=async value=>{
    replies.shift()({items:[{primary:true,id:'pnpa',value,writable:true}]})
    await new Promise(resolve=>setImmediate(resolve))
  }
  api.run({mode:'brightness'})
  await answer(40)
  for (const value of [45,62,91]) api.run({mode:'brightness',action:'set',id:'pnpa',value})
  assert.equal(api.primary().requested,91)
  await answer(45)
  assert.equal(api.primary().requested,91)
  await answer(91)
  assert.equal(api.primary().requested,undefined)
  assert.deepEqual(published,[40,91])
  api.stop()
})
