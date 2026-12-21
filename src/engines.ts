import {Channel,invoke} from './ipc'
import {get} from './state'
import {report} from './engine'
import {toast} from './notify'
import {ask,openDrawer} from './dialogs'
import {showTab} from './preferences'
import {catalog,loadFile} from './modelPicker'
import {setMini} from './desktop'
import {explain,explainText} from './help'
import {badge,size} from './quant'

type Id='llama.cpp'|'basalt'|'basalt-ada'|'basalt-ampere'|'strata'
type Engine={id:Id,repo:string,state:'managed'|'detected'|'none',version:string|null,variant:string|null,path:string|null,active:boolean,configured:string|null,suits:'yes'|'maybe'|'no'}
type Catalog={gpu:{vendor:string,name:string,vram:number},variant:string,others:Id[],oldDriver:boolean,ready:boolean,engines:Engine[]}
type Build={id:string,size:number,files:string[]}
type Release={version:string,variants:Build[]}
type Issue={title:string,detail:string,link:string,raw:string|null}
type Progress={stage:'download'|'verify'|'extract'|'check'|'setup',done?:number,total?:number,speed?:number,file?:number,files?:number}
const mib=(bytes:number)=>(bytes/2**20).toFixed(1)
type Installed={version:string|null,active:boolean,issues:Issue[],paths:Record<string,string|null>}
type Job={id:string,engine:Id,text:string,ratio:number|null,cancelled:boolean,setup:boolean}

const names:Record<Id,string>={'llama.cpp':'llama.cpp',basalt:'Basalt','basalt-ada':'Basalt-Ada','basalt-ampere':'Basalt-Ampere',strata:'Strata'}
const about:Record<Id,string>={
  'llama.cpp':'Best for beginners (works with Discover models).',
  basalt:'Very fast on RTX 50-series cards. Uses its own .basalt model packs.',
  'basalt-ada':'Basalt for RTX 40-series cards. Uses its own .basalt model packs.',
  'basalt-ampere':'Basalt for RTX 30-series (Ampere) cards. Uses .basalt model packs (non-FP8).',
  strata:'Runs very large models by sharing them between the graphics card and RAM. Downloads its own models.'
}
const builds:Record<string,[string,string]>={
  cuda:['CUDA','Fastest on NVIDIA cards. A bigger download, because it includes NVIDIA’s runtime files.'],
  vulkan:['Vulkan','Works on NVIDIA, AMD and Intel cards. A small download, and a little slower than CUDA on NVIDIA.'],
  rocm:['ROCm','AMD’s own platform for Radeon cards. Often faster than Vulkan on RX 7000 and 9000 cards, but supports fewer cards. If your card isn’t found, switch back to Vulkan.'],
  cpu:['CPU','Runs on the processor only. Works on any PC, but replies are much slower.']
}
const links:Record<string,string>={driver:'NVIDIA drivers ↗',cuda:'CUDA toolkit ↗',uv:'Get uv ↗'}

let data:Catalog|undefined
let job:Job|undefined
let chosen=''
const releases=new Map<Id,Release|string>(),asking=new Set<Id>()
const issues=new Map<Id,Issue[]>(),problems=new Map<Id,string>()
const welcome=get<HTMLDialogElement>('welcome')
const needed=get<HTMLDialogElement>('needEngine')
let waiting=''
const dismissed='pumice.welcome.dismissed'

function el(tag:string,text='',className=''){
  const node=document.createElement(tag)
  node.textContent=text
  if(className)node.className=className
  return node
}
function act(text:string,help:string,click:()=>unknown,className=''){
  const button=el('button',text,className) as HTMLButtonElement
  button.type='button'
  explainText(button,help)
  button.onclick=()=>void click()
  return button
}
const visit=(target:string)=>void invoke('engine_link',{target}).catch(report)
function gpuName(){
  if(!data?.gpu.name)return 'No supported graphics card found'
  return data.gpu.name.replace('GeForce ','').replace(/\((R|TM)\)/g,'')+(data.gpu.vram>=1024?` · ${Math.round(data.gpu.vram/1024)} GB VRAM`:'')
}
const ofEngine=(id:Id)=>data!.engines.find(e=>e.id===id)!
function build(id:Id){
  const found=releases.get(id)
  if(!found||typeof found==='string')return
  const wanted=id!=='llama.cpp'?found.variants[0]?.id:chosen||data!.variant
  return found.variants.find(v=>v.id===wanted)??found.variants[0]
}
// Release tags and installed versions differ only by a leading "v".
const outdated=(e:Engine)=>{
  const found=releases.get(e.id),plain=(v:string)=>v.replace(/^v/,'')
  return !!e.version&&!!found&&typeof found!=='string'&&plain(found.version)!==plain(e.version)
}

// --- Talking to the app
// Other forms keep a copy of the connection paths, so tell them what changed.
function changed(paths:Record<string,string|null>){
  document.dispatchEvent(new CustomEvent('pathchange',{detail:paths}))
}
export async function refreshEngines(){
  data=await invoke<Catalog>('engine_catalog')
  render()
  return data
}
function askGithub(id:Id,again=false){
  if(asking.has(id)||!again&&releases.has(id))return
  asking.add(id)
  releases.delete(id)
  void invoke<Release>('engine_release',{engine:id})
    .then(found=>releases.set(id,found),e=>releases.set(id,String(e)))
    .finally(()=>{asking.delete(id);render()})
}
function lookUp(again=false){
  for(const e of data?.engines??[])askGithub(e.id,again)
  render()
}
async function install(id:Id,variant:string){
  if(job)return
  const current:Job=job={id:crypto.randomUUID(),engine:id,text:'Connecting to GitHub…',ratio:0,cancelled:false,setup:false}
  problems.delete(id)
  issues.delete(id)
  render()
  const channel=new Channel<Progress>()
  channel.onmessage=event=>{
    if(job!==current||current.cancelled)return
    const part=event.total?(event.done??0)/event.total:null
    current.ratio=part
    current.setup=event.stage==='setup'
    current.text={
      download:`Downloading${(event.files??1)>1?` file ${event.file} of ${event.files}`:''}… ${Math.floor(100*(part??0))}% · ${mib(event.done??0)} of ${mib(event.total??0)} MiB · ${((event.speed??0)/1e6).toFixed(1)} MB/s`,
      verify:'Verifying SHA-256…',extract:'Extracting…',check:'Checking engine…',
      setup:'Finish the steps in the Strata installer window. Pumice continues when it closes.'
    }[event.stage]
    progress()
  }
  try{
    const result=await invoke<Installed>('engine_install',{id:current.id,engine:id,variant,channel})
    if(result.issues.length)issues.set(id,result.issues)
    changed(result.paths)
    toast(names[id]+' installed',result.issues.length?'A few things are still missing. See the list below it.'
      :result.active?'Ready to use.':'Your current engine stays in use. Press Use to switch.',result.issues.length?'warn':'ok')
    await catalog().catch(report)
  }catch(e){
    if(!current.cancelled)problems.set(id,String(e))
  }
  job=undefined
  await refreshEngines().catch(report)
}
function cancel(){
  if(!job||job.cancelled)return
  job.cancelled=true
  job.text='Cancelling…'
  progress()
  void invoke('discover_cancel',{id:job.id}).catch(report)
}
async function attempt(id:Id,work:()=>Promise<void>){
  problems.delete(id)
  try{await work()}catch(e){problems.set(id,String(e))}
  await refreshEngines().catch(report)
}
const use=(e:Engine)=>attempt(e.id,async()=>{
  const before=e.configured??data!.engines.find(o=>o.active&&o.id.startsWith('basalt')&&e.id.startsWith('basalt'))?.path
  const result=await invoke<{paths:Record<string,string|null>,restart:boolean}>('engine_use',{engine:e.id})
  changed(result.paths)
  if(result.restart)document.dispatchEvent(new Event('localbackend'))
  toast('Now using '+names[e.id],result.restart?'Reopen Pumice to switch from your server to this engine.'
    :before&&before!==e.path?'It replaces '+before:'New models load with it.',result.restart?'warn':'ok')
  await catalog().catch(report)
})
const uninstall=async(e:Engine)=>{
  const folder=e.path!.replace(/[\\/](bin[\\/])?[^\\/]+$/,'')
  if(await ask(`Uninstall ${names[e.id]}?`,'Uninstall',`This deletes ${folder} and everything in it. Your models and chats stay.`)===null)return
  await attempt(e.id,async()=>{
    const result=await invoke<{paths:Record<string,string|null>}>('engine_remove',{engine:e.id})
    issues.delete(e.id)
    changed(result.paths)
    toast(names[e.id]+' uninstalled','','ok')
    await catalog().catch(report)
  })
}
const recheck=(id:Id)=>attempt(id,async()=>{
  const left=await invoke<Issue[]>('engine_check',{engine:id})
  issues.set(id,left)
  toast(names[id],left.length?`${left.length} still missing.`:'Everything it needs is in place.',left.length?'warn':'ok')
})

// --- Drawing
function progress(){
  if(!job)return
  for(const box of document.querySelectorAll<HTMLElement>('.engineJob')){
    const bar=box.querySelector('progress')!
    // Without a value the bar shows that work is going on, but not how much is left.
    if(job.ratio===null)bar.removeAttribute('value')
    else bar.value=job.ratio
    box.querySelector('small')!.textContent=job.text
    box.querySelector('button')!.disabled=job.cancelled
  }
}
function jobBox(){
  const box=el('div','','engineJob'),bar=document.createElement('progress')
  bar.setAttribute('aria-label','Installing '+names[job!.engine])
  const note=el('small',job!.text)
  note.setAttribute('role','status')
  box.append(bar,note,act('Cancel','Stops the download and deletes what was fetched so far. Nothing else changes.',cancel))
  return box
}
function failure(id:Id,text:string){
  const box=el('div','','engineProblem')
  box.setAttribute('role','alert')
  box.append(el('small',text))
  const row=el('div','','engineActions')
  if(text.includes('Visual C++'))row.append(act('Get the Visual C++ runtime ↗','Opens Microsoft’s official download.',()=>visit('runtime')))
  row.append(act('Try again','Asks GitHub again.',()=>{problems.delete(id);askGithub(id,true);render()}),
    act('Open GitHub Releases ↗','Opens the official download page in your browser.',()=>visit(id+':releases')))
  box.append(row)
  return box
}
function checklist(id:Id){
  const box=el('div','','engineIssues')
  box.append(el('strong','Almost ready. It still needs:'))
  const list=document.createElement('ul')
  for(const item of issues.get(id)!){
    const row=document.createElement('li')
    row.append(el('span',item.title),el('small',item.detail))
    if(links[item.link])row.append(act(links[item.link],'Opens the official page in your browser.',()=>visit(item.link)))
    if(item.raw){
      const more=document.createElement('details'),raw=el('code',item.raw)
      const summary=el('summary','Technical details')
      explainText(summary,'The exact message from the engine, for troubleshooting.')
      more.append(summary,raw)
      row.append(more)
    }
    list.append(row)
  }
  box.append(list)
  if(ofEngine(id).state==='managed')box.append(act('Check again','Runs the engine’s own check once more.',()=>recheck(id)))
  return box
}
function state(e:Engine){
  const row=el('span','','pills')
  if(e.active)row.append(badge('In use','ok','Pumice starts this engine when you load one of its models.'))
  row.append(e.state==='managed'?badge('Installed (Managed)','ok','Pumice downloaded this copy and can update or uninstall it.')
    :e.state==='detected'?badge('Detected','quant','A copy you installed yourself. Pumice can use it but never changes it.\n'+(e.path??''))
    :badge('Not installed','size','Nothing is downloaded until you press Install.'))
  const card=data!.gpu.name?gpuName().split(' · ')[0]:'this PC'
  row.append(e.suits==='yes'?badge('Suits this PC','gpu','This engine works with '+card+'.')
    :e.suits==='maybe'?badge('Check your card','hybrid','It supports many AMD cards and some Intel ones. Its GitHub page lists them.')
    :e.id==='basalt-ampere'?badge('For RTX 30-series','large','This engine is made for RTX 30-series and RTX A-series cards, not for '+card+'.')
    :badge(e.id==='basalt'?'Needs RTX 50-series':e.id==='basalt-ada'?'Needs RTX 40-series':'Not for this card','large','This engine will not run on '+card+'.'))
  if(e.id==='llama.cpp'||data!.others.includes(e.id))row.append(badge('Recommended','recommended',e.id==='llama.cpp'
    ?'Runs any GGUF model from Discover. Start here if you are not sure.':'A faster choice for your card once you are comfortable. It uses its own model files.'))
  return row
}
function card(e:Engine,first:boolean){
  const box=el('article','','engineCard'),head=el('div','','engineHead'),pick=build(e.id),release=releases.get(e.id)
  box.dataset.engine=e.id
  const name=el('strong',names[e.id])
  explain(name,'engine:'+e.id)
  head.append(name)
  if(e.version)head.append(el('small',e.version+(e.variant&&builds[e.variant]&&e.id==='llama.cpp'?' · '+builds[e.variant][0]:'')))
  if(release&&typeof release!=='string')head.append(el('small',outdated(e)?release.version+' available':e.version?'Up to date':'Newest: '+release.version))
  box.append(head,state(e),el('p',about[e.id]))
  const facts=el('div','','engineFacts')
  facts.append(act('MIT License','Free to use. Opens the full license on GitHub.',()=>visit(e.id+':license'),'link'),
    act('github.com/'+e.repo+' ↗','The people who make this engine. Pumice downloads it straight from their releases.',()=>visit(e.id+':repo'),'link'))
  box.append(facts)
  const working=job?.engine===e.id
  // Builds of llama.cpp are a choice, with the one for this card already made.
  if(e.id==='llama.cpp'&&release&&typeof release!=='string'&&!working){
    const row=el('div','','engineBuilds')
    row.setAttribute('role','group')
    row.setAttribute('aria-label','llama.cpp build')
    for(const v of release.variants){
      const help=v.id==='vulkan'&&data!.gpu.vendor!=='Nvidia'?'Works on almost any graphics card. The safe choice for AMD and Intel cards, and a small download.':builds[v.id][1]
      const option=act(builds[v.id][0]+' · '+size(v.size),help+(v.id===data!.variant?'\nRecommended for your PC.':''),()=>{chosen=v.id;render()})
      option.setAttribute('aria-pressed',String(v.id===pick?.id))
      row.append(option)
    }
    box.append(row)
    if(data!.oldDriver)box.append(el('small','Update your NVIDIA driver to use the faster CUDA build.','hint'))
  }
  if(working)box.append(jobBox())
  else if(problems.has(e.id))box.append(failure(e.id,problems.get(e.id)!))
  else if(typeof release==='string')box.append(failure(e.id,release))
  if(!working){
    const row=el('div','','engineActions')
    const update=e.state!=='none'&&outdated(e),swap=e.state==='managed'&&e.id==='llama.cpp'&&pick&&pick.id!==e.variant
    if(e.state!=='managed'||update||swap){
      const verb=e.id==='strata'&&e.state==='none'?'Download & run installer':e.state==='none'||e.state==='detected'&&e.id!=='strata'?'Install':update?'Update':'Switch build'
      // A detected Strata that is current has nothing to install.
      if(!(e.id==='strata'&&e.state==='detected'&&!update)){
        const go=act(verb+(pick?' · '+size(pick.size):''),e.id==='strata'
          ?'Downloads Strata’s own installer, checks it, and opens it for you.'
          :'Downloads from GitHub, checks the file and sets it up. Needs about four times the download size in free disk space.',()=>install(e.id,pick!.id),first&&e.state==='none'?'primary':'')
        go.disabled=!!job||!pick
        if(!pick&&asking.has(e.id))go.textContent='Checking GitHub…'
        row.append(go)
      }
    }
    if(e.state!=='none'&&!e.active)row.append(act('Use','Makes Pumice run this engine from now on. Your files stay where they are.',()=>use(e)))
    if(e.state==='managed')row.append(act('Uninstall','Deletes the engine files that Pumice downloaded. Models and chats stay.',()=>uninstall(e)))
    for(const b of row.querySelectorAll('button'))b.disabled||=!!job
    if(row.childElementCount)box.append(row)
  }
  if(issues.get(e.id)?.length&&!working)box.append(checklist(e.id))
  return box
}
function models(e:Engine){
  const box=el('div','','engineNext')
  if(e.id==='llama.cpp'){
    box.append(act('Browse Models (Discover)','Opens Discover, which marks the files that suit this PC.',()=>{closeWelcome();get('discoverOpen').click()},'primary'),
      act('Pick existing GGUF folder','Already have .gguf files? Choose the folder they are in.',()=>folder('pick_gguf_folder','gguf'),'link'))
  }else if(e.id==='strata'){
    box.append(el('p','Open Strata once and choose a model there. It then appears in Pumice’s model menu.'),
      act('Done','Closes this window.',closeWelcome,'primary'))
  }else{
    box.append(el('p','Basalt uses .basalt model packs. Its GitHub page links to them.'+(e.id==='basalt-ampere'?' Choose packs without FP8.':'')),
      act('Pick .basalt folder','Choose the folder that holds your .basalt files.',()=>folder('pick_basalt_folder','models'),'primary'),
      act('Find model packs ↗','Opens the engine’s GitHub page.',()=>visit(e.id+':repo'),'link'))
  }
  return box
}
async function folder(command:string,key:string){
  try{
    const path=await invoke<string|null>(command)
    if(!path)return
    changed({[key]:path})
    closeWelcome()
    await catalog().catch(report)
    get('models').click()
  }catch(e){report(e)}
}
function render(){
  if(!data)return
  // Redrawing replaces the buttons, so put the keyboard focus back on the same one.
  const focused=document.activeElement as HTMLElement|null,host=focused?.closest<HTMLElement>('.engineCard,#welcomeNext')
  const at=host?[...host.querySelectorAll('button')].indexOf(focused as HTMLButtonElement):-1
  const root=host?.closest('#welcome')?'#welcome ':'#engineManager ',engine=host?.dataset.engine
  get('engineGpu').textContent=get('welcomeGpu').textContent=gpuName()
  get('engineList').replaceChildren(...data.engines.map(e=>card(e,false)))
  if(welcome.open){
    const open=welcome.querySelector('details')?.open??false
    // llama.cpp runs without a graphics card too. Basalt does not start until its list is empty.
    const done=data.engines.find(e=>e.active&&(e.id==='llama.cpp'||!issues.get(e.id)?.length))
    get('welcomeStep1').classList.toggle('done',!!done)
    get('welcomeStep2').classList.toggle('done',!done)
    get('welcomeEngine').hidden=!!done
    get('welcomeDone').hidden=!done
    get('welcomeDone').textContent=done?names[done.id]+' is installed and ready.':''
    get('welcomeNext').replaceChildren(...(done?[models(done)]:[]))
    if(!done){
      const [main,...rest]=data.engines,more=document.createElement('details')
      const summary=el('summary','Other engines (Basalt, Basalt-Ada, Basalt-Ampere, Strata)')
      explainText(summary,'For enthusiasts. These can be faster on some cards, but use their own model files.')
      more.open=open
      more.append(summary,...rest.map(e=>card(e,false)))
      get('welcomeEngine').replaceChildren(card(main,true),more)
    }
  }
  if(needed.open)drawNeeded()
  progress()
  if(at>=0){
    const target=engine?document.querySelector(`${root}[data-engine="${engine}"]`):get('welcomeNext')
    const buttons=target?.querySelectorAll('button')
    const next=buttons?.[Math.min(at,buttons.length-1)]??(welcome.open?get('welcomeManual'):null)
    next?.focus()
  }else if(welcome.open&&!welcome.contains(document.activeElement))get('welcomeManual').focus()
}

// --- A GGUF model without llama.cpp
function leaveNeeded(){
  needed.close()
  const hub=get<HTMLDialogElement>('discover')
  if(hub.open)hub.close()
}
async function needLlama(file:string){
  if(needed.open)return
  const found=(await refreshEngines()).engines.find(e=>e.id==='llama.cpp')!
  if(found.state!=='none')return report('llama.cpp could not start this model. Try again, or check Settings › Engine.')
  waiting=file
  needed.showModal()
  askGithub('llama.cpp')
  render()
}
// After a download. Servers and engines that are already set up need nothing.
export async function offerLlama(file:string){
  const info=await invoke<{kind:string}>('connection_info')
  if(info.kind!=='managed')return
  const found=(await refreshEngines()).engines.find(e=>e.id==='llama.cpp')!
  if(found.state==='none'&&!found.configured)await needLlama(file)
}
function drawNeeded(){
  const id='llama.cpp',release=releases.get(id),pick=build(id)
  if(!job&&ofEngine(id).state!=='none'){
    leaveNeeded()
    void loadFile(waiting).catch(report)
    return
  }
  const box=get('needBody'),working=job?.engine===id
  box.replaceChildren(el('p','llama.cpp is the free program that runs this model. Pumice downloads it from its official GitHub page, checks it, and then loads your model.'))
  if(pick)box.append(el('small',`The ${builds[pick.id][0]} build suits ${data!.gpu.name?gpuName().split(' · ')[0]:'this PC'}.`))
  const problem=problems.get(id)??(typeof release==='string'?release:'')
  if(working)box.append(jobBox())
  else if(problem)box.append(failure(id,problem))
  else if(job)box.append(el('small','Another engine is still being installed. You can continue when it is done.'))
  const row=el('div','','engineActions')
  if(!working){
    const go=act('Install llama.cpp (Recommended)'+(pick?' · '+size(pick.size):''),'Downloads the build that suits this PC, checks it and sets it up. Your model loads when it is ready.',()=>install(id,pick!.id),'primary')
    go.disabled=!!job||!pick
    row.append(go)
  }
  row.append(act('Open Engine Settings','Lets you pick another build, or point Pumice to a copy you already have.',openEngines))
  box.append(row)
  if(!needed.contains(document.activeElement)||document.activeElement===needed)(box.querySelector<HTMLButtonElement>('button:enabled')??get('needClose')).focus()
}
async function openEngines(){
  leaveNeeded()
  if(document.documentElement.classList.contains('mini'))await setMini(false)
  showTab('tabEngine')
  openDrawer('preferences')
  get<HTMLDetailsElement>('engineManager').open=true
}

// --- First run
function closeWelcome(){welcome.close()}
// Returns whether the setup window was opened. It appears only when there is nothing to run models with.
export async function welcomeIfNew(servers:()=>Promise<unknown[]>,first=false){
  const found=await refreshEngines()
  let seen=false
  try{seen=!!localStorage.getItem(dismissed)}catch{}
  // A first run still welcomes people who have another app's engine installed: they have no model in Pumice yet.
  if((found.ready&&!first)||seen||(await servers()).length||document.querySelector('dialog[open]'))return false
  welcome.showModal()
  lookUp()
  welcome.querySelector<HTMLButtonElement>('.primary')?.focus()
  return true
}
export function wireEngines(){
  // Closing the window by any route counts as an answer. Settings keeps the same tools.
  welcome.addEventListener('close',()=>{try{localStorage.setItem(dismissed,'yes')}catch{}})
  get('welcomeClose').onclick=closeWelcome
  get('needClose').onclick=()=>needed.close()
  document.addEventListener('engineneeded',e=>void needLlama((e as CustomEvent<string>).detail).catch(report))
  get('welcomeManual').onclick=()=>{
    closeWelcome()
    showTab('tabEngine')
    openDrawer('preferences')
    get('advancedPaths').closest('details')!.open=true
    get('detectServers').click()
  }
  get('engineRefresh').onclick=()=>{void refreshEngines().then(()=>lookUp(true)).catch(report)}
  // Opening the list is what contacts GitHub, so editing other settings never does.
  const manager=get<HTMLDetailsElement>('engineManager')
  manager.ontoggle=()=>{
    if(manager.open)void refreshEngines().then(()=>lookUp()).catch(e=>{get('engineList').textContent=String(e)})
  }
  window.addEventListener('pagehide',cancel)
}
