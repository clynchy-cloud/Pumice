import {state, effort, fields, get, type Model, ui, save, error, systemPrompt, compactBtn, exportMdBtn, active, exportJsonBtn, preferences} from './state'
import {invoke} from './ipc'
import {icon} from './art'
import {selectionChanged, report} from './engine'

import {savedFile} from './preferences'
import {refreshCacheNotice} from './cacheNotice'
import {outputCap} from './protocol'
import {requestNotificationPermission, playChime, toast} from './notify'
import {runCompaction, exportSingleChat} from './chat'
import {setMini} from './desktop'
import {openDrawer} from './dialogs'

export function sampling(){return state.effort==='Off'?state.direct:state.thinking}
export function showSampling(){
  for(const field of fields) get<HTMLInputElement>(field).value=String(sampling()[field])
}

export async function catalog(){
  const models=await invoke<Model[]>('models')
  if(ui.attachedModel&&!models.some(m=>m.file===ui.attachedModel?.file))models.unshift(ui.attachedModel)
  selectionChanged(models.some(m=>!m.storageOnly&&m.file===state.selected)?state.selected:'')
  const menu=get('catalog')
  menu.replaceChildren()
  if(!models.length) menu.textContent='No local models found'
  get('selection').textContent='Select model'
  for(const model of models){
    const button=document.createElement('button')
    const name=document.createElement('strong')
    name.textContent=model.name
    button.append(model.engine,name)
    button.title=model.file
    if(model.storageOnly){
      button.disabled=true
      button.title='Configure the GGUF folder in Settings to enable launching.'
    }
    if(!model.storageOnly&&state.selected===model.file){
      button.className='active'
      get('selection').textContent=model.engine+' · '+model.name
    }
    button.onclick=()=>{
      state.selected=model.file
      selectionChanged(model.file)
      get('picker').hidePopover()
      save()
      void catalog().catch(error)
    }
    if(!model.local){menu.append(button);continue}
    const row=document.createElement('div')
    row.className='installedRow'
    const remove=document.createElement('button')
    remove.className='uninstall'
    remove.title='Uninstall '+model.file
    remove.setAttribute('aria-label',remove.title)
    remove.innerHTML=icon('trash')
    remove.onclick=()=>{
      get('picker').hidePopover?.()
      void uninstall(model.file)
    }
    row.append(button,remove)
    menu.append(row)
  }
}
type Removal={file:string,path:string,size:number,parts:{path:string,size:number}[]}
const formatSize=(bytes:number)=>(bytes/1024**3).toFixed(3)+' GiB ('+bytes.toLocaleString()+' bytes)'
let reviewing=false

export async function uninstall(file:string){
  if(reviewing)return
  reviewing=true
  try{
    const info=await invoke<Removal>('model_delete_info',{file})
    const modal=get<HTMLDialogElement>('removeModel')
    get('removeName').textContent=info.file
    get('removePath').textContent=info.path
    get('removeSize').textContent=formatSize(info.size)
    const parts=get('removeParts')
    parts.replaceChildren()
    for(const part of info.parts){
      const label=document.createElement('div')
      label.textContent='Partial download · '+formatSize(part.size)+'\n'+part.path
      parts.append(label)
    }
    modal.returnValue='cancel'
    const accepted=await new Promise<boolean>(resolve=>{
      modal.onclose=()=>resolve(modal.returnValue==='delete')
      get('removeCancel').onclick=()=>modal.close('cancel')
      get('removeConfirm').onclick=()=>modal.close('delete')
      modal.showModal()
    })
    if(!accepted){await invoke('cancel_model_delete');return}
    const result=await invoke<{freed:number,warnings:string[]}>('delete_model',{file})
    if(state.selected===file){state.selected='';save()}
    document.dispatchEvent(new CustomEvent('modelremoved',{detail:file}))
    toast('Model deleted','Freed '+formatSize(result.freed),'ok')
    for(const warning of result.warnings)toast('Partial file kept',warning,'warn')
    await catalog().catch(report)
  }catch(e){toast('Model kept',String(e),'warn')}
  finally{reviewing=false}
}

export function wireSettings(){
  const maxOutput=get<HTMLInputElement>('maxOutput')
  state.maxOutput=outputCap(state.maxOutput)
  maxOutput.value=String(state.maxOutput)
  maxOutput.onchange=()=>{
    if(maxOutput.value&&maxOutput.checkValidity()){
      state.maxOutput=maxOutput.valueAsNumber
      save()
    }
    maxOutput.value=String(state.maxOutput)
  }
  effort.value=state.effort
  effort.onchange=()=>{state.effort=effort.value;showSampling();save()}
  showSampling()
  for(const field of fields){
    const input=get<HTMLInputElement>(field)
    input.onchange=()=>{
      if(input.value && input.checkValidity()){sampling()[field]=input.valueAsNumber;save()}
      showSampling()
    }
  }
  systemPrompt.value=state.system
  const preset=get<HTMLSelectElement>('preset')
  const presets:Record<string,string>={Default:'',Concise:'Give a concise, direct answer. Preserve essential details.',Developer:'Act as a software engineering assistant. Explain tradeoffs and provide tested examples when possible.'}
  preset.value=Object.keys(presets).find(key=>presets[key]===state.system)??'Custom'
  preset.dispatchEvent(new Event('sync'))
  preset.onchange=()=>{
    if(preset.value==='Custom')return
    systemPrompt.value=state.system=presets[preset.value]
    save()
  }
  systemPrompt.oninput=()=>{preset.value='Custom';preset.dispatchEvent(new Event('sync'));state.system=systemPrompt.value;save()}
  const autoCompactInput=get<HTMLInputElement>('autoCompact')
  autoCompactInput.checked=state.autoCompact
  autoCompactInput.onchange=()=>{state.autoCompact=autoCompactInput.checked;save()}
  const cold=get<HTMLInputElement>('coldNotice')
  cold.checked=state.coldNotice
  cold.onchange=()=>{state.coldNotice=cold.checked;refreshCacheNotice();save()}
  const notificationsInput=get<HTMLInputElement>('notifications')
  notificationsInput.checked=state.notifications
  notificationsInput.onchange=()=>{
    state.notifications=notificationsInput.checked
    if(state.notifications)requestNotificationPermission()
    save()
  }
  const soundInput=get<HTMLInputElement>('sound')
  soundInput.checked=state.sound
  soundInput.onchange=()=>{
    state.sound=soundInput.checked
    if(state.sound)playChime()
    save()
  }
  compactBtn.onclick=()=>void runCompaction(false)
  exportMdBtn.onclick=()=>{const c=active();if(c)void exportSingleChat(c,'md')}
  exportJsonBtn.onclick=()=>{const c=active();if(c)void exportSingleChat(c,'json')}
  get('backup').onclick=async()=>{
    const result=get('result')
    result.title=''
    ui.resultDirty=true
    result.textContent='Backing up…'
    save()
    await ui.pending
    if(ui.failed){result.textContent='Save failed. Backup skipped.';return}
    try{
      const savedPath=await invoke<string>('backup')
      savedFile(result,'Saved',savedPath)
      toast('Workspace backed up',savedPath,'ok')
    }catch(e){
      result.textContent=String(e)
      report(e)
    }
  }
  for(const toggle of [get('settings'),get('options')]){
    toggle.onclick=async()=>{
      if(preferences.hidden&&document.documentElement.classList.contains('mini'))await setMini(false)
      ui.settingsOpener=toggle
      openDrawer(Boolean(preferences.hidden)?'preferences':null)
    }
  }

}
