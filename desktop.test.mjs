import {JSDOM,VirtualConsole} from 'jsdom'
import {readFileSync} from 'node:fs'
import assert from 'node:assert/strict'
import {setTimeout as wait} from 'node:timers/promises'
import {cleanAppearance,defaultAppearance,onAccent} from './src/appearance.ts'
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
async function boot(workspace,mocks={},storage={}){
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
  w.structuredClone=structuredClone
  w.__TAURI_INTERNALS__={transformCallback:()=>1,invoke:async(cmd,args)=>{
    app.log.push([cmd,structuredClone(cmd==='stream'||cmd==='discover_download'?{}:args)])
    if(cmd in mocks)return mocks[cmd](args)
    switch(cmd){
      case 'connection_info':return {kind:'managed'}
      case 'workspace':return structuredClone(workspace)
      case 'models':return [{file:'m.basalt',engine:'Basalt-Ada',name:'m'}]
      case 'inspect':return {attached:true,file:'m.basalt',id:'m',ram:1,vram:1}
      case 'save':app.saved=JSON.parse(JSON.stringify(args.state));return
      case 'count':return 10
      case 'stream':app.streams.push(JSON.parse(JSON.stringify(args.body)));app.channel=args.channel;return
      case 'auto_backup':return {path:null,nextMs:3_600_000}
      case 'journal_load':return null
      case 'stop':app.emit('');return
      case 'set_mini':case 'set_shortcut':case 'journal_save':case 'restore_backup':case 'proxy':case 'tool_cancel':return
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
  for(const name of handlers)assert.ok(allowed.includes('allow-'+name.replaceAll('_','-')),name)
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
  assert.match(app.el('#vram').title,/10345 \/ 12282 MiB, from the engine\nKV cache capacity: 131,072/)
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
  assert.match(app.el('#vram').title,/No GPU memory reading/)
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

// Only local models expose removal. Both entry points require the same confirmation.
{
  let exists=true
  const file='local.gguf',path='D:\\Models\\local.gguf'
  const app=await boot(base,{
    models:()=>[
      {name:'server.gguf',file:'remote.gguf',engine:'HTTP'},
      {name:'Profile',file:'launch/profile.json',engine:'Strata'},
      ...(exists?[{name:'Local',engine:'llama.cpp',file,local:true}]:[])
    ],
    cancel_model_delete:()=>{},
    model_delete_info:()=>({file,path,size:2**30,parts:[{path:path+'.part',size:123}]}),
    delete_model:()=>{exists=false;return {freed:2**30+123,warnings:[]}},
    discover_search:()=>[{id:'author/test',author:'author',downloads:1,likes:1}],
    discover_files:()=>({gpu:1,ram:2,files:[{installed:true,key:'key',path:'sub/'+file,size:2**30,quant:'Q4_0',folder:'D:\\Models',fit:'Fits VRAM'}]})
  })
  const {click,el,w}=app
  assert.equal(w.document.querySelectorAll('#catalog .uninstall').length,1)
  click('#catalog .uninstall')
  await wait(15)
  assert.equal(el('#removeModel').open,true)
  assert.equal(el('#removeName').textContent,file)
  assert.equal(el('#removePath').textContent,path)
  assert.match(el('#removeSize').textContent,/1\.000 GiB/)
  assert.match(el('#removeParts').textContent,/local\.gguf\.part/)
  click('#removeCancel')
  await wait(20)
  assert.equal(app.sent('cancel_model_delete').length,1)
  assert.equal(app.sent('delete_model').length,0)
  click('#discoverOpen')
  app.change('#hubQuery','test','input')
  click('#hubForm button')
  await wait(15)
  click('#hubResults button')
  await wait(15)
  assert.equal(el('#hubRemove').hidden,false)
  assert.equal(el('#hubDownload').hidden,true)
  click('#hubRemove')
  await wait(15)
  assert.equal(el('#removeModel').open,true)
  assert.equal(app.sent('delete_model').length,0)
  click('#removeConfirm')
  await wait(30)
  assert.deepEqual(app.sent('delete_model'),[{file}])
  assert.equal(el('#hubRemove').hidden,true)
  assert.equal(el('#hubDownload').hidden,false)
  assert.equal(el('#catalog .uninstall'),null)
  assert.match(el('#toasts').textContent,/Freed 1\.000 GiB/)
  w.close()
}

// Discover only searches on submit. Closing the drawer cancels the active transfer.
{
  let interrupted
  const app=await boot(base,{
    discover_search:()=>[{id:'author/model',author:'author',downloads:42,likes:2}],
    discover_files:()=>({gpu:12e9,ram:32e9,files:[
      {key:'small',path:'m.Q4_K_M.gguf',quant:'Q4_K_M',size:1000,fit:'Fits VRAM',folder:'D:\\gguf'},
      {key:'big',path:'m.Q8_0.gguf',quant:'Q8_0',size:2000,fit:'Hybrid VRAM + RAM',folder:'D:\\gguf'}
    ]}),
    discover_download:({channel})=>{
      channel.onmessage({done:1000,speed:100})
      return new Promise((_,reject)=>{interrupted=reject})
    },
    discover_cancel:()=>interrupted('Cancelled.')
  })
  const {w,click,el}=app
  click('#discoverOpen')
  app.change('#hubQuery','test','input')
  assert.equal(app.sent('discover_search').length,0)
  click('#hubForm button')
  await wait(10)
  assert.equal(app.sent('discover_search')[0].sort,'downloads')
  assert.equal(app.sent('discover_files').length,0)
  click('#hubResults button')
  await wait(10)
  click('#hubFiles button:last-child')
  assert.match(el('#hubDestination').textContent,/Q8_0/)
  click('#hubDownload')
  await wait(10)
  assert.equal(el('#hubProgress').value,0.5)
  assert.match(el('#hubRate').textContent,/ETA 10s/)
  click('#options')
  await wait(10)
  assert.equal(el('#discover').hidden,true)
  assert.equal(app.sent('discover_cancel').length,1)
  assert.equal(app.sent('configure').length,0)
  w.close()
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
  fire(el('#preferences'),'mouseleave',{bubbles:false})
  await wait(250)
  assert.equal(tip.hidden,true)
  // It appears after the delay, stays while the pointer is on it, then goes.
  fire(row('#temperature'),'mouseover')
  assert.equal(tip.hidden,true)
  await wait(250)
  assert.equal(tip.hidden,false)
  assert.match(tip.textContent,/creativity vs\. focus/)
  fire(el('#preferences'),'mouseleave',{bubbles:false})
  fire(tip,'mouseenter',{bubbles:false})
  await wait(250)
  assert.equal(tip.hidden,false)
  fire(tip,'mouseleave',{bubbles:false})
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

  assert.deepEqual(app.sent('set_shortcut')[0],{keys:'Ctrl+Alt+P'})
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
