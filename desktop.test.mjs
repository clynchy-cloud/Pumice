import {JSDOM,VirtualConsole} from 'jsdom'
import {readFileSync} from 'node:fs'
import assert from 'node:assert/strict'
import {setTimeout as wait} from 'node:timers/promises'
import {cleanAppearance,defaultAppearance,onAccent} from './src/appearance.ts'
import {activeShare,estimate} from './src/quant.ts'
import {shortcutFromEvent} from './src/shortcut.ts'
import {encodeWav} from './src/speech.ts'

// Pure helpers
const press=(code,mods={},key='')=>shortcutFromEvent({code,key,ctrlKey:false,altKey:false,shiftKey:false,metaKey:false,...mods})
assert.equal(press('KeyB',{ctrlKey:true,altKey:true}),'Ctrl+Alt+B')
assert.equal(press('Digit1',{metaKey:true,shiftKey:true}),'Shift+Super+1')
assert.equal(press('ControlLeft',{ctrlKey:true}),null)
assert.equal(press('Tab',{},'Tab'),null)
assert.equal(press('KeyA',{shiftKey:true}),null)
assert.equal(press('Backspace',{},'Backspace'),'')
assert.equal(onAccent('#ffa472'),'#20170e')
assert.equal(onAccent('#1b2a8a'),'#ffffff')
assert.deepEqual(cleanAppearance(undefined),defaultAppearance)
assert.deepEqual(cleanAppearance({theme:'toString',accent:'red',font:' ',size:NaN,width:9999}),{...defaultAppearance,width:1400})
const wav=Buffer.from(encodeWav(new Float32Array([0,1,-2])))
assert.equal(wav.toString('latin1',0,4)+wav.toString('latin1',8,16),'RIFFWAVEfmt ')
assert.equal(wav.readUInt32LE(24),16000)
assert.deepEqual([wav.length,wav.readInt16LE(44),wav.readInt16LE(46),wav.readInt16LE(48)],[50,0,32767,-32767])

const html=readFileSync('dist/index.html','utf8')
const bundle=readFileSync('dist'+html.match(/src="(\/assets\/[^"]+\.js)"/)[1],'utf8')
const user=text=>({role:'user',text})
function engineCatalog(found={},gpu={vendor:'Nvidia',name:'NVIDIA GeForce RTX 4070',vram:12282},others=['basalt-ada']){
  const repos={'llama.cpp':'ggml-org/llama.cpp',basalt:'jesdga95/basalt','basalt-ada':'KurrynDev13/Basalt-Ada','basalt-ampere':'dunkman/Basalt-Ampere',strata:'Niko1221/Strata'}
  const engines=Object.entries(repos).map(([id,repo])=>({id,repo,state:'none',version:null,variant:null,path:null,active:false,configured:null,suits:id.startsWith('basalt')&&!others.includes(id)?'no':'yes',...found[id]}))
  return {gpu,variant:'cuda',others,oldDriver:false,ready:engines.some(e=>e.state!=='none'||e.configured),engines}
}
const engineReleases={
  'llama.cpp':{version:'v1.2.0',variants:[{id:'cuda',size:656026160,files:['a','b']},{id:'vulkan',size:30696248,files:['c']},{id:'cpu',size:27446602,files:['d']}]},
  basalt:{version:'v0.10.0',variants:[{id:'cuda',size:98286673,files:['e']}]},
  'basalt-ada':{version:'v0.9.0-ada.1',variants:[{id:'cuda',size:84479508,files:['f']}]},
  'basalt-ampere':{version:'v0.7.2-ampere.1',variants:[{id:'cuda',size:68524261,files:['h']}]},
  strata:{version:'v0.2.35',variants:[{id:'setup',size:104797682,files:['g']}]}
}
async function boot(workspace,mocks={},storage={},channel){
  const {window:w}=new JSDOM(html,{url:'http://tauri.localhost/',runScripts:'outside-only',pretendToBeVisual:true,virtualConsole:new VirtualConsole()})
  const app={w,log:[],streams:[],saved:null,channel:null}
  app.el=q=>w.document.querySelector(q)
  app.click=q=>app.el(q).click()
  app.change=(q,value,event='change')=>{app.el(q).value=value;app.el(q).dispatchEvent(new w.Event(event))}
  app.sent=cmd=>app.log.filter(([name])=>name===cmd).map(([,args])=>args)
  app.emit=event=>app.channel.onmessage(event===''?'':JSON.stringify(event))
  app.delta=d=>app.emit({choices:[{delta:d}]})
  app.finish=()=>{app.channel.onmessage('[DONE]');app.emit('')}
  app.vars=name=>w.document.documentElement.style.getPropertyValue(name)
  w.HTMLDialogElement.prototype.showModal??=function(){this.open=true}
  w.HTMLDialogElement.prototype.close??=function(value){
    this.open=false
    if(value!==undefined)this.returnValue=value
    this.dispatchEvent(new w.Event('close'))
  }
  if(channel){w.BroadcastChannel=channel;w.__pumiceQuick='private'}
  w.structuredClone=structuredClone
  w.__TAURI_INTERNALS__={transformCallback:()=>1,invoke:async(cmd,args)=>{
    app.log.push([cmd,structuredClone(['stream','discover_download','engine_install'].includes(cmd)?{}:args)])
    if(cmd in mocks)return mocks[cmd](args)
    switch(cmd){
      case 'connection_info':return {kind:'managed'}
      case 'workspace':return structuredClone(workspace)
      case 'engine_catalog':return engineCatalog({'basalt-ada':{state:'detected',active:true,path:'C:\\basalt-ada\\bin\\basalt.exe'}})
      case 'models':return [{file:'m.basalt',engine:'Basalt-Ada',name:'m'}]
      case 'inspect':return {attached:true,file:'m.basalt',id:'m',ram:1,vram:1}
      case 'save':app.saved=JSON.parse(JSON.stringify(args.state));return
      case 'count':return 10
      case 'stream':app.streams.push(JSON.parse(JSON.stringify(args.body)));app.channel=args.channel;return
      case 'auto_backup':return {path:null,nextMs:3_600_000}
      case 'journal_load':return null
      case 'voice_ready':return app.voice??true
      case 'stop':app.emit('');return
      case 'set_mini':case 'set_shortcut':case 'journal_save':case 'restore_backup':case 'proxy':case 'tool_cancel':return
      case 'agent_list':return []
      case 'list_backups':return [{name:'pumice-auto-1.json',at:1,size:2048},{name:'pumice-before-restore-1.json',at:0,size:10}]
    }
    throw Error('Unmocked '+cmd)
  }}
  for(const [key,value] of Object.entries(storage))w.localStorage.setItem(key,value)
  w.eval(bundle)
  await wait(40)
  return app
}
const base={revision:1,selected:'m.basalt',active:'',chats:[]}

// Tauri rejects any registered command that the permission files do not list.
{
  const handlers=readFileSync('src-tauri/src/main.rs','utf8').match(/generate_handler!\[([^\]]*)\]/)[1]
    .split(',').map(name=>name.trim().split('::').at(-1)).filter(Boolean).sort()
  const declared=[...readFileSync('src-tauri/build.rs','utf8').matchAll(/^ {12}"(\w+)",/gm)].map(m=>m[1]).sort()
  const allowed=JSON.parse(readFileSync('src-tauri/capabilities/main.json','utf8')).permissions
  assert.deepEqual(declared,handlers)
  assert.deepEqual(allowed.filter(name=>name.startsWith('allow-')).sort(),
    handlers.map(name=>'allow-'+name.replaceAll('_','-')).sort())
}

// KV notice uses existing telemetry only. No inference, inspection or save on dismissal.
{
  let pid=100
  const turns=[user('first'),{role:'assistant',text:'reply'},user('next'),{role:'assistant',text:'long',total:84000}]
  const app=await boot({...base,active:'big',chats:[{id:'big',draft:'',files:[],turns}]},{
    inspect:()=>({attached:true,file:'m.basalt',id:'m',pid,ram:1,vram:1})
  })
  const notice=app.el('#kvNotice')
  assert.equal(notice.hidden,false)
  assert.equal(app.el('#kvCompact').disabled,false)
  assert.equal(app.sent('stream').length,0)
  assert.equal(app.sent('count').length,0)
  const n=app.log.length
  app.click('#kvDismiss')
  app.w.document.dispatchEvent(new app.w.Event('enginechange'))
  assert.equal(notice.hidden,true)
  assert.equal(app.log.length,n)
  app.change('#draft','more','input')
  app.click('#send')
  await wait(20)
  assert.equal(notice.hidden,true)
  app.delta({content:'answer'})
  app.emit({usage:{total_tokens:84000,completion_tokens:5},timings:{prompt_per_second:6000,predicted_per_second:17}})
  app.finish()
  await wait(20)
  assert.equal(notice.hidden,true)
  pid++
  app.w.document.dispatchEvent(new app.w.Event('visibilitychange'))
  await wait(15)
  assert.equal(notice.hidden,false)
  assert.equal(app.el('#kvCost').textContent,'~84K tokens · est. ~14s prefill')
  app.click('#kvNew')
  assert.equal(notice.hidden,true)
  app.w.close()
}

// Update checks must be local opt-in, even when importing a workspace.
{
  const offer={version:'1.2.3',notes:'<img src=x> Release notes',portable:false}
  const mocks={check_update:()=>offer,install_update:()=>{throw Error('Signature rejected')}}
  const a=await boot({...base,checkUpdates:true},mocks)
  assert.equal(a.sent('check_update').length,0)
  a.click('#checkNow')
  await wait(10)
  assert.equal(a.el('#checkUpdates').checked,false)
  assert.match(a.el('#updateTitle').textContent,/1\.2\.3/)
  assert.equal(a.el('#updateNotes').textContent,offer.notes)
  assert.equal(a.el('#updateNotes img'),null)
  assert.equal(a.sent('install_update').length,0)
  a.click('#installUpdate')
  await wait(10)
  assert.equal(a.sent('install_update')[0].version,offer.version)
  assert.match(a.el('#updateAction').textContent,/Signature rejected/)
  assert.equal(a.el('#updateProgress').open,false)
  a.click('#checkUpdates')
  await wait(10)
  assert.equal(a.w.localStorage.getItem('pumice.updates.enabled'),'yes')
  assert.equal(a.sent('check_update').length,2)
  a.w.close()
  const consent={'pumice.updates.enabled':'yes'}
  const b=await boot(base,mocks,{...consent,'pumice.updates.lastCheck':String(Date.now())})
  assert.equal(b.sent('check_update').length,0)
  b.w.close()
  const c=await boot(base,{check_update:()=>({...offer,portable:true})},consent)
  assert.equal(c.sent('check_update').length,1)
  assert.equal(c.el('#installUpdate').hidden,true)
  c.click('#dismissUpdate')
  assert.equal(c.el('#updateBanner').hidden,true)
  c.w.close()
  const d=await boot(base,{check_update:()=>{throw Error('Updates are not configured for this build.')}})
  d.click('#checkNow')
  await wait(10)
  assert.match(d.el('#updateStatus').textContent,/not configured/)
  assert.equal(d.el('#updateBanner').hidden,true)
  d.w.close()
}

// Closing without a running engine must flush a pending draft before exiting.
{
  const app=await boot(base,{quit:()=>{}})
  app.change('#draft','draft survives exit','input')
  app.w.dispatchEvent(new app.w.Event('pumice-flush'))
  await wait(30)
  assert.equal(app.saved.chats[0].draft,'draft survives exit')
  assert.ok(app.log.findIndex(([k])=>k==='save')<app.log.findIndex(([k])=>k==='quit'))
  app.w.close()
}

// The setup window appears only when there is no engine at all, and leads to a first model.
{
  const idle={inspect:()=>({file:null,id:null,ram:1,vram:1}),models:()=>[],probe:()=>[],engine_release:({engine})=>engineReleases[engine]}
  let found={},channel,done
  const app=await boot(base,{...idle,
    connection_info:()=>({kind:'managed',first:true}),
    engine_catalog:()=>engineCatalog(found),
    engine_install:args=>{channel=args.channel;return new Promise((resolve,reject)=>{done={resolve,reject}})},
    discover_cancel:()=>done.reject('Cancelled. Nothing was changed.'),
    engine_link:()=>{},discover_search:()=>[],configure:()=>{}
  })
  const {w,el,click}=app
  const card=id=>el(`#welcome [data-engine="${id}"]`)
  const button=(host,label)=>[...host.querySelectorAll('button')].find(b=>b.textContent.includes(label))
  await wait(20)
  assert.ok(el('#welcome').open)
  assert.equal(el('#preferences').hidden,true)
  assert.equal(el('#welcomeGpu').textContent,'NVIDIA RTX 4070 · 12 GB VRAM')
  assert.match(card('llama.cpp').textContent,/Best for beginners \(works with Discover models\)/)
  assert.match(card('llama.cpp').textContent,/Recommended/)
  assert.equal(el('#welcome details').open,false)
  // Name, license, source and size of each engine are visible before anything downloads.
  for(const [id,repo] of [['llama.cpp','ggml-org/llama.cpp'],['basalt','jesdga95/basalt'],['basalt-ada','KurrynDev13/Basalt-Ada'],['basalt-ampere','dunkman/Basalt-Ampere'],['strata','Niko1221/Strata']]){
    assert.ok(card(id).textContent.includes('github.com/'+repo),id)
    assert.ok(button(card(id),'MIT License')&&/[\d.]+ MiB/.test(card(id).querySelector('.engineActions').textContent),id)
    assert.ok(card(id).querySelector('.engineHead strong').dataset.tooltip.length>60,id)
  }
  button(card('llama.cpp'),'github.com').click()
  assert.deepEqual(app.sent('engine_link'),[{target:'llama.cpp:repo'}])
  assert.match(button(card('llama.cpp'),'CUDA').dataset.tooltip,/Fastest on NVIDIA/)
  assert.match(button(card('llama.cpp'),'Vulkan').dataset.tooltip,/small download/)
  assert.equal(app.sent('engine_install').length,0)
  const silent=()=>[...w.document.querySelectorAll('#welcome :is(button,summary):not(#welcomeClose)')].filter(b=>!b.closest('[data-tooltip]')).map(b=>b.outerHTML)
  assert.deepEqual(silent(),[])

  // Progress, then Cancel, which is not shown as an error.
  button(card('llama.cpp'),'Install').click()
  await wait(5)
  assert.match(card('llama.cpp').textContent,/Connecting/)
  channel.onmessage({stage:'download',done:42*2**20,total:100*2**20,speed:18.4e6,file:2,files:2})
  assert.equal(card('llama.cpp').querySelector('.engineJob small').textContent,'Downloading file 2 of 2… 42% · 42.0 of 100.0 MiB · 18.4 MB/s')
  assert.equal(card('llama.cpp').querySelector('progress').value,0.42)
  channel.onmessage({stage:'verify'})
  assert.match(card('llama.cpp').textContent,/Verifying SHA-256…/)
  assert.equal(card('llama.cpp').querySelector('progress').hasAttribute('value'),false)
  button(card('llama.cpp'),'Cancel').click()
  await wait(20)
  assert.equal(app.sent('discover_cancel').length,1)
  assert.equal(card('llama.cpp').querySelector('.engineProblem'),null)

  // A failure says what to do next, right there.
  button(card('llama.cpp'),'Install').click()
  await wait(5)
  done.reject('GitHub is limiting requests from your connection.')
  await wait(20)
  assert.match(card('llama.cpp').querySelector('.engineProblem').textContent,/limiting/)
  button(card('llama.cpp'),'Open GitHub Releases').click()
  assert.deepEqual(app.sent('engine_link').at(-1),{target:'llama.cpp:releases'})
  button(card('llama.cpp'),'Try again').click()
  await wait(10)

  button(card('llama.cpp'),'Install').click()
  await wait(5)
  const path='D:\\Pumice\\data\\engines\\llama.cpp\\llama-server.exe'
  found={'llama.cpp':{state:'managed',active:true,version:'v1.2.0',variant:'cuda',path,configured:path}}
  done.resolve({version:'v1.2.0',active:true,issues:[],paths:{llamaBinary:path}})
  await wait(30)
  assert.equal(el('#welcomeEngine').hidden,true)
  assert.match(el('#welcomeDone').textContent,/llama\.cpp is installed and ready/)
  assert.deepEqual(silent(),[])
  assert.ok(button(el('#welcomeNext'),'Pick existing GGUF folder'))
  // The connection form learned the path, so saving it later keeps the engine.
  assert.equal(el('#localPaths input[name=llamaBinary]').value,path)
  button(el('#welcomeNext'),'Browse Models').click()
  await wait(20)
  assert.deepEqual([el('#welcome').open,el('#discover').open],[false,true])
  w.close()

  // Nothing to set up, so no window: an engine is installed, one is configured, or a server answers.
  const path2='C:\\mine\\llama-server.exe'
  for(const mocks of [
    {engine_catalog:()=>engineCatalog({strata:{state:'detected',path:'C:\\s'}})},
    {engine_catalog:()=>engineCatalog({'llama.cpp':{configured:path2}})},
    {engine_catalog:()=>engineCatalog(),probe:()=>[{kind:'ollama',url:'http://127.0.0.1:11434'}]},
    {engine_catalog:()=>engineCatalog(),connection_info:()=>({kind:'ollama',url:'http://127.0.0.1:11434'})},
    {engine_catalog:()=>{throw Error('unavailable')}}
  ]){
    const b=await boot(base,{...idle,...mocks})
    assert.equal(b.el('#welcome').open,false)
    assert.equal(b.sent('engine_release').length,0)
    b.w.close()
  }
  // The manual route opens the paths, and the window does not return.
  const c=await boot(base,{...idle,engine_catalog:()=>engineCatalog()})
  assert.ok(c.el('#welcome').open)
  c.click('#welcomeManual')
  assert.deepEqual([c.el('#welcome').open,c.el('#pageEngine').hidden,c.el('#managedFields details').open],[false,false,true])
  assert.equal(c.w.localStorage.getItem('pumice.welcome.dismissed'),'yes')
  c.w.close()
  const d=await boot(base,{...idle,engine_catalog:()=>engineCatalog()},{'pumice.welcome.dismissed':'yes'})
  assert.equal(d.el('#welcome').open,false)
  d.w.close()
}

// An RTX 30-series card is offered Basalt-Ampere, and the other editions say which card they need.
{
  let path=null
  const own='D:\\data\\engines\\basalt-ampere\\bin\\basalt.exe'
  const app=await boot(base,{
    engine_catalog:()=>engineCatalog(path?{'basalt-ampere':{state:'managed',version:'v0.7.2-ampere.1',variant:'cuda',path,active:true,configured:path}}:{},
      {vendor:'Nvidia',name:'NVIDIA GeForce RTX 3090',vram:24576},['basalt-ampere']),
    engine_release:({engine})=>engineReleases[engine],
    engine_install:()=>{path=own;return {version:'v0.7.2-ampere.1',active:true,issues:[],paths:{basalt:own}}},
    models:()=>[{file:'m.basalt',engine:path?'Basalt-Ampere':'Basalt',name:'m'}]
  })
  const {el,click}=app,card=id=>el(`#engineList [data-engine="${id}"]`)
  click('#options')
  el('#engineManager').open=true
  await wait(40)
  assert.match(card('basalt-ampere').textContent,/Suits this PC.*Recommended.*Basalt for RTX 30-series \(Ampere\) cards\. Uses \.basalt model packs \(non-FP8\)\./)
  assert.match(card('llama.cpp').textContent,/Recommended/)
  assert.match(card('basalt').textContent,/Needs RTX 50-series/)
  assert.match(card('basalt-ada').textContent,/Needs RTX 40-series/)
  for(const id of ['basalt','basalt-ada','strata'])assert.doesNotMatch(card(id).textContent,/Recommended/)
  assert.match(card('basalt-ampere').querySelector('.engineHead strong').dataset.tooltip,/without hardware FP8 \(hc_fp8 or mxfp8/)
  ;[...card('basalt-ampere').querySelectorAll('button')].find(b=>b.textContent.startsWith('Install')).click()
  await wait(30)
  assert.equal(el('#localPaths input[name=basalt]').value,own)
  assert.match(card('basalt-ampere').textContent,/In use.*Up to date|Up to date.*In use/)
  assert.equal(el('#catalog .pills').firstChild.textContent,'Basalt-Ampere')
  app.w.close()
}

// The engine list in Settings shows each state with its actions, and asks before uninstalling.
{
  const own='C:\\mine\\llama-server.exe',copy='D:\\data\\engines\\llama.cpp\\llama-server.exe',ada='D:\\data\\engines\\basalt-ada\\bin\\basalt.exe'
  const app=await boot(base,{
    engine_catalog:()=>engineCatalog({
      'llama.cpp':{state:'managed',version:'v1.1.0',variant:'cuda',path:copy,configured:own},
      'basalt-ada':{state:'managed',version:'v0.9.0-ada.1',variant:'cuda',path:ada,active:true,configured:ada},
      strata:{state:'detected',version:'0.2.35',path:'C:\\strata\\strata.cmd'}
    }),
    engine_release:({engine})=>{if(engine==='basalt')throw 'Could not reach GitHub. Check your internet connection and try again.';return engineReleases[engine]},
    engine_use:()=>({paths:{llamaBinary:copy},restart:false}),engine_remove:()=>({paths:{basalt:null}}),
    engine_check:()=>[{title:'Add NVIDIA’s CUDA 13 math library',detail:'Install it.',link:'cuda',raw:'cuBLAS 13 did not load'}],
    engine_link:()=>{}
  })
  const {w,el,click}=app
  const card=id=>el(`#engineList [data-engine="${id}"]`),labels=id=>[...card(id).querySelectorAll('.engineActions button')].map(b=>b.textContent)
  const press=(id,label)=>[...card(id).querySelectorAll('button')].find(b=>b.textContent.includes(label)).click()
  click('#options')
  await wait(20)
  assert.equal(app.sent('engine_release').length,0,'Settings contacts GitHub only when the list opens')
  el('#engineManager').open=true
  await wait(40)
  assert.equal(app.sent('engine_release').length,5)
  assert.match(card('llama.cpp').textContent,/v1\.1\.0 · CUDA.*v1\.2\.0 available.*Installed \(Managed\)/)
  assert.match(card('basalt-ada').textContent,/Up to date/)
  assert.deepEqual(labels('llama.cpp'),['Update · 625.6 MiB','Use','Uninstall'])
  assert.match(card('basalt-ada').textContent,/In use/)
  assert.deepEqual(labels('basalt-ada'),['Uninstall'])
  assert.match(card('strata').textContent,/Detected/)
  assert.deepEqual(labels('strata'),['Use'])
  assert.match(card('basalt-ampere').textContent,/For RTX 30-series/)
  assert.doesNotMatch(card('basalt-ampere').textContent,/Recommended|Suits this PC/)
  assert.match(card('basalt').textContent,/Not installed.*Needs RTX 50-series.*Could not reach GitHub/s)
  assert.equal(el('#advancedPaths').closest('details').querySelectorAll('input').length,7)
  const silent=[...w.document.querySelectorAll('#engineManager :is(button,summary)')].filter(b=>!b.closest('[data-tooltip]'))
  assert.deepEqual(silent.map(b=>b.outerHTML),[])
  for(const kind of ['ok','quant','size'])assert.ok(el(`#engineList .pill[data-kind=${kind}]`).dataset.tooltip)
  // Your own path changes only when you press Use.
  assert.equal(app.sent('engine_use').length,0)
  press('llama.cpp','Use')
  await wait(20)
  assert.deepEqual(app.sent('engine_use'),[{engine:'llama.cpp'}])
  assert.ok(el('#toasts').textContent.includes(own))
  press('basalt-ada','Uninstall')
  await wait(5)
  assert.ok(el('#action').open&&el('#action p').textContent.includes('engines\\basalt-ada and'))
  el('#action').close('cancel')
  await wait(10)
  assert.equal(app.sent('engine_remove').length,0)
  press('basalt-ada','Uninstall')
  await wait(5)
  el('#action').close('ok')
  await wait(20)
  assert.deepEqual(app.sent('engine_remove'),[{engine:'basalt-ada'}])
  // The shared tooltip explains the terms.
  card('strata').querySelector('.engineHead strong').dispatchEvent(new w.MouseEvent('mouseover',{bubbles:true}))
  await wait(250)
  assert.match(el('#settingTip').textContent,/far bigger than your graphics memory/)
  w.close()
}

// Closing with a model loaded asks, hides or unloads, as chosen in Settings. Without one it never asks.
{
  const close=async(app,event='pumice-close')=>{app.w.dispatchEvent(new app.w.Event(event));await wait(30)}
  const mocks={quit:()=>{},hide_window:()=>{},show_window:()=>{},
    inspect:()=>({attached:true,file:'m.basalt',id:'qwen',ram:1,vram:10429,vramTotal:12282})}
  const app=await boot(base,mocks)
  const {el,click}=app
  assert.equal(el('#closeBehavior').value,'ask')
  assert.match(el('#closeBehavior+.choiceGrid').dataset.tooltip,/VRAM/)
  assert.equal(new Set([...el('#closeBehavior+.choiceGrid').children].map(b=>b.dataset.tooltip)).size,3)
  await close(app)
  assert.ok(el('#quit').open)
  assert.equal(app.sent('show_window').length,1)
  assert.equal(el('#quitTitle').textContent,'Model still using GPU')
  assert.match(el('#quitHint').textContent,/qwen is loaded, and about 10\.2 GB/)
  assert.equal(el('#quitRemember').checked,false)
  click('#quitCancel')
  assert.deepEqual([el('#quit').open,app.sent('quit').length,app.sent('hide_window').length],[false,0,0])
  // Without the checkbox, the choice applies once.
  await close(app)
  click('#quitTray')
  await wait(20)
  assert.deepEqual([el('#quit').open,app.sent('hide_window').length,app.sent('quit').length],[false,1,0])
  assert.equal(el('#closeBehavior').value,'ask')
  await close(app)
  click('#quitRemember')
  click('#quitTray')
  await wait(20)
  assert.equal(app.saved.closeBehavior,'tray')
  assert.equal(el('#closeBehavior+.choiceGrid [aria-pressed=true]').textContent,'Hide to tray (keep model loaded)')
  await close(app)
  assert.deepEqual([el('#quit').open,app.sent('hide_window').length],[false,3])
  // Changing it in Settings takes effect at once.
  el('#closeBehavior+.choiceGrid').lastChild.click()
  await wait(10)
  assert.equal(app.saved.closeBehavior,'unload_quit')
  app.w.close()

  // Unload and quit stops a running reply and saves it first, and offers no choices meanwhile.
  const b=await boot({...base,closeBehavior:'unload_quit'},{...mocks,quit:()=>new Promise(()=>{})})
  b.change('#draft','hello','input')
  b.click('#send')
  await wait(20)
  b.delta({content:'partial'})
  await close(b)
  await wait(100)
  assert.deepEqual(b.sent('quit'),[{keep:false}])
  assert.equal(b.sent('hide_window').length,0)
  assert.equal(b.saved.chats[0].turns.at(-1).text,'partial')
  assert.ok(b.el('#quit').hasAttribute('data-quitting'))
  b.w.close()

  // Remembering Unload and Quit saves the setting before Pumice goes.
  const c=await boot({...base,closeBehavior:'nonsense'},mocks)
  await close(c)
  c.click('#quitRemember')
  c.click('#quitUnload')
  await wait(30)
  assert.equal(c.saved.closeBehavior,'unload_quit')
  assert.ok(c.log.findLastIndex(([k])=>k==='save')<c.log.findIndex(([k])=>k==='quit'))
  c.w.close()

  const d=await boot(base,{...mocks,inspect:()=>({file:null,id:null,ram:1,vram:1})})
  d.w.HTMLDialogElement.prototype.showModal=()=>assert.fail('No dialog without a model')
  await close(d,'pumice-flush')
  assert.deepEqual(d.sent('quit'),[{keep:true}])
  d.w.close()
}

// Unload from the tray ends Pumice only if its window is still hidden and the engine let go.
{
  for(const [hidden,fails] of [[true,false],[false,false],[true,true]]){
    const app=await boot(base,{quit:()=>{},show_window:()=>{},control:()=>{if(fails)throw Error('Server did not release the current model')}})
    Object.defineProperty(app.w.document,'hidden',{value:hidden})
    app.w.dispatchEvent(new app.w.Event('pumice-unload'))
    await wait(30)
    assert.deepEqual(app.sent('control'),[{file:null}])
    assert.deepEqual(app.sent('quit'),hidden&&!fails?[{keep:true}]:[])
    assert.equal(app.sent('show_window').length,fails?1:0)
    assert.equal(/did not release/.test(app.el('#engineError').textContent),fails)
    app.w.close()
  }
}
{
  // A running reply is stopped and saved before the engine is told to unload.
  const app=await boot(base,{quit:()=>{},show_window:()=>{},control:()=>{}})
  app.change('#draft','hello','input')
  app.click('#send')
  await wait(20)
  app.delta({content:'partial'})
  app.w.dispatchEvent(new app.w.Event('pumice-unload'))
  await wait(120)
  const order=app.log.map(([name])=>name)
  assert.ok(order.indexOf('stop')>0&&order.indexOf('stop')<order.indexOf('control'))
  assert.equal(app.saved.chats[0].turns.at(-1).text,'partial')
  app.w.close()
}

// Loading metadata must not read an inactive conversation until it is opened.
{
  const chats=[{id:'lazy',_lazy:true,title:'Archived draft',_preview:'snippet'}]
  const app=await boot({...base,chats},{
    load_chat:({chatId})=>({id:chatId,draft:'restored from disk',turns:[],files:[]}),
    save:()=>true,
    inspect:()=>({attached:true,file:'m.basalt',id:'m',ram:null,vram:null,context:8192,
      caps:{basalt:false,count:false,reasoning:false,topK:false,unload:false}})
  })
  assert.equal(app.sent('load_chat').length,0)
  assert.ok(app.el('#effort').parentElement.hidden)
  assert.ok(app.el('#topK').parentElement.hidden)
  assert.ok(app.el('#unload').hidden)
  assert.match(app.el('#usage').textContent,/8K/)
  const pick=()=>[...app.w.document.querySelectorAll('nav button')].find(b=>b.textContent.includes('Archived draft')).click()
  pick()
  await wait(25)
  assert.equal(app.el('#draft').value,'restored from disk')
  app.click('#new')
  await wait(25)
  pick()
  await wait(25)
  assert.equal(app.sent('load_chat').length,2)
  app.w.close()
}

// Missing status fields and the source of the memory reading are visible.
{
  let status={attached:true,file:'m.basalt',id:'m',ram:1,vram:10345,vramTotal:12282,vramSource:'engine',kvCapacity:131072,missing:['context','vision'],caps:{basalt:true}}
  const app=await boot(base,{inspect:()=>structuredClone(status)})
  const poll=async()=>{app.w.document.dispatchEvent(new app.w.Event('visibilitychange'));await wait(15)}
  const notice=app.el('#engineNotice')
  assert.equal(notice.hidden,false)
  assert.equal(notice.textContent,'Context assumed')
  assert.match(notice.title,/Using 131,072 tokens/)
  assert.match(app.el('#vram').dataset.tooltip,/10345 \/ 12282 MiB, from the engine\nKV cache capacity: 131,072/)
  status={...status,context:65536,missing:[],caps:{basalt:true,vision:true}}
  await poll()
  assert.equal(notice.hidden,true)
  assert.match(app.el('#usage').textContent,/64K/)
  // One failed poll keeps the limit the engine already gave.
  status={...status,context:undefined,missing:['context','vision'],caps:{basalt:true,vision:null}}
  await poll()
  assert.equal(notice.hidden,true)
  assert.match(app.el('#usage').textContent,/64K/)
  // A switch seen by a poll blocks sending but keeps the gauges moving.
  status={busy:true,file:null,id:null,ram:1,vram:2048,vramTotal:12282}
  await poll()
  assert.equal(app.el('#phase').textContent,'Switching…')
  assert.equal(app.el('#vram').textContent,'VRAM 2.0G')
  assert.equal(app.el('#engineError').hidden,true)
  status={file:null,id:null,ram:1,vram:null,vramTotal:null}
  await poll()
  assert.match(app.el('#vram').dataset.tooltip,/No GPU memory reading/)
  app.w.close()
}

// Compacting a branched chat asks first, archives every branch and reports a refused trim.
{
  const turn=(id,parentId,role,text,total)=>[id,{id,parentId,turn:{role,text,...(total?{total}:{})}}]
  const nodes=Object.fromEntries([
    turn('u1',null,'user','one'),turn('a1','u1','assistant','first'),turn('b1','u1','assistant','other branch'),
    turn('u2','a1','user','two'),turn('a2','u2','assistant','second'),turn('u3','a2','user','three'),turn('a3','u3','assistant','third',120000)
  ])
  const chat={id:'c',draft:'',files:[],turns:['u1','a1','u2','a2','u3','a3'].map(id=>nodes[id].turn),nodes,rootIds:['u1'],
    activeChild:{__root__:'u1',u1:'a1',a1:'u2',u2:'a2',a2:'u3',u3:'a3'},leafId:'a3'}
  const archived=[]
  const app=await boot({...base,active:'c',chats:[chat],autoCompact:true},{
    archive_compaction:({archive})=>{archived.push(archive);return 'archive.json'},
    proxy:()=>{throw Error('Engine HTTP 409 Conflict: Request rejected')}
  })
  const reply=async total=>{
    app.change('#draft','more','input')
    app.click('#send')
    await wait(20)
    app.delta({content:'answer'})
    app.emit({usage:{total_tokens:total,completion_tokens:5}})
    app.finish()
    await wait(30)
  }
  const dialog=app.el('#action')
  const sent=app.streams.length
  await reply(121000)
  assert.equal(dialog.open,true)
  assert.match(dialog.textContent,/has 2 branches/)
  assert.match(dialog.textContent,/full copy is archived/)
  app.click('#action button')
  await wait(15)
  await reply(122000)
  assert.equal(dialog.open,false,'Declining applies for the rest of the session')
  assert.equal(app.streams.length,sent+2)
  assert.equal(archived.length,0)
  app.click('#compact')
  await wait(15)
  assert.equal(dialog.open,true)
  dialog.close('ok')
  await wait(25)
  app.delta({content:'Summary'})
  app.finish()
  await wait(40)
  assert.equal(archived.length,1)
  assert.ok(Object.values(archived[0].tree.nodes).some(n=>n.turn.text==='other branch'))
  assert.equal(app.saved.chats[0].summary,'Summary')
  assert.match(app.el('#toasts').textContent,/Engine cache not trimmed.*engine is busy/)
  app.w.close()
}

// A failed project search is reported and the message still goes out.
{
  const project={id:'kb',name:'Docs',instructions:'',docs:[{id:'d',name:'a.md'}]}
  let search=()=>{throw Error('Index unreadable')}
  const app=await boot({...base,active:'c',chats:[{id:'c',draft:'',files:[],turns:[],projectId:'kb'}]},{
    kb_list:()=>[project],kb_search:()=>search()
  })
  const ask=async()=>{
    app.change('#draft','question','input')
    app.click('#send')
    await wait(25)
    app.delta({content:'answer'})
    app.finish()
    await wait(25)
  }
  await ask()
  assert.match(app.el('#toasts').textContent,/Project search failed.*Index unreadable/)
  assert.equal(app.streams.length,1)
  search=()=>({hits:[],latencyMs:1,chunkCount:1,indexBytes:1,warning:'Endpoint offline. Using CPU search.'})
  await ask()
  await ask()
  assert.equal(app.el('#toasts').textContent.split('Project search limited').length,2,'Repeated fallback is announced once')
  app.w.close()
}

// Discover lists one entry per model, so a split model has several shards.
const variant=(quant,size,more={})=>({
  key:quant,quant,size,path:`m-${quant}.gguf`,shards:[`m-${quant}.gguf`],urls:['https://huggingface.co/a/m/'+quant],expected:1,
  complete:true,auxiliary:false,fit:'gpu',recommended:false,done:0,installed:false,folder:'D:\\gguf',...more
})
const repository=(id,more={})=>({id,author:id.split('/')[0],downloads:42,likes:2,updated:'2026-01-02T00:00:00.000Z',...more})

// A GGUF model without llama.cpp leads to a one-click install, then loads. No setting names are shown.
{
  const file='m-Q4_K_M.gguf',idle={file:null,id:null,ram:1,vram:1},path='D:\\data\\engines\\llama.cpp\\llama-server.exe'
  async function start(more={}){
    const s={installed:false,loaded:false}
    s.app=await boot({...base,selected:''},{
      inspect:()=>s.loaded?{file,id:'m',ram:1,vram:1}:idle,
      models:()=>[{file,engine:'llama.cpp',name:file,local:true,size:2**30}],
      control:()=>{if(!s.installed)throw 'llama.cpp is needed to run GGUF models. Install it in Settings › Engine.';s.loaded=true},
      engine_catalog:()=>engineCatalog(s.installed?{'llama.cpp':{state:'managed',active:true,version:'v1.2.0',variant:'cuda',path,configured:path}}:{}),
      engine_release:({engine})=>engineReleases[engine],
      engine_install:()=>new Promise((resolve,reject)=>{s.done={resolve,reject}}),
      ...more
    })
    for(let i=0;i<100&&!s.app.el('.modelOption');i++)await wait(10)
    s.button=label=>[...s.app.w.document.querySelectorAll('#needBody button')].find(b=>b.textContent.includes(label))
    return s
  }
  const s=await start(),{el,click,sent,w}=s.app
  click('.modelOption')
  await wait(30)
  assert.ok(el('#needEngine').open)
  assert.equal(el('#needTitle').textContent,'llama.cpp is needed to run GGUF models')
  assert.equal(el('#engineError').hidden,true)
  assert.doesNotMatch(w.document.body.textContent,/llamaBinary|ggufDir|basaltBinary|strataData/)
  assert.match(el('#needBody').textContent,/CUDA build suits NVIDIA RTX 4070/)
  assert.ok([...w.document.querySelectorAll('#needBody button')].every(b=>b.dataset.tooltip))
  // A failed install stays here with a way forward.
  s.button('Install llama.cpp (Recommended) · 625.6 MiB').click()
  await wait(5)
  assert.equal(s.button('Install llama.cpp'),undefined)
  assert.ok(el('#needBody progress'))
  s.done.reject('Could not reach GitHub.')
  await wait(20)
  assert.match(el('#needBody .engineProblem').textContent,/Could not reach GitHub/)
  s.button('Install llama.cpp').click()
  await wait(5)
  s.installed=true
  s.done.resolve({version:'v1.2.0',active:true,issues:[],paths:{llamaBinary:path}})
  await wait(60)
  assert.equal(el('#needEngine').open,false)
  assert.equal(sent('engine_install').length,2)
  assert.deepEqual(sent('control'),[{file},{file}])
  assert.equal(el('#phase').textContent,'Ready')
  w.close()

  // The other way out opens the engine list. Closing the window loads nothing later.
  const b=await start()
  b.app.click('.modelOption')
  await wait(30)
  b.button('Open Engine Settings').click()
  await wait(20)
  assert.deepEqual([b.app.el('#needEngine').open,b.app.el('#pageEngine').hidden,b.app.el('#preferences').hidden,b.app.el('#engineManager').open],[false,false,false,true])
  b.app.click('.modelOption')
  await wait(30)
  b.button('Install llama.cpp').click()
  await wait(5)
  b.app.click('#needClose')
  b.installed=true
  b.done.resolve({version:'v1.2.0',active:true,issues:[],paths:{llamaBinary:path}})
  await wait(40)
  assert.equal(b.app.sent('control').length,2)
  b.app.w.close()

  // A finished Discover download asks too, unless a server or an engine is set up already.
  for(const [more,asks] of [[{},true],[{connection_info:()=>({kind:'ollama',url:'http://127.0.0.1:11434'})},false],
    [{engine_catalog:()=>engineCatalog({'llama.cpp':{state:'detected',path}})},false]]){
    const d=await start({discover_search:()=>[repository('a/m')],discover_files:()=>({gpu:1,ram:1,files:[variant('Q4_K_M',5)]}),discover_download:()=>({verified:true}),...more})
    d.app.click('#discoverOpen')
    await wait(10)
    d.app.click('#hubResults button')
    await wait(10)
    d.app.click('#hubDownload')
    await wait(40)
    assert.equal(d.app.el('#needEngine').open??false,asks)
    d.app.w.close()
  }
}

// Only local models expose removal. Both entry points require the same confirmation.
{
  let exists=true
  const file='m-Q4_0-00001-of-00002.gguf',path='D:\\Models\\'+file
  const app=await boot(base,{
    models:()=>[
      {name:'server.gguf',file:'remote.gguf',engine:'HTTP'},
      {name:'Profile',file:'launch/profile.json',engine:'Strata'},
      ...(exists?[{name:'Local',engine:'llama.cpp',file,local:true,size:2**30,shards:2,found:2}]:[])
    ],
    cancel_model_delete:()=>{},
    model_delete_info:()=>({file,path,size:2**30,files:[{path,size:1},{path:path.replace('00001-','00002-'),size:2}],parts:[{path:path+'.part',size:123}]}),
    delete_model:()=>{exists=false;return {freed:2**30+123,warnings:[]}},
    discover_search:()=>[repository('author/test')],
    discover_files:()=>({gpu:1,ram:2,files:[variant('Q4_0',2**30,{installed:true,done:2**30,expected:2,shards:[file,file.replace('00001-','00002-')]})]})
  })
  const {click,el,w}=app
  assert.equal(w.document.querySelectorAll('#catalog .uninstall').length,1)
  click('#catalog .uninstall')
  await wait(15)
  assert.equal(el('#removeModel').open,true)
  assert.equal(app.sent('control').length,0)
  assert.equal(el('#removeName').textContent,file)
  assert.match(el('#removePath').textContent,/00001-of-00002\.gguf\n.*00002-of-00002\.gguf/)
  assert.equal(el('#removeSize').textContent,'1.0 GiB in 2 files')
  assert.match(el('#removeParts').textContent,/00001-of-00002\.gguf\.part/)
  click('#removeCancel')
  await wait(20)
  assert.equal(app.sent('cancel_model_delete').length,1)
  assert.equal(app.sent('delete_model').length,0)
  click('#discoverOpen')
  await wait(15)
  click('#hubResults button')
  await wait(15)
  assert.equal(el('#hubRemove').hidden,false)
  assert.equal(el('#hubDownload').hidden,true)
  assert.match(el('#hubFiles').textContent,/Already downloaded/)
  click('#hubRemove')
  await wait(15)
  assert.equal(el('#removeModel').open,true)
  assert.equal(app.sent('delete_model').length,0)
  click('#removeConfirm')
  await wait(30)
  assert.deepEqual(app.sent('delete_model'),[{file}])
  assert.equal(el('#hubRemove').hidden,true)
  assert.equal(el('#hubDownload').hidden,false)
  assert.equal(el('#hubDownloadLabel').textContent,'Download')
  assert.equal(el('#catalog .uninstall'),null)
  assert.match(el('#toasts').textContent,/Freed 1\.0 GiB/)
  w.close()
}

// External files and local Strata weights require their own explicit confirmation.
for(const [file,engine,warning] of [['scan/abc/m.gguf','llama.cpp',/Other apps/],['launch/a.json','Strata',/shared weights/]]){
  const path='D:\\Models\\m.gguf'
  const app=await boot(base,{
    models:()=>[{name:'Example',file,engine,local:true}],
    model_delete_info:()=>({file:'Example',path,size:100,files:[{path,size:100}],parts:[]}),
    cancel_model_delete:()=>{}
  })
  app.click('#catalog .uninstall')
  await wait(15)
  assert.deepEqual(app.sent('model_delete_info'),[{file}])
  assert.match(app.el('#removeWarning').textContent,warning)
  assert.equal(app.el('#removePath').textContent,path)
  app.click('#removeCancel')
  await wait(15)
  assert.equal(app.sent('delete_model').length,0)
  app.w.close()
}

// Every sort tab and filter asks Hugging Face again. A slow older answer never replaces a newer one.
{
  const waiting=[]
  const app=await boot(base,{
    discover_search:args=>new Promise((resolve,reject)=>waiting.push({args,resolve,reject})),
    discover_cancel:()=>{}
  })
  const {click,el,w}=app
  const last=()=>app.sent('discover_search').at(-1)
  assert.equal(app.sent('discover_search').length,0)
  click('#discoverOpen')
  await wait(10)
  assert.equal(el('#discover').open,true)
  assert.deepEqual([last().query,last().sort,last().category],['','downloads','all'])
  assert.match(el('#hubResults').textContent,/Searching/)
  waiting[0].resolve([repository('a/by-downloads')])
  await wait(10)
  assert.match(el('#hubResults').textContent,/by-downloads/)
  for(const sort of ['likes','lastModified','downloads']){
    click(`#hubSort [value=${sort}]`)
    await wait(5)
    assert.equal(last().sort,sort)
    assert.equal(el('#hubSort [aria-pressed=true]').value,sort)
    assert.equal(el('#hubSort').querySelectorAll('[aria-pressed=true]').length,1)
    assert.equal(el('#hubResults [data-repo]'),null,'stale results are gone while loading')
    assert.equal(el('#hubResults').getAttribute('aria-busy'),'true')
    waiting.at(-1).resolve([repository('a/by-'+sort)])
    await wait(10)
    assert.equal(el('#hubResults strong').textContent,'by-'+sort)
  }
  click('#hubSort [value=likes]')
  await wait(5)
  const old=waiting.at(-1)
  click('#hubSort [value=lastModified]')
  await wait(5)
  assert.deepEqual(app.sent('discover_cancel').at(-1),{id:old.args.id})
  waiting.at(-1).resolve([repository('a/newest',{run:'good',size:26*2**30,moe:true,memory:true}),repository('a/Voice-GGUF')])
  await wait(5)
  old.resolve([repository('a/stale')])
  await wait(10)
  assert.equal(el('#hubResults').textContent.includes('stale'),false)
  assert.equal(el('#hubResults strong').textContent,'newest')
  // Each result says how it should run here. Models that cannot chat make no such claim.
  const [chats,voice]=el('#hubResults').children
  assert.deepEqual([...chats.querySelectorAll('.pill')].map(p=>p.textContent),['Runs well','≈ 26.0 GiB','MoE','N-gram'])
  assert.match(chats.getAttribute('aria-description'),/estimate/)
  assert.match(chats.querySelector('small').textContent,/Updated 2026-01-02/)
  assert.equal(voice.querySelector('.pill'),null)
  assert.equal(voice.querySelector('strong').textContent,'Voice')
  click('#hubChips [value=vision]')
  await wait(5)
  assert.deepEqual([last().sort,last().category],['lastModified','vision'])
  for(const [id,category] of [['hubSuggested','suggested'],['hubMoe','moe'],['hubMemory','memory']]){
    click('#'+id)
    await wait(5)
    assert.equal(last().category,category)
    assert.equal(el('#hubChips [aria-pressed=true]').id,id)
    assert.ok(el('#'+id).dataset.tooltip.length>60,id)
  }
  click('#hubChips [value=vision]')
  await wait(5)
  waiting.at(-1).reject('Offline')
  await wait(10)
  assert.equal(el('#hubResults').textContent,'Offline')
  // Typing searches once, after a pause. Enter does not wait.
  let count=app.sent('discover_search').length
  app.change('#hubQuery','q','input')
  app.change('#hubQuery','qwen','input')
  await wait(100)
  assert.equal(app.sent('discover_search').length,count)
  await wait(350)
  assert.equal(app.sent('discover_search').length,count+1)
  assert.deepEqual([last().query,last().sort,last().category],['qwen','lastModified','vision'])
  app.change('#hubQuery','gemma','input')
  el('#hubForm').requestSubmit()
  await wait(5)
  assert.equal(last().query,'gemma')
  count=app.sent('discover_search').length
  await wait(400)
  assert.equal(app.sent('discover_search').length,count)
  w.close()
}

// Split models download as one, and closing the window leaves the transfer running.
{
  let finish,channel,picked=false
  const GiB=2**30
  const big={expected:4,shards:[1,2,3,4].map(n=>`m-Q3-0000${n}-of-00004.gguf`)}
  const folder=()=>({folder:picked?'E:\\gguf':'D:\\data\\models\\gguf'})
  const app=await boot(base,{
    discover_search:()=>[repository('author/model')],
    discover_files:()=>({gpu:12*GiB,ram:31.9*GiB,files:[
      variant('Q4_K_M',6*GiB,{recommended:true,...folder()}),
      variant('UD-Q3_K_XL',24.8*GiB,{fit:'hybrid',...big,...folder()}),
      variant('Q8_0',GiB,{complete:false,expected:3,...folder()}),
      variant('F16',GiB,{key:'helper',path:'mmproj-F16.gguf',auxiliary:true,...folder()})
    ]}),
    pick_gguf_folder:()=>{picked=true;return 'E:\\gguf'},
    open_repo:()=>{},open_link:()=>{},
    discover_download:args=>{channel=args.channel;return new Promise((resolve,reject)=>{finish={resolve,reject}})},
    discover_cancel:()=>finish.reject('Cancelled.')
  })
  const {w,click,el}=app
  click('#discoverOpen')
  await wait(10)
  click('#hubResults button')
  await wait(10)
  assert.equal(el('#hubHardware').textContent,'12.0 GiB VRAM · 31.9 GiB RAM')
  assert.equal(el('#hubFiles').children.length,3)
  assert.equal(el('#hubAuxFiles').children.length,1)
  assert.equal(el('#hubAux').open,false)
  assert.equal(el('#hubFiles [aria-pressed=true] strong').textContent,'Q4_K_M')
  assert.match(el('#hubFiles button').textContent,/Recommended/)
  assert.equal(/shard|,\d{3}/.test(el('#hubFiles button').textContent),false)
  click('#hubFits')
  el('#hubFits').dispatchEvent(new w.Event('change'))
  assert.equal(el('#hubFiles').children.length,1)
  click('#hubFits')
  el('#hubFits').dispatchEvent(new w.Event('change'))
  click('#hubFiles [data-key=Q8_0]')
  assert.equal(el('#hubDownload').disabled,true)
  assert.match(el('#hubFiles [data-key=Q8_0]').textContent,/Incomplete/)
  click('#hubFiles [data-key=UD-Q3_K_XL]')
  assert.match(el('#hubFiles [data-key=UD-Q3_K_XL]').textContent,/4 shards.*Hybrid GPU \+ RAM/)
  assert.equal(el('#hubSelected').textContent,'UD-Q3_K_XL · 4 shards · 24.8 GiB')
  // The default folder works without a choice.
  assert.equal(el('#hubDestination').textContent,'Save to D:\\data\\models\\gguf')
  assert.equal(el('#hubDownload').disabled,false)
  assert.equal(el('#localPaths input[name=gguf]').value,'')
  // Another GGUF folder is picked here, and the choice stays on the same file.
  assert.equal(el('#hubChoose').textContent,'Change folder…')
  assert.equal(el('#hubChoose').hidden,false)
  click('#hubChoose')
  await wait(20)
  assert.equal(el('#hubDestination').textContent,'Save to E:\\gguf')
  assert.equal(el('#localPaths input[name=gguf]').value,'E:\\gguf')
  assert.equal(el('#hubSelected').textContent,'UD-Q3_K_XL · 4 shards · 24.8 GiB')
  click('#hubLink')
  assert.deepEqual(app.sent('open_repo'),[{repo:'author/model'}])
  click('#hubDownload')
  await wait(10)
  channel.onmessage({done:6.4*GiB,shard:2,speed:48e6})
  assert.match(el('#hubRate').textContent,/^Shard 2\/4 · 6\.4 \/ 24\.8 GiB · 48 MB\/s · ETA /)
  assert.ok(Math.abs(el('#hubProgress').value-6.4/24.8)<1e-9)
  click('#discoverClose')
  await wait(10)
  assert.equal(el('#discover').open,false)
  assert.equal(app.sent('discover_cancel').length,0)
  assert.equal(el('#discoverLabel').textContent,'Downloading 25%')
  click('#discoverOpen')
  assert.equal(el('#hubTransfer').hidden,false)
  click('#hubCancel')
  await wait(10)
  assert.equal(app.sent('discover_cancel').length,1)
  assert.equal(el('#hubDownloadLabel').textContent,'Resume · 6.4 / 24.8 GiB')
  assert.equal(el('#discoverLabel').textContent,'Discover models')
  click('#hubDownload')
  await wait(10)
  click('#discoverClose')
  finish.resolve({verified:true})
  await wait(20)
  assert.match(el('#toasts').textContent,/Model downloaded/)
  assert.match(el('#hubFiles [data-key=UD-Q3_K_XL]').textContent,/Already downloaded/)
  w.close()
}

// One click loads a model. The picker filters, works from the keyboard and survives a failed switch.
{
  let running='a.basalt',fail='',settle
  const app=await boot({...base,selected:'a.basalt'},{
    models:({rescan}={})=>[
      ...(rescan?[{file:'scan/abc/New.gguf',engine:'llama.cpp',name:'New.gguf',local:true}]:[]),
      {file:'a.basalt',engine:'Basalt-Ada',name:'Alpha',local:true,size:20*2**30,quant:'NVFP4'},
      {file:'b-Q4_K_M-00001-of-00002.gguf',engine:'llama.cpp',name:'b-Q4_K_M.gguf',local:true,size:2**30,quant:'Q4_K_M',shards:2,found:2},
      {file:'c-Q8_0-00001-of-00003.gguf',engine:'llama.cpp',name:'c-Q8_0.gguf',local:true,size:2**30,quant:'Q8_0',shards:3,found:1},
      {file:'launch/d.json',engine:'Strata',name:'Delta'}
    ],
    inspect:()=>({attached:running==='a.basalt',file:running,id:running,ram:1,vram:1}),
    control:async({file})=>{
      if(settle)await new Promise(resolve=>{settle=resolve})
      if(fail)throw Error(fail)
      running=file
    }
  })
  const {w,el,click}=app
  const all=()=>[...w.document.querySelectorAll('.modelRow')]
  const shown=()=>all().filter(r=>!r.hidden)
  const key=name=>el('#modelFilter').dispatchEvent(new w.KeyboardEvent('keydown',{key:name,bubbles:true,cancelable:true}))
  const pointed=()=>el('.modelRow.cursor strong')?.textContent
  assert.equal(el('#picker').textContent.includes('click Launch'),false)
  assert.equal(el('#launch').hidden,true)
  assert.deepEqual(all().map(r=>r.querySelector('strong').textContent),['Alpha','b-Q4_K_M','c-Q8_0','Delta'])
  assert.match(all()[0].textContent,/Basalt-Ada.*NVFP4.*20\.0 GiB.*Attached/)
  assert.match(all()[1].textContent,/llama\.cpp.*Q4_K_M.*1\.0 GiB.*Switch/)
  assert.match(all()[2].textContent,/Incomplete/)
  assert.equal(all()[3].querySelector('.uninstall'),null)
  // Arrow keys wrap around. Clicking the loaded model changes nothing.
  assert.equal(pointed(),'Alpha')
  key('ArrowDown');assert.equal(pointed(),'b-Q4_K_M')
  key('ArrowUp');key('ArrowUp');assert.equal(pointed(),'Delta')
  assert.equal(el('#'+el('#modelFilter').getAttribute('aria-activedescendant')).textContent.includes('Delta'),true)
  all()[0].querySelector('.modelOption').click()
  all()[2].querySelector('.modelOption').click()
  await wait(10)
  assert.equal(app.sent('control').length,0)
  assert.match(el('#modelNote').textContent,/1 of 3 files/)
  // Filtering matches name, engine and quant. Enter loads the first match.
  app.change('#modelFilter','nothing like this','input')
  assert.equal(shown().length,0)
  assert.match(el('#modelNote').textContent,/No model matches/)
  key('Enter')
  app.change('#modelFilter','LLAMA q4','input')
  assert.deepEqual([shown().length,pointed()],[1,'b-Q4_K_M'])
  settle=true
  key('Enter')
  await wait(10)
  assert.deepEqual(app.sent('control'),[{file:'b-Q4_K_M-00001-of-00002.gguf'}])
  assert.match(all()[1].textContent,/Loading…/)
  assert.equal(el('#phase').textContent,'Switching…')
  all()[3].querySelector('.modelOption').click()
  settle()
  settle=undefined
  await wait(30)
  assert.equal(app.sent('control').length,1,'a second click during a switch is ignored')
  assert.match(all()[1].textContent,/Loaded/)
  assert.match(all()[0].textContent,/Switch/)
  assert.match(el('#selection').textContent,/b-Q4_K_M/)
  assert.equal(app.saved.selected,'b-Q4_K_M-00001-of-00002.gguf')
  // A failed switch leaves the old model running, so it stays selected and usable.
  fail='Configure strata in Settings.'
  all()[3].querySelector('.modelOption').click()
  await wait(30)
  assert.match(el('#engineError').textContent,/Configure strata/)
  assert.match(el('#selection').textContent,/b-Q4_K_M/)
  app.change('#draft','hello','input')
  assert.equal(el('#send').disabled,false)
  const before=app.sent('models').length
  click('#rescan')
  await wait(10)
  assert.equal(app.sent('models').length,before+1)
  assert.equal(app.sent('models').at(-1).rescan,true)
  assert.match(el('#modelNote').textContent,/Scan complete.*5 models.*1 outside/)
  assert.equal(all()[0].querySelector('strong').title,'New')
  assert.equal(all()[0].querySelector('.uninstall').title,'Delete New')
  w.close()
}

// Every control in Tools & MCP explains itself, and so do the main window's terms.
{
  const app=await boot({...base,active:'c',chats:[{id:'c',draft:'',files:[],turns:[user('q'),{role:'assistant',text:'reply'}]}]},{
    tool_permissions_get:()=>({}),
    mcp_config_get:()=>({servers:[{id:'s',name:'Files',command:'python',args:['server.py'],enabled:true}]}),
    workflows_get:()=>({workflows:[{id:'w',name:'Review',description:'d',maxSteps:4,tools:[],prompt:'p'}]}),
    mcp_list_tools:()=>({tools:[{name:'read_file',description:'Reads a file.'}]})
  })
  const {w,el,click}=app
  click('#toolsBtn')
  click('#toolsTabMcp')
  click('.mcp-acts button')
  await wait(10)
  click('#taApprove')
  await wait(10)
  const controls=[...w.document.querySelectorAll('#tools :is(button,input,select,textarea):not(#toolsClose)')]
  assert.ok(controls.length>=28,String(controls.length))
  assert.deepEqual(controls.filter(c=>!c.closest('[data-tooltip]')?.dataset.tooltip.trim()).map(c=>c.outerHTML),[])
  assert.equal(controls.filter(c=>!c.getAttribute('aria-description')).length,0)
  const perms=[...w.document.querySelectorAll('.perm-row')]
  assert.equal(perms.length,12)
  assert.ok(perms.every(r=>r.dataset.tooltip&&r.querySelector('select').dataset.tooltip&&r.querySelector('strong').tabIndex===0))
  assert.equal(new Set(perms.map(r=>r.dataset.tooltip)).size,12)
  const pills=[...w.document.querySelectorAll('.tag-danger')]
  assert.ok(pills.length===6&&pills.every(p=>/shows you exactly/.test(p.dataset.tooltip)))
  assert.match(el('.mcp-tools button').dataset.tooltip,/Reads a file\./)
  for(const id of ['phase','unload','speed','latency','usage','vram','ram','agentToggle','compact'])assert.ok(el('#'+id).dataset.tooltip,id)
  assert.match(el('#phase').dataset.tooltip,/Attached: /)
  assert.match(el('.effort').dataset.tooltip,/XHigh/)
  for(const name of ['Speak','Pin','Branch']){
    const action=[...w.document.querySelectorAll('.actions button')].filter(b=>b.textContent===name)
    assert.ok(action.length&&action.every(b=>b.dataset.tooltip&&!b.title),name)
  }
  assert.match(el('#presencePenalty').closest('label').dataset.tooltip,/Defaults to 0/)
  // The same tooltip serves this drawer, and moves into an open dialog so it stays reachable.
  const tip=el('#settingTip')
  click('#toolsTabPerms')
  el('.perm-row select').dispatchEvent(new w.MouseEvent('mouseover',{bubbles:true}))
  await wait(250)
  assert.equal(tip.hidden,false)
  assert.match(tip.textContent,/Always allow: /)
  w.document.body.dispatchEvent(new w.KeyboardEvent('keydown',{key:'Escape',bubbles:true}))
  assert.deepEqual([tip.hidden,el('#tools').hidden],[true,false])
  click('#mcpAdd')
  await wait(5)
  el('#pmFields input').focus()
  await wait(250)
  assert.equal(tip.hidden,false)
  assert.equal(tip.parentElement,el('#promptModal'))
  w.close()
}

// Managed llama.cpp settings stay per model and resets without touching other profiles.
{
  const app=await boot(base,{
    connection_info:()=>({kind:'managed',llamaTuning:{'b.gguf':{threads:4}}}),
    models:()=>['a.gguf','b.gguf'].map(file=>({engine:'llama.cpp',name:file,file,local:true})),
    configure:()=>{}
  })
  const {click,el,w}=app
  click('#settings')
  click('#tabEngine')
  click('#tuningHelp')
  await wait(20)
  click('#tuningModels summary')
  await wait(20)
  const field=k=>el('[data-tune="'+k+'"]')
  assert.equal(field('draft').value,'')
  for(const [k,v] of [['draft',3],['experts',4],['layers',0]]){
    field(k).value=String(v)
    field(k).dispatchEvent(new w.Event('input'))
  }
  field('allExperts').click()
  assert.equal(field('experts').disabled,true)
  click('#tuningModels button[value=q8_0]')
  assert.equal(field('flash').checked,true)
  click('#saveConnection')
  await wait(15)
  assert.deepEqual(app.sent('configure').at(-1).config.llamaTuning,{
    'a.gguf':{draft:3,layers:0,allExperts:true,flash:true,cache:'q8_0'},'b.gguf':{threads:4}
  })
  click('#tuningModels details>button')
  await wait(15)
  click('#saveConnection')
  await wait(15)
  assert.deepEqual(app.sent('configure').at(-1).config.llamaTuning,{'b.gguf':{threads:4}})
  app.w.close()
}

// Basalt and Strata models get their own settings, saved apart from llama.cpp's.
{
  const app=await boot(base,{
    connection_info:()=>({kind:'managed',strataTuning:{'launch/q.json':{ramKeep:5}}}),
    models:()=>[{engine:'Basalt-Ada',name:'qwen.basalt',file:'qwen.basalt',local:true},{engine:'Strata',name:'Qwen',file:'launch/q.json',local:true}],
    configure:()=>{}
  })
  const {click,el,w}=app
  click('#settings')
  click('#tabEngine')
  click('#tuningHelp')
  await wait(20)
  click('#tuningModels summary')
  await wait(20)
  const field=k=>el('[data-tune="'+k+'"]')
  assert.equal(field('ramKeep'),null)
  for(const [k,v] of [['context',65536],['spec',4]]){
    field(k).value=String(v)
    field(k).dispatchEvent(new w.Event('input'))
  }
  click('#tuningModels [aria-label="Context tokens"] button[value="32768"]')
  assert.equal(field('context').value,'32768')
  click('#tuningModels [aria-label="VRAM to keep free"] button[value="2048"]')
  click('#tuningModels [aria-label="VRAM to keep free"] button[value=""]')
  click('#tuningModels button[value=nvfp4]')
  click('#tuningModels button[value=dflash2]')
  click('#saveConnection')
  await wait(15)
  const sent=app.sent('configure').at(-1).config
  assert.deepEqual(sent.basaltTuning,{'qwen.basalt':{context:32768,spec:4,kv:'nvfp4',drafter:'dflash2'}})
  assert.deepEqual(sent.strataTuning,{'launch/q.json':{ramKeep:5}})
  assert.deepEqual(sent.llamaTuning,{})
  app.w.close()
}

// Docked settings keep the last tab and never submit a different tab's draft.
{
  const app=await boot({...base,shortcut:'Alt+F8'},{
    connection_info:()=>({kind:'managed',backup:'D:\\existing',models:'D:\\models'}),
    configure_backup:()=>{},configure:()=>{},
    backup:()=> 'D:\\existing\\long-backup-name.json'
  })
  const {click,el,w}=app
  click('#settings')
  assert.equal(w.document.querySelectorAll('#preferences [role=tab]').length,6)
  assert.equal(el('#preferences select:not([hidden])'),null)
  assert.equal(el('#managedFields').hidden,false)
  assert.equal(el('#endpointFields').hidden,true)
  assert.equal(el('#managedFields details').open,false)
  click('#backendMenu summary')
  click('#connectionForm .choiceGrid button:nth-child(6)')
  assert.equal(el('#backendMenu').open,false)
  assert.equal(el('#backendMenu summary').textContent,'Ollama')
  assert.equal(el('#endpointFields').hidden,false)
  assert.equal(el('#managedFields').hidden,true)
  el('#serverSecret').value='draft'
  click('#tabBackups')
  el('#backupPath input').value='D:\\new'
  click('#saveFolder')
  await wait(10)
  assert.deepEqual(app.sent('configure_backup'),[{folder:'D:\\new'}])
  assert.equal(app.sent('configure').length,0)
  el('#backupPath input').value='D:\\unsaved'
  click('#tabEngine')
  click('#connectionForm button[type=submit]')
  await wait(10)
  const request=app.sent('configure')[0]
  assert.equal(request.config.kind,'ollama')
  assert.equal(request.config.backup,'D:\\new')
  assert.equal(request.config.models,'D:\\models')
  assert.equal(request.secret,'draft')
  click('#tabContext')
  click('#coldNotice')
  await wait(10)
  assert.equal(app.saved.coldNotice,false)
  click('#tabSystem')
  assert.equal(el('#shortcut').value,'Alt+F8')
  el('#shortcut').dispatchEvent(new w.KeyboardEvent('keydown',{code:'Escape',key:'Escape',ctrlKey:true,bubbles:true}))
  assert.equal(el('#preferences').hidden,true)
  assert.equal(w.localStorage.getItem('pumice.settingsTab'),'tabSystem')
  click('#options')
  assert.equal(el('#pageSystem').hidden,false)
  click('#tabBackups')
  click('#backup')
  await wait(10)
  assert.equal(el('#result').title,'D:\\existing\\long-backup-name.json')
  assert.equal(el('#result').textContent,'Saved long-backup-name.json')
  click('#restoreOpen')
  assert.equal(el('#restoreView').hidden,false)
  assert.equal(el('dialog[open]'),null)
  click('#restoreClose')
  assert.equal(el('#backupHome').hidden,false)
  click('#settingsClose')
  assert.equal(el('#preferences').hidden,true)
  w.close()
}

// Fresh defaults, advanced fields, reload and reset.
{
  const app=await boot({...base,system:'Keep me'})
  assert.equal(app.el('#advancedSampling').open,false)
  for(const effort of ['High','Off']){
    app.change('#effort',effort)
    assert.equal(app.el('#presencePenalty').value,'0')
  }
  const fields=['minP','repeatPenalty','seed','stopSequences']
  const values=a=>fields.map(id=>a.el('#'+id).value)
  assert.deepEqual(values(app),['','','',''])
  fields.forEach((id,i)=>app.change('#'+id,['0.1','1.2','0','A,B\nC,D,E'][i]))
  await wait(15)
  const saved=app.saved
  app.w.close()
  const again=await boot(saved)
  assert.deepEqual(values(again),['0.1','1.2','0','A\nB\nC\nD'])
  again.change('#minP','0')
  assert.equal(again.el('#minP').value,'')
  again.click('#resetGeneration')
  await wait(15)
  assert.deepEqual(values(again),['','','',''])
  assert.equal(again.saved.system,'Keep me')
  for(const k of ['minP','repeatPenalty','seed','stop'])assert.ok(!(k in again.saved.direct))
  again.w.close()
}

// Approval presets survive reload without changing individual policies or the lock.
{
  let permissions={web_fetch:'disabled',web_search:'allow',fs_read:'ask'}
  const mocks={tool_permissions_get:()=>permissions,tool_permissions_save:p=>permissions=p.permissions}
  const app=await boot({...base},mocks)
  assert.equal(app.el('#approvalLabel').textContent,'Auto')
  for(const mode of ['ask','full']){
    app.click('[data-policy-mode="'+mode+'"]')
    await wait(10)
    assert.equal(permissions.approvalMode,mode)
    assert.equal(app.el('#approvals [aria-pressed=true]').dataset.policyMode,mode)
    assert.equal(permissions.fs_read,'ask')
    assert.equal(permissions.web_fetch,'disabled')
  }
  app.w.close()
  const second=await boot({...base},mocks)
  assert.equal(second.el('#approvalLabel').textContent,'Full access')
  second.click('#approvalSettings')
  assert.equal(second.el('#toolsPermsPane').hidden,false)
  second.click('#readOnlyLock')
  await wait(10)
  assert.equal(second.el('#approvalLabel').textContent,'Read-only')
  second.click('[data-policy-mode="auto"]')
  await wait(10)
  assert.equal(permissions.readOnly,true)
  assert.equal(second.el('#approvalLabel').textContent,'Read-only')
  second.w.close()
}

// The lock preserves dropdown choices, including per-server overrides.
{
  let perms={fs_write:'allow'}
  let config={servers:[{id:'s',name:'Files',command:'python',args:[],enabled:true}]}
  const app=await boot({...base},{
    tool_permissions_get:()=>perms,tool_permissions_save:p=>perms=p.permissions,
    mcp_config_get:()=>config,mcp_config_save:p=>config=p.config
  })
  app.click('#toolsBtn')
  app.click('#toolsTabPerms')
  const write='[data-policy="mcp_write"]'
  app.change(write,'disabled')
  await wait(10)
  assert.equal(config.servers[0].permissions.mcp_write,'disabled')
  app.click('#readOnlyLock')
  await wait(10)
  assert.equal(perms.readOnly,true)
  assert.equal(perms.fs_write,'allow')
  assert.equal(app.el(write).disabled,true)
  assert.equal(app.el('[data-policy="mcp_read"]').disabled,false)
  assert.equal(app.w.document.querySelectorAll('#permsList select:disabled').length,6)
  app.click('#readOnlyLock')
  await wait(10)
  assert.equal(app.el(write).value,'disabled')
  assert.equal(app.el(write).disabled,false)
  app.change(write,'')
  await wait(10)
  assert.ok(!('mcp_write' in config.servers[0].permissions))
  app.click('#toolsTabMcp')
  for(const disabled of [true,false]){
    app.click('.mcp-top input')
    await wait(10)
    assert.equal(app.el('.mcp-acts button').disabled,disabled)
  }
  app.w.close()
}

// Reset restores both sampling sets and Max output, keeps the system prompt, and can be repeated.
{
  const custom={temperature:.1,topP:.2,topK:3,presencePenalty:-1}
  const app=await boot({...base,effort:'High',maxOutput:99,system:'Keep me',direct:{...custom},thinking:{...custom}})
  const {click,el}=app
  const shown=()=>['maxOutput','temperature','topP','topK','presencePenalty'].map(id=>el('#'+id).value)
  assert.deepEqual(shown(),['99','0.1','0.2','3','-1'])
  for(let i=0;i<2;i++){
    click('#resetGeneration')
    await wait(10)
    assert.deepEqual(shown(),['16384','1','0.95','20','0'])
    assert.equal(app.saved.maxOutput,16384)
    assert.deepEqual(app.saved.direct,{temperature:.7,topP:.8,topK:20,presencePenalty:0})
    assert.deepEqual(app.saved.thinking,{temperature:1,topP:.95,topK:20,presencePenalty:0})
    assert.equal(app.saved.system,'Keep me')
    // Editing afterwards must not change the defaults themselves.
    app.change('#temperature','0.3')
  }
  app.w.close()
}

// Every setting explains itself, and one shared tooltip shows and hides.
{
  const app=await boot(base,{connection_info:()=>({kind:'ollama',url:'http://127.0.0.1:11434'}),probe:()=>[{kind:'ollama',url:'http://127.0.0.1:11434'}]})
  const {w,el,click}=app
  click('#options')
  click('#detectServers')
  click('#restoreOpen')
  await wait(10)
  const controls=[...w.document.querySelectorAll('#settingsScroll :is(input,select,textarea,button,summary)')]
  assert.ok(controls.length>60)
  const silent=controls.filter(c=>!c.closest('[data-tooltip]')?.dataset.tooltip.trim())
  assert.deepEqual(silent.map(c=>c.outerHTML),[])
  click('#restoreClose')
  click('#tabGeneration')
  const tip=el('#settingTip'),row=q=>el(q).closest('label')
  const fire=(target,type,init={})=>target.dispatchEvent(new w.MouseEvent(type,{bubbles:true,...init}))
  const key=(name,init={})=>w.document.body.dispatchEvent(new w.KeyboardEvent('keydown',{key:name,bubbles:true,...init}))
  assert.equal(tip.parentElement,w.document.body)
  await wait(250)
  assert.equal(tip.hidden,true)
  // A quick pass never shows it.
  fire(row('#temperature'),'mouseover')
  await wait(60)
  fire(w.document.body,'mouseover')
  await wait(250)
  assert.equal(tip.hidden,true)
  // It appears after the delay, stays while the pointer is on it, then goes.
  fire(row('#temperature'),'mouseover')
  assert.equal(tip.hidden,true)
  await wait(250)
  assert.equal(tip.hidden,false)
  assert.match(tip.textContent,/creativity vs\. focus/)
  fire(w.document.body,'mouseover')
  fire(tip,'mouseover')
  await wait(250)
  assert.equal(tip.hidden,false)
  fire(w.document.body,'mouseover')
  await wait(250)
  assert.equal(tip.hidden,true)
  // Keyboard focus, then Escape closes the tooltip before it closes the drawer.
  el('#topP').focus()
  await wait(250)
  assert.equal(tip.textContent,el('#topP').getAttribute('aria-description'))
  key('Escape')
  assert.deepEqual([tip.hidden,el('#preferences').hidden],[true,false])
  key('Escape')
  assert.equal(el('#preferences').hidden,true)
  // Scrolling hides it, but only delays one that focus has just requested.
  click('#options')
  fire(row('#topK'),'mouseover')
  await wait(250)
  assert.equal(tip.hidden,false)
  el('#settingsScroll').dispatchEvent(new w.Event('scroll'))
  assert.equal(tip.hidden,true)
  el('#maxOutput').focus()
  el('#settingsScroll').dispatchEvent(new w.Event('scroll'))
  await wait(250)
  assert.match(tip.textContent,/length of a single reply/)
  w.close()
}

// Select a workspace directly from chat or a missing-folder tool error.
{
  const step={id:'s',name:'fs_list',status:'error',error:'Select a workspace directory first.'}
  const chat={id:'ws',draft:'keep this',files:[],turns:[user('list'),{role:'assistant',text:'Choose a folder.',steps:[step]}]}
  let folder=null
  const app=await boot({...base,active:'ws',chats:[chat]},{
    pick_path:({folder:directory})=>{assert.equal(directory,true);return folder},
    ws_tree:({root})=>{if(root==='missing')throw Error('Unavailable');return {root:'fixture-root',entries:[]}},
    ws_snapshots:()=>[]
  })
  const {el,click}=app
  assert.equal(el('#chooseWorkspace').hidden,false)
  click('#chooseWorkspace')
  await wait(10)
  assert.equal(app.sent('ws_tree').length,0)
  folder='missing'
  click('#chooseWorkspace')
  await wait(10)
  assert.equal(el('#chooseWorkspace').hidden,false)
  folder='picked'
  click('.step-card .choose-workspace')
  await wait(20)
  assert.equal(app.sent('ws_tree').at(-1).root,'picked')
  assert.equal(el('#chooseWorkspace').hidden,true)
  assert.equal(el('.step-card .choose-workspace'),null)
  assert.equal(el('#workspace').hidden,true)
  assert.equal(el('#draft').value,'keep this')
  assert.equal(app.saved.workspaceDir,'fixture-root')
  const input=el('#wsDirInput')
  folder=null
  const before=app.sent('ws_tree').length
  click('#wsOpenDir')
  await wait(10)
  assert.equal(app.sent('pick_path').at(-1).initial,'fixture-root')
  assert.equal(input.value,'fixture-root')
  assert.equal(app.sent('ws_tree').length,before)
  input.value=''
  folder='new-folder'
  click('#wsOpenDir')
  await wait(15)
  assert.equal(app.sent('ws_tree').at(-1).root,folder)
  assert.equal(input.value,'fixture-root')
  const picks=app.sent('pick_path').length
  input.value='typed'
  click('#wsOpenDir')
  await wait(10)
  assert.equal(app.sent('ws_tree').at(-1).root,'typed')
  input.value='pasted'
  input.dispatchEvent(new app.w.KeyboardEvent('keydown',{key:'Enter'}))
  await wait(10)
  assert.equal(app.sent('ws_tree').at(-1).root,'pasted')
  assert.equal(app.sent('pick_path').length,picks)
  assert.equal(app.sent('tool_execute').length,0)
  const reopened=await boot(app.saved)
  assert.equal(reopened.el('#chooseWorkspace').hidden,true)
  assert.equal(reopened.el('.step-card .choose-workspace'),null)
  reopened.w.close()
  app.w.close()
}

// Quick Chat owns its draft and history. Only the main window runs inference.
{
  const ports=[]
  class Channel{
    constructor(name){assert.equal(name,'private');ports.push(this)}
    postMessage(data){
      for(const port of ports)if(port!==this)queueMicrotask(()=>port.onmessage({data:structuredClone(data)}))
    }
  }
  const app=await boot({...base,shortcut:'Ctrl+Alt+B',active:'keep',chats:[
    {id:'keep',draft:'main draft',files:[],turns:[user('private main message')]}
  ]},{},{},Channel)
  assert.deepEqual(app.sent('set_shortcut')[0],{keys:'Ctrl+Alt+C'})
  const popup=()=>{
    const {window:w}=new JSDOM(readFileSync('dist/quick.html','utf8'),{runScripts:'outside-only'})
    w.BroadcastChannel=Channel
    w.__pumiceQuick='private'
    w.eval(readFileSync('dist/quick.js','utf8'))
    return w
  }
  const w=popup(),el=q=>w.document.querySelector(q)
  await wait(10)
  async function send(text){
    el('textarea').value=text
    el('textarea').dispatchEvent(new w.Event('input'))
    el('textarea').dispatchEvent(new w.KeyboardEvent('keydown',{key:'Enter'}))
    await wait(15)
  }
  await send('quick one')
  assert.equal(app.streams.length,1,el('#notice').textContent)
  assert.deepEqual(app.streams[0].messages.filter(m=>m.role==='user').map(m=>m.content),['quick one'])
  assert.notEqual(app.streams[0].session_id,'keep')
  assert.equal(app.el('#draft').value,'main draft')
  assert.equal(app.el('#steer').hidden,true)
  app.delta({content:'<b>answer</b>'})
  app.finish()
  await wait(10)
  assert.equal(el('.assistant').textContent,'<b>answer</b>')
  assert.equal(el('.assistant b'),null)
  await send('quick two')
  assert.deepEqual(app.streams[1].messages.filter(m=>m.role!=='system').map(m=>m.content),['quick one','<b>answer</b>','quick two'])
  assert.equal(el('#send').textContent,'Stop')
  el('#send').click()
  await wait(15)
  assert.equal(app.sent('stop').length,1)
  assert.equal(app.el('#draft').value,'main draft')
  el('#clear').click()
  await wait(10)
  assert.equal(el('main').textContent,'')
  w.close()
  app.w.close()
}

// Appearance, shortcut, mini window and backups
{
  const app=await boot(base)
  const {el,click,change,vars}=app
  assert.equal(vars('--page'),'#0c0c0e')
  assert.equal(vars('--accent'),'#ffa472')
  click('[data-theme=pine]')
  assert.equal(vars('--page'),'#0b0f0d')
  assert.equal(vars('--accent'),'#7ed9a7')
  change('#accentHex','1B2A8A')
  assert.equal(vars('--accent'),'#1b2a8a')
  assert.equal(vars('--on-accent'),'#ffffff')
  change('#accentHex','nope')
  assert.equal(el('#accentHex').value,'#1b2a8a')
  change('#fontFamily','Bad"; Font')
  assert.equal(vars('--font'),`"Bad; Font",'Segoe UI',sans-serif`)
  // Dragging previews at once and saves on release.
  await wait(10)
  const revision=app.saved.revision
  change('#chatWidth','1000','input')
  assert.equal(vars('--measure'),'1000px')
  await wait(10)
  assert.equal(app.saved.revision,revision)
  change('#chatWidth','1000')
  change('#chatSize','18')
  await wait(10)
  assert.deepEqual(app.saved.appearance,{theme:'pine',accent:'#1b2a8a',font:'Bad"; Font',size:18,width:1000})

  assert.deepEqual(app.sent('set_shortcut')[0],{keys:'Ctrl+Alt+C'})
  el('#shortcut').dispatchEvent(new app.w.KeyboardEvent('keydown',{code:'F9',key:'F9',altKey:true,cancelable:true}))
  await wait(10)
  assert.equal(app.saved.shortcut,'Alt+F9')
  click('#mini')
  await wait(10)
  assert.ok(app.w.document.documentElement.classList.contains('mini'))
  assert.deepEqual(app.sent('set_mini').at(-1),{on:true})
  click('#mini')
  await wait(10)
  assert.ok(!app.w.document.documentElement.classList.contains('mini'))

  assert.deepEqual(app.sent('auto_backup')[0],{hours:24,keep:10})
  change('#backupHours','0')
  await wait(10)
  assert.match(el('#backupStatus').textContent,/off/)
  assert.equal(app.sent('auto_backup').length,1)
  click('#restoreOpen')
  await wait(10)
  assert.match(el('#restoreList').textContent,/Automatic · 2(\.0)? K.*Before a restore/)
  click('.restore-row button')
  await wait(20)
  assert.deepEqual(app.sent('restore_backup'),[{name:'pumice-auto-1.json'}])
  // No microphone API here, so voice input reports that and nothing breaks.
  click('#mic')
  await wait(10)
  assert.match(el('#toasts').textContent,/Voice input is unavailable/)
  // Without the model, the microphone asks first. Saying no downloads nothing and carries on.
  app.voice=false
  click('#mic')
  await wait(10)
  const offer=[...app.w.document.querySelectorAll('dialog')].find(d=>d.open&&/voice typing/.test(d.textContent))
  assert.ok(offer,'the download is offered')
  offer.close('cancel')
  await wait(10)
  assert.equal(app.sent('voice_install').length,0)
  app.w.close()
}

// Offline drive, a taken shortcut and a damaged workspace all degrade safely
{
  const app=await boot(base,{
    auto_backup(){throw 'Backup drive unavailable.'},
    set_shortcut(){throw 'Ctrl+Alt+B is already used by another app.'}
  })
  assert.match(app.el('#backupStatus').textContent,/unavailable.*Retrying/)
  assert.match(app.el('#shortcutStatus').textContent,/already used/)
  app.w.close()
  const broken=await boot(base,{workspace(){throw 'expected value at line 1'}})
  broken.click('#error button')
  await wait(10)
  assert.ok(broken.el('.restore-row'))
  broken.click('.restore-row button')
  await wait(10)
  assert.equal(broken.sent('restore_backup').length,1)
  assert.equal(broken.sent('save').length,0)
  broken.w.close()
}

// The journal follows the stream and is removed only after the reply is saved
{
  const app=await boot(base)
  app.change('#draft','Hi','input')
  app.click('#send')
  await wait(30)
  app.delta({content:'partial '})
  await wait(20)
  const first=app.sent('journal_save').at(-1).entry
  assert.equal(first.turn.text,'partial ')
  assert.ok(app.saved.chats[0].nodes[first.nodeId])
  app.delta({content:'fast'})
  assert.equal(app.sent('journal_save').length,1)
  await wait(520)
  app.delta({content:' more'})
  await wait(20)
  assert.equal(app.sent('journal_save').at(-1).entry.turn.text,'partial fast more')
  app.finish()
  await wait(30)
  assert.equal(app.sent('journal_save').at(-1).entry,null)
  const order=app.log.map(([cmd])=>cmd)
  assert.ok(order.lastIndexOf('save')<order.lastIndexOf('journal_save'))
  assert.equal(app.saved.chats[0].turns.at(-1).text,'partial fast more')

  // Temporary chats never reach the disk.
  const before=app.sent('journal_save').length
  app.click('#newTemp')
  app.change('#draft','Secret','input')
  app.click('#send')
  await wait(30)
  await wait(520)
  app.delta({content:'hidden'})
  await wait(20)
  app.finish()
  await wait(30)
  assert.equal(app.sent('journal_save').length,before)
  app.w.close()
}

// Interrupted replies
const reply=(text,extra={})=>({role:'assistant',text,model:'m',...extra})
const interrupted=()=>{
  const u=user('Question'),a=reply('')
  return {...base,active:'c',chats:[{id:'c',draft:'unsent',files:[],title:'Chat',turns:[u,a],
    nodes:{u:{id:'u',parentId:null,turn:u},a:{id:'a',parentId:'u',turn:a}},rootIds:['u'],activeChild:{__root__:'u',u:'a'},leafId:'a'}]}
}
const journal=turn=>({journal_load:()=>({chatId:'c',nodeId:'a',title:'Chat',turn})})
{
  const app=await boot(interrupted(),journal(reply('Half an ans')))
  assert.equal(app.el('#recovery').hidden,false)
  assert.equal(app.sent('journal_save').length,0)
  app.click('#recoveryRestore')
  await wait(20)
  assert.equal(app.el('#recovery').hidden,true)
  assert.match(app.el('.assistant').textContent,/Half an ans[\s\S]*Interrupted/)
  assert.equal(app.saved.chats[0].nodes.a.turn.text,'Half an ans')
  assert.equal(app.sent('journal_save').at(-1).entry,null)
  app.w.close()
}
{
  const app=await boot(interrupted(),journal(reply('Half an ans')))
  app.click('#recoveryResume')
  await wait(40)
  const sent=app.streams[0].messages
  assert.deepEqual(sent.map(m=>m.role),['user','assistant','user'])
  assert.equal(sent[1].content,'Half an ans')
  assert.match(sent[2].content,/Continue exactly/)
  assert.equal(app.el('#draft').value,'unsent')
  app.delta({content:'wer.'})
  app.finish()
  await wait(30)
  assert.deepEqual(app.saved.chats[0].turns.map(t=>t.text).filter((_,i)=>i%2),['Half an ans','wer.'])
  app.w.close()
}
{
  // Only reasoning arrived, so Resume asks the same question again.
  const app=await boot(interrupted(),journal(reply('',{thought:'hmm'})))
  app.click('#recoveryResume')
  await wait(40)
  assert.deepEqual(app.streams[0].messages.map(m=>m.content),['Question'])
  app.finish()
  await wait(20)
  assert.equal(app.saved.chats[0].nodes.a.turn.thought,'hmm')
  app.w.close()
}
{
  // Sending something new first must not overwrite the recovered text.
  const app=await boot(interrupted(),journal(reply('Half an ans')))
  app.click('#send')
  await wait(40)
  app.delta({content:'New'})
  app.finish()
  await wait(30)
  assert.equal(app.saved.chats[0].nodes.a.turn.text,'Half an ans')
  app.w.close()
}
{
  // The original chat is gone.
  const app=await boot(base,journal(reply('Half an ans')))
  app.click('#recoveryRestore')
  await wait(20)
  assert.equal(app.saved.chats[0].title,'Recovered · Chat')
  assert.equal(app.saved.chats[0].turns[0].text,'Half an ans')
  app.w.close()
}
{
  // The reply was saved and only the cleanup was missed.
  const done=interrupted()
  done.chats[0].nodes.a.turn=reply('Complete answer',{total:20})
  const app=await boot(done,journal(reply('Complete')))
  assert.equal(app.el('#recovery').hidden,true)
  assert.equal(app.sent('journal_save').at(-1).entry,null)
  app.w.close()
}
console.log('Passed: Milestone 10 (appearance, shortcut, mini window, backups and restore, offline drive, damaged workspace, journal, Restore and Resume)')

// Speed estimates against llama.cpp runs on this RTX 4070 Ti (504 GB/s, 12 GiB) with 32 GiB of DDR4.
{
  const pc={gpu:12*2**30,ram:32*2**30,bandwidth:504e9},near=(got,want)=>assert.ok(Math.abs(got-want)<=10,got+' vs '+want)
  near(estimate(496192768,1,pc).tps,471)    // Qwen3.5 0.8B Q4_0
  near(estimate(7348291584,1,pc).tps,53.5)  // Ornith 9B Q6_K
  const big=estimate(20e9,1,pc)             // dense model that spills into RAM
  assert.ok(big.offload&&!big.large&&big.tps<15)
  assert.ok(estimate(60e9,1,pc).large)
  assert.equal(estimate(1e9,1,{gpu:0,ram:pc.ram,bandwidth:null}),null)
  // Basalt on the same card, measured at 185 tok/s.
  const basalt=estimate(34384266513,activeShare('Qwen4-35B-A3B-abliterated-NVFP4.basalt',false),pc,'Basalt-Ada')
  assert.ok(basalt.offload&&!basalt.large); near(basalt.tps,185)
  // Strata on the same card: median 171.5 tok/s over 985 replies.
  near(estimate(15051128128,activeShare('qwen4-35b-a3b-custom-qwen4-35b-a3b-abliterated-iq3-xxs',false),pc,'Strata').tps,171.5)
  // Rated RAM speed: DDR4-3200 dual channel matches the default, DDR5-6000 is faster.
  assert.equal(estimate(20e9,1,{...pc,ramBandwidth:51.2e9}).tps,big.tps)
  assert.ok(estimate(20e9,1,{...pc,ramBandwidth:96e9}).tps>big.tps*1.5)
  assert.ok(Math.abs(activeShare('Qwen3-30B-A3B-GGUF',true)-.1)<1e-9)
  assert.equal(activeShare('Llama-3.1-8B',false),1)
  assert.equal(activeShare('gpt-oss-20b',true),.12)
}
