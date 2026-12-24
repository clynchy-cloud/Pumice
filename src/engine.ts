import {invoke} from './ipc'
import {notify} from './notify'
import {explainText} from './help'

import {limit,modelLabel,setContext} from './protocol'
type Status = { busy?:boolean,pid?:number|null,mtp?:number,context?:number,vramTotal?:number,ramTotal?:number|null,vramSource?:string|null,kvCapacity?:number|null,missing?:string[],caps?:{basalt:boolean,count:boolean,vision?:boolean,reasoning:boolean,unload:boolean,topK:boolean,efforts?:string[]|null}, attached?:boolean, file:string|null, id:string|null, vram:number|null, ram:number|null }
const launch=document.querySelector<HTMLButtonElement>('#launch')!
const unload=document.querySelector<HTMLButtonElement>('#unload')!
const phase=document.querySelector<HTMLElement>('#phase')!
const alert=document.querySelector<HTMLElement>('#engineError')!
let active:Status={file:null,id:null,vram:null,ram:null}
let selection=''
let onAttach:((file:string,id:string|null)=>void)|undefined
let changing=''
let target:string|undefined
export const engineChanging=()=>Boolean(changing)
// `target` is the model being loaded while a switch is in progress.
export const engineState=()=>({file:active.file,id:active.id&&modelLabel(active.id),vram:active.vram,attached:!!active.attached,busy:!!changing||!!active.busy||locked,target})
let pendingLoad=false
let timer:number|undefined
let generation=0
let engineEpoch=0
let locked=false

export function gauge(el:HTMLElement,ratio:number){
  const pct=Math.min(100,ratio*100)
  el.style.setProperty('--fill',pct+'%')
  el.classList.toggle('warn',pct>=72&&pct<90)
  el.classList.toggle('crit',pct>=90)
}
export function running(){
  if(changing||active.busy||!active.file||!active.id||active.file!==selection)return null
  return {model:active.id,cacheKey:JSON.stringify([active.file,active.id,active.pid,engineEpoch]),vision:active.caps?.vision,count:active.caps?.count,basalt:active.caps?.basalt??active.file.toLowerCase().endsWith('.basalt')}
}
export function lockEngine(value:boolean){
  locked=value
  document.querySelector<HTMLButtonElement>('#models')!.disabled=value
  display()
}

function offerEfforts(listed?:string[]|null){
  const menu=document.querySelector<HTMLSelectElement>('#effort')!
  for(const option of menu.options){
    const level=option.text.toLowerCase()
    option.hidden=option.disabled=!!listed?.length&&level!=='off'&&!listed.includes(level)&&!(level==='xhigh'&&listed.includes('max'))
  }
  if(menu.selectedOptions[0]?.disabled){
    menu.value='High'
    menu.dispatchEvent(new Event('change'))
  }
}
function display(){
  launch.textContent=active.file?'Switch':'Load'
  launch.hidden=!selection || !!changing || active.file===selection
  launch.disabled=locked || !!active.busy
  unload.hidden=!active.file||active.caps?.unload===false
  document.getElementById('topK')!.parentElement!.hidden=active.caps?.topK===false
  document.getElementById('effort')!.parentElement!.hidden=active.caps?.reasoning===false
  offerEfforts(active.caps?.efforts)
  unload.disabled=locked || !!changing || !!active.busy
  document.dispatchEvent(new Event('enginechange'))
  phase.textContent=changing || (active.busy?'Switching…':active.id?(active.attached?'Attached':'Ready'):active.file?'Loading…':'No model loaded')
  explainText(phase,(active.id&&!changing?modelLabel(active.id)+'\n':'')+(changing||active.busy||active.file&&!active.id
    ?'The model is being loaded or unloaded. Large models can take a few minutes.'
    :active.id?(active.attached
      ?'Attached: Pumice connected to a model that was already running, so nothing had to load.'
      :'Ready: the model is loaded and waiting for your message.')
    :'Pumice has unloaded its model. Pick one from the menu on the left.'))
  const mtp=document.getElementById('mtp')!
  mtp.hidden=typeof active.mtp!=='number'
  if(!mtp.hidden)mtp.textContent='MTP '+Math.round(active.mtp!*100)+'%'
  phase.parentElement!.classList.toggle('ready',!!active.id && !changing)
  phase.parentElement!.classList.toggle('busy',!!changing || !!active.file && !active.id)
  for(const key of ['vram','ram'] as const){
    const value=active[key]
    document.getElementById(key)!.textContent=key.toUpperCase()+' '+(value===null?'—':(value/1024).toFixed(1)+'G')
  }
  explainText(document.getElementById('vram')!,'Memory in use on your graphics card, by every app. Models run fastest when they fit here.\n'+
    (active.vram===null?'No GPU memory reading. The engine and the NVIDIA driver report none.':
    `GPU memory ${Math.round(active.vram)} / ${Math.round(active.vramTotal??0)} MiB, from the ${active.vramSource??'NVIDIA driver'}`+
    (active.kvCapacity?`\nKV cache capacity: ${active.kvCapacity.toLocaleString('en-US')} tokens`:'')))
  const notice=document.getElementById('engineNotice')!
  const missing=active.id?active.missing??[]:[]
  notice.hidden=!missing.length
  notice.textContent=missing.includes('context')?'Context assumed':'Status incomplete'
  notice.title=[
    missing.includes('context')?`The engine did not report its context size. Using ${limit.toLocaleString('en-US')} tokens.`:'',
    missing.includes('vision')?'The engine did not report image support. Images may be rejected.':''
  ].filter(Boolean).join('\n')
  gauge(document.getElementById('vram')!,active.vramTotal?(active.vram??0)/active.vramTotal:0)
  gauge(document.getElementById('ram')!,active.ramTotal?(active.ram??0)/active.ramTotal:0)
  explainText(document.getElementById('ram')!,'Memory in use on this PC, by every app. Parts of a model that do not fit on the graphics card run from here, more slowly.'+
    (active.ram!==null&&active.ramTotal?`\nRAM ${Math.round(active.ram)} / ${Math.round(active.ramTotal)} MiB`:''))
}
export function selectionChanged(file:string){
  selection=file
  display()
}
export function report(reason:unknown){
  const text=String(reason)
  alert.textContent=text
  alert.title='Dismiss'
  alert.hidden=false
  notify({title:'Pumice error',body:text,kind:'error',onlyUnfocused:true})
}
// An error about an earlier prompt or chat is stale once the next reply starts or another chat opens.
export function clearReport(){alert.hidden=true}
async function refresh(){
  const cycle=++generation
  clearTimeout(timer)
  if(document.hidden) return
  try{
    const status=await invoke<Status>('inspect')
    if(cycle!==generation)return
    // Mid-switch, only the gauges are meaningful. Keep the last known engine on screen.
    if(changing||status.busy){
      active={...active,busy:status.busy,vram:status.vram,ram:status.ram,ramTotal:status.ramTotal,vramTotal:status.vramTotal}
      display()
      timer=window.setTimeout(refresh,1500)
      return
    }
    const wasLoading=pendingLoad || (!!active.file && !active.id)
    // One unanswered poll must not reset a limit this engine already reported.
    if(status.id&&status.id===active.id&&status.file===active.file&&status.missing?.length){
      const vision=active.caps?.vision
      if(status.missing.includes('context')&&!active.missing?.includes('context')&&active.context)status.context=active.context
      if(status.missing.includes('vision')&&!active.missing?.includes('vision')&&status.caps&&typeof vision==='boolean')status.caps.vision=vision
      status.missing=status.missing.filter(field=>active.missing?.includes(field)||(field==='context'?!active.context:typeof vision!=='boolean'))
    }
    const connected=status.attached && status.file && active.file!==status.file
    if(active.id!==status.id||active.file!==status.file||active.pid!==status.pid)engineEpoch++
    active=status
    setContext(status.context)
    if(!locked){
      const usage=document.getElementById('usage')!
      const size=status.context||131072
      usage.textContent=(usage.textContent??'—').split(' / ')[0]+' / '+(size%1024===0?size/1024+'K':size.toLocaleString('en-US'))
    }
    if(connected&&status.file)onAttach?.(status.file,status.id)
    if(status.id && wasLoading){
      pendingLoad=false
      notify({title:'Model loaded',body:modelLabel(status.id),kind:'ok'})
    }else if(!status.file){
      pendingLoad=false
    }
  }catch(reason){
    if(cycle!==generation)return
    if(!changing){
      pendingLoad=false
      active={...active,file:null,id:null}
      report(reason)
    }
  }
  display()
  if(!document.hidden)timer=window.setTimeout(refresh,active.file && !active.id?1500:5000)
}
// Resolves to whether the engine did as asked. Failures are already on screen.
async function change(file:string|null){
  if(changing||locked)return false
  let done=true
  ++generation
  engineEpoch++
  clearTimeout(timer)
  alert.hidden=true
  pendingLoad=!!file
  target=file??undefined
  changing=file?(active.file?'Switching…':'Starting…'):'Freeing GPU…'
  display()
  void refresh()
  try{await invoke('control',{file})}
  catch(reason){
    done=false
    pendingLoad=false
    // A missing llama.cpp gets a window that installs it, not an error.
    if(file&&String(reason).startsWith('llama.cpp is needed'))document.dispatchEvent(new CustomEvent('engineneeded',{detail:file}))
    else report(reason)
  }
  finally{
    changing=''
    target=undefined
    display()
    await refresh()
  }
  return done
}
export const unloadModel=()=>change(null)
export const loadModel=(file:string)=>change(file)
export function startMonitor(attached:(file:string,id:string|null)=>void){
  onAttach=attached
  alert.onclick=()=>alert.hidden=true
  launch.onclick=()=>{if(selection)void change(selection)}
  unload.onclick=()=>void change(null)
  document.addEventListener('visibilitychange',refresh)
  void refresh()
}