import {state, effort, fields, defaults, get, ui, save, error, systemPrompt, compactBtn, exportMdBtn, active, exportJsonBtn, preferences} from './state'
import {invoke} from './ipc'
import {report} from './engine'

import {savedFile} from './preferences'
import {refreshCacheNotice} from './cacheNotice'
import {outputCap,advancedSampling,stopSequences,type Sampling} from './protocol'
import {requestNotificationPermission, playChime, toast} from './notify'
import {runCompaction, exportSingleChat} from './chat'
import {setMini} from './desktop'
import {openDrawer} from './dialogs'

const optionalNumbers=['minP','repeatPenalty','seed'] as const
export function sampling():Sampling{return state.effort==='Off'?state.direct:state.thinking}
export function showSampling(){
  const current=sampling()
  for(const field of fields)get<HTMLInputElement>(field).value=String(current[field])
  const {min_p,repeat_penalty,seed,stop}=advancedSampling(current)
  const optional={minP:min_p,repeatPenalty:repeat_penalty,seed}
  for(const field of optionalNumbers)get<HTMLInputElement>(field).value=String(optional[field]??'')
  get<HTMLTextAreaElement>('stopSequences').value=stop?.join('\n')??''
}

export function wireSettings(){
  const maxOutput=get<HTMLInputElement>('maxOutput')
  state.maxOutput=outputCap(state.maxOutput)
  maxOutput.value=String(state.maxOutput)
  maxOutput.onchange=()=>{
    if(maxOutput.value&&maxOutput.checkValidity()){
      state.maxOutput=outputCap(maxOutput.valueAsNumber)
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
  for(const field of optionalNumbers){
    const input=get<HTMLInputElement>(field)
    input.onchange=()=>{
      const current=sampling()
      if(!input.checkValidity()||(field==='seed'&&input.value&&!Number.isSafeInteger(input.valueAsNumber))){
        input.reportValidity()
        showSampling()
        return
      }
      if(!input.value||(field==='minP'&&input.valueAsNumber===0))delete current[field]
      else current[field]=input.valueAsNumber
      showSampling()
      save()
    }
  }
  const stop=get<HTMLTextAreaElement>('stopSequences')
  stop.onchange=()=>{
    const values=stopSequences(stop.value)
    if(values.length)sampling().stop=values
    else delete sampling().stop
    showSampling()
    save()
  }
  get('resetGeneration').onclick=()=>{
    state.maxOutput=defaults.maxOutput
    state.direct={...defaults.direct}
    state.thinking={...defaults.thinking}
    maxOutput.value=String(state.maxOutput)
    showSampling()
    save()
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
      // Keyboard users land in the panel they opened, not behind the rest of the window.
      if(!preferences.hidden)(preferences.querySelector<HTMLElement>('[role=tab][aria-selected=true]')??get('settingsClose')).focus()
    }
  }

}
