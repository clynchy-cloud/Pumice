import {hydrateChat, get, dialog, promptModal, ui, save, title, state, draft, type CloseBehavior} from './state'
import {busy, cancel} from './inference'
import {invoke} from './ipc'
import {type Turn, type Chat} from './protocol'
import {selectNode, ensureTree} from './tree'
import {button} from './view'
import {running, report, unloadModel, engineChanging, engineState} from './engine'
import {openChat, submit} from './composer'
import {toast} from './notify'
import {formatBytes} from './knowledge'
import {ask, openDrawer} from './dialogs'
import {dictate, silence, speak, offerVoiceModel} from './speech'
import {insertIntoDraft} from './library'
import {explain} from './help'
import {applyAppearance, type Appearance, cleanAppearance, themes, accents, isHex} from './appearance'
import {showTab, savedFile} from './preferences'
import {wireQuickChat} from './quickChat'
import {shortcutFromEvent} from './shortcut'

export const quit=get<HTMLDialogElement>('quit')
export let closing=false
const remember=get<HTMLInputElement>('quitRemember'),closeSetting=get<HTMLSelectElement>('closeBehavior')
// While Pumice is quitting the dialog only reports progress. Its choices return if something fails.
function describeQuit(held:boolean,quitting:boolean){
  const {id,busy:changing,vram}=engineState()
  quit.toggleAttribute('data-quitting',quitting)
  get('quitTray').hidden=!held
  get('quitNote').hidden=!held
  get('quitTitle').textContent=quitting?'Quitting Pumice':held?'Model still using GPU':'Quit Pumice?'
  get('quitUnloadLabel').textContent=held?'Unload Model & Quit':'Quit'
  get('quitHint').textContent=quitting?'Pumice closes by itself when this is done.'
    :!held?'Pumice could not close. The reason is below.'
    :changing||!id?'A model is being loaded or unloaded.'
    :id+' is loaded'+(vram?`, and about ${(vram/1024).toFixed(1)} GB of your graphics memory is in use.`:'.')
}
const modelHeld=()=>{const now=engineState();return !!now.file||now.busy}
function showQuit(held:boolean,quitting:boolean){
  if(quit.open||get<HTMLDialogElement>('updateProgress').open)return
  get('quitStatus').hidden=true
  remember.checked=false
  describeQuit(held,quitting)
  if(dialog.open)dialog.close('cancel')
  if(promptModal.open)promptModal.close('cancel')
  quit.showModal()
}
// Ends the current reply, so its text is saved before the engine goes away.
async function settle(){
  if(busy())cancel()
  for(let i=0;i<100&&(busy()||ui.attaching);i++)await new Promise(resolve=>setTimeout(resolve,50))
  if(busy()||ui.attaching)throw Error('Finishing the current request. Try again shortly.')
}
const showWindow=()=>void invoke('show_window').catch(()=>{})
export async function finishQuit(keep:boolean){
  if(closing)return
  closing=true
  const buttons=quit.querySelectorAll('button')
  const status=get('quitStatus')
  buttons.forEach(b=>b.disabled=true)
  status.hidden=false
  status.textContent=keep?'Saving conversation…':'Unloading the model…'
  describeQuit(false,true)
  try{
    await settle()
    if(ui.writeTimer)save()
    await ui.pending
    if(ui.failed)throw Error('Workspace save failed. Resolve the save error before quitting.')
    await invoke('quit',{keep})
  }catch(reason){
    status.textContent=String(reason)
    closing=false
    describeQuit(modelHeld(),false)
    buttons.forEach(b=>b.disabled=false)
    showWindow()
  }
}
// Tray actions. The window may be hidden, so anything that goes wrong brings it back.
function quitFromTray(keep:boolean){
  if(get<HTMLDialogElement>('updateProgress').open){showWindow();return}
  showQuit(false,true)
  void finishQuit(keep)
}
async function hideToTray(){
  quit.close()
  try{await invoke('hide_window')}catch(reason){report(reason)}
}
// Closing the window while a model is loaded, loading or unloading.
window.addEventListener('pumice-close',()=>{
  if(closing)return
  if(state.closeBehavior==='tray')void hideToTray()
  else if(state.closeBehavior==='unload_quit')quitFromTray(false)
  else{showWindow();showQuit(true,false)}
})
function rememberChoice(choice:CloseBehavior){
  if(!remember.checked)return
  state.closeBehavior=closeSetting.value=choice
  closeSetting.dispatchEvent(new Event('sync'))
  save()
}
window.addEventListener('pumice-quit-keep',()=>quitFromTray(true))
window.addEventListener('pumice-quit-unload',()=>quitFromTray(false))
window.addEventListener('pumice-unload',async()=>{
  if(closing||engineChanging())return
  try{
    await settle()
    if(!await unloadModel()||ui.failed)showWindow()
    else if(document.hidden)window.dispatchEvent(new Event('pumice-flush'))
  }catch(reason){report(reason);showWindow()}
})
window.addEventListener('pumice-flush',()=>{
  if(get<HTMLDialogElement>('updateProgress').open)return
  if(ui.failed){void invoke('quit',{keep:true}).catch(report);return}
  void finishQuit(true).then(()=>{if(!closing&&!quit.open)quit.showModal()})
})
quit.oncancel=e=>{if(closing)e.preventDefault()}
get('quitCancel').onclick=()=>quit.close()
get('quitUnload').onclick=()=>{rememberChoice('unload_quit');void finishQuit(false)}
get('quitTray').onclick=()=>{rememberChoice('tray');void hideToTray()}

// --- Milestone 10: crash recovery ---
export type Journal={chatId:string,nodeId:string,title:string,turn:Turn}
export let journal=Promise.resolve()
export let journalBusy=false,journalAt=-500
export let lost:Journal|null=null
// Rewrites one small file at most twice a second, after the chat itself has been saved.
export function journalTurn(chat:Chat,nodeId:string,turn:Turn){
  const now=performance.now()
  if(chat.temp||journalBusy||now-journalAt<500)return
  journalBusy=true
  journalAt=now
  journal=Promise.all([journal,ui.pending])
    .then(()=>invoke<void>('journal_save',{entry:{chatId:chat.id,nodeId,title:title(chat),turn}}))
    .catch(()=>{})
    .finally(()=>{journalBusy=false})
}
// Keeps the journal if the finished chat could not be saved.
export function clearJournal(){
  journal=Promise.all([journal,ui.pending])
    .then(()=>ui.failed?undefined:invoke<void>('journal_save',{entry:null}))
    .catch(()=>{})
}
export async function findInterrupted(){
  const entry=await invoke<Journal|null>('journal_load').catch(()=>null)
  if(!entry?.turn||!entry.chatId)return
  const size=(t:Turn)=>t.text.length+(t.thought?.length??0)
  const target=state.chats.find(c=>c.id===entry.chatId)
  if(target?._lazy)await hydrateChat(target)
  const stored=state.chats.find(c=>c.id===entry.chatId)?.nodes?.[entry.nodeId]?.turn
  // The reply finished and was saved. Only the cleanup was missed.
  if(stored?.total!==undefined&&size(stored)>=size(entry.turn)){clearJournal();return}
  lost=entry
  get('recovery').querySelector('span')!.textContent=`Interrupted response in “${entry.title}”`
  get('recovery').hidden=false
}
// Puts the partial text back where it belongs, or in a new chat if that place is gone.
export function restoreLost(){
  if(!lost)return null
  const {chatId,nodeId,title:name,turn}=lost
  lost=null
  get('recovery').hidden=true
  turn.notice='Interrupted. Recovered after restart.'
  for(const step of turn.steps??[])if(step.status==='running')step.status='cancelled'
  let chat=state.chats.find(c=>c.id===chatId)
  if(chat?.nodes?.[nodeId]){
    chat.nodes[nodeId].turn=turn
    selectNode(chat,nodeId)
  }else{
    chat={id:crypto.randomUUID(),draft:'',files:[],turns:[turn],title:'Recovered · '+name}
    ensureTree(chat)
    state.chats.unshift(chat)
  }
  save()
  clearJournal()
  return {chat,turn,parentId:chat.nodes?.[nodeId]?.parentId}
}
export async function resumeLost(){
  if(!running())return report('Load a model first.')
  if(busy()||ui.attaching)return report('Finish the current request first.')
  const found=restoreLost()
  if(!found)return
  openChat(found.chat.id)
  // With no answer text yet there is nothing to continue, so ask again from the same message.
  if(!found.turn.text&&found.parentId){
    selectNode(found.chat,found.parentId)
    return submit({keepDraft:true,existingUser:true,parentId:found.parentId})
  }
  await submit({keepDraft:true,steeredTurn:{role:'user',text:'Your last reply was interrupted. Continue exactly where it stopped, without repeating it.'}})
}

// --- Milestone 10: backups ---
export let backupTimer=0,backupWarned=false
export async function autoBackup(){
  const status=get('backupStatus')
  status.title=''
  clearTimeout(backupTimer)
  if(!state.backupHours){status.textContent='Automatic backups are off.';return}
  let next=15*60_000
  try{
    const result=await invoke<{path:string|null,nextMs:number}>('auto_backup',{hours:state.backupHours,keep:state.backupKeep})
    next=Math.max(60_000,result.nextMs)
    status.textContent='Next check '+new Date(Date.now()+next).toLocaleString()
    if(result.path){
      const file=document.createElement('span')
      savedFile(file,'Saved',result.path)
      status.prepend(file)
    }
    backupWarned=false
  }catch(e){
    status.textContent=String(e)+' Retrying in 15 minutes.'
    if(!backupWarned)toast('Automatic backup skipped',String(e),'warn')
    backupWarned=true
  }
  clearTimeout(backupTimer)
  if(state.backupHours)backupTimer=window.setTimeout(autoBackup,next)
}
export async function openRestore(){
  const host=get('restoreList')
  host.textContent='Loading…'
  showTab('tabBackups')
  openDrawer('preferences')
  get('backupHome').hidden=true
  get('restoreView').hidden=false
  get('restoreClose').focus()
  try{
    const list=await invoke<{name:string,path?:string,at:number,size:number}[]>('list_backups')
    host.replaceChildren()
    if(!list.length)host.textContent='No backups found. The drive may be offline.'
    for(const item of list){
      const row=document.createElement('div')
      row.className='restore-row'
      const info=document.createElement('span')
      info.textContent=new Date(item.at).toLocaleString()
      info.title=item.path??item.name
      const detail=document.createElement('small')
      const name=item.name.replace(/^basalt-/,'pumice-')
      const kind=name.startsWith('pumice-auto-')?'Automatic':name.startsWith('pumice-portable-')?'Portable copy':name.startsWith('pumice-before-restore-')?'Before a restore':'Manual'
      detail.textContent=`${kind} · ${formatBytes(item.size)}`
      info.append(detail)
      const restore=button('Restore',()=>void restoreBackup(item.name))
      explain(restore,'restoreBackup')
      row.append(info,restore)
      host.append(row)
    }
  }catch(e){host.textContent=String(e)}
}
export async function restoreBackup(name:string){
  if(busy()||ui.attaching)return report('Finish the current request first.')
  if(state.chats.some(c=>c.temp&&c.turns.length)
    &&await ask('Discard temporary chat?','Restore','Restoring reloads Pumice. Temporary chats are not saved.')===null)return
  try{
    if(!ui.failed)save()
    await ui.pending
    await invoke('restore_backup',{name})
    location.reload()
  }catch(e){
    get('restoreClose').click()
    report(e)
  }
}

// --- Milestone 10: desktop and speech ---
export async function setMini(on:boolean){
  try{await invoke('set_mini',{on})}catch(e){return report(e)}
  document.documentElement.classList.toggle('mini',on)
  get('mini').setAttribute('aria-pressed',String(on))
  if(on)openDrawer(null)
  draft.focus()
}
export function quickChat(){
  document.querySelectorAll<HTMLElement>(':popover-open').forEach(p=>p.hidePopover())
  if(busy()||ui.attaching||document.querySelector('dialog[open]'))draft.focus()
  else openChat('')
}
export async function applyShortcut(keys:string){
  const status=get('shortcutStatus')
  try{
    await invoke('set_shortcut',{keys})
    status.textContent=keys?'Works from any app. Press Backspace to turn it off.':'Shortcut is off.'
    return true
  }catch(e){status.textContent=String(e);return false}
}
export async function runDictation(){
  const mic=get<HTMLButtonElement>('mic')
  const idle='Dictate (click again to stop)'
  try{
    // A custom command needs no model. After installing, the next click records.
    if(!state.sttCommand.trim()&&!mic.classList.contains('recording')){
      const ready=await offerVoiceModel(
        async()=>await ask('Download better voice typing?','Download','It is more accurate than Windows speech recognition, especially with accents. About 425 MB, downloaded once from GitHub and Hugging Face. Your voice stays on this PC. Cancel to use Windows speech.')!==null,
        percent=>{mic.classList.add('working');mic.title=`Downloading voice model: ${percent}%`
          if(percent===1||percent%25===0)toast('Voice model',`Downloading: ${percent}%`,'info')})
      mic.classList.remove('working');mic.title=idle
      if(!ready){if(await invoke<boolean>('voice_ready'))toast('Voice model','Ready. Click the microphone and speak.','info');return}
    }
    const text=await dictate(state.sttCommand,phase=>{
      mic.classList.toggle('recording',phase==='recording')
      mic.classList.toggle('working',phase==='working')
      mic.disabled=phase==='working'
      mic.title=phase==='recording'?'Stop and transcribe':'Dictate (click again to stop)'
    })
    if(text)insertIntoDraft((/\S$/.test(draft.value.slice(0,draft.selectionStart))?' ':'')+text)
  }catch(e){mic.classList.remove('working');mic.title=idle;toast('Voice input',e instanceof Error?e.message:String(e),'warn')}
}
export function speakButton(article:HTMLElement){
  const el=button('Speak',async()=>{
    if(el.classList.contains('speaking'))return silence()
    const body=article.querySelector('.body')!.cloneNode(true) as HTMLElement
    body.querySelectorAll('pre,.cite-ref').forEach(n=>n.remove())
    const text=body.textContent!.trim()
    if(!text)return toast('Read aloud','This reply has no text to read.','info')
    el.classList.add('speaking')
    el.lastChild!.textContent='Stop'
    try{await speak(text,state.ttsCommand)}
    catch(e){toast('Read aloud',e instanceof Error?e.message:String(e),'warn')}
    finally{el.classList.remove('speaking');el.lastChild!.textContent='Speak'}
  },'speaker')
  return el
}
export function wireAppearance(){
  const theme=get('theme'),pick=get<HTMLInputElement>('accentPick'),hex=get<HTMLInputElement>('accentHex')
  const font=get<HTMLInputElement>('fontFamily'),size=get<HTMLInputElement>('chatSize'),width=get<HTMLInputElement>('chatWidth')
  function show(){
    const a=state.appearance
    applyAppearance(a)
    for(const b of theme.querySelectorAll('button'))b.setAttribute('aria-pressed',String(b.dataset.theme===a.theme))
    pick.value=hex.value=a.accent
    font.value=a.font
    size.value=String(a.size);get('chatSizeOut').textContent=a.size+'px'
    width.value=String(a.width);get('chatWidthOut').textContent=a.width+'px'
    for(const s of get('accents').querySelectorAll<HTMLElement>('button'))s.setAttribute('aria-pressed',String(s.dataset.color===a.accent))
  }
  // Dragging previews at once. The change event stores the final value.
  function set(change:Partial<Appearance>,store=true){
    state.appearance=cleanAppearance({...state.appearance,...change})
    show()
    if(store)save()
  }
  for(const [id,t] of Object.entries(themes)){
    const option=button(t.label,()=>set({theme:id,accent:t.accent}))
    option.dataset.theme=id
    option.style.setProperty('--chip',t.accent)
    theme.append(option)
  }
  for(const color of accents){
    const swatch=button('',()=>set({accent:color}))
    swatch.className='swatch'
    swatch.dataset.color=color
    swatch.setAttribute('aria-label','Accent '+color)
    swatch.style.setProperty('--swatch',color)
    get('accents').append(swatch)
  }
  pick.oninput=()=>set({accent:pick.value},false)
  pick.onchange=()=>set({accent:pick.value})
  hex.onchange=()=>{
    const value=hex.value.trim().replace(/^#?/,'#')
    if(isHex(value))set({accent:value})
    else{toast('Accent color','Use six hex digits, for example #ffa472.','warn');show()}
  }
  font.onchange=()=>set({font:font.value})
  size.oninput=()=>set({size:Number(size.value)},false)
  size.onchange=()=>set({size:Number(size.value)})
  width.oninput=()=>set({width:Number(width.value)},false)
  width.onchange=()=>set({width:Number(width.value)})
  show()
}
export function wireDesktop(){
  wireAppearance()
  get('recoveryRestore').onclick=()=>{
    if(busy()||ui.attaching)return report('Finish the current request first.')
    const found=restoreLost()
    if(found)openChat(found.chat.id)
  }
  get('recoveryResume').onclick=()=>void resumeLost()
  get('mini').onclick=()=>void setMini(!document.documentElement.classList.contains('mini'))
  window.addEventListener('pumice-mini',()=>void setMini(true))
  window.addEventListener('pumice-new',quickChat)
  window.addEventListener('pumice-quick-error',()=>report('Could not open Quick Chat.'))
  wireQuickChat()
  // Reloading after a restore would otherwise leave the native window small.
  void invoke('set_mini',{on:false}).catch(()=>{})
  get('mic').onclick=()=>void runDictation()
  const shortcut=get<HTMLInputElement>('shortcut')
  if(state.shortcut==='Ctrl+Alt+B')state.shortcut='Ctrl+Alt+C'
  shortcut.value=state.shortcut
  shortcut.onkeydown=async e=>{
    const keys=shortcutFromEvent(e)
    if(keys===null)return
    e.preventDefault()
    e.stopPropagation()
    if(await applyShortcut(keys)){state.shortcut=shortcut.value=keys;save()}
  }
  if(!Array.from(closeSetting.options).some(o=>o.value===state.closeBehavior))state.closeBehavior='ask'
  closeSetting.value=state.closeBehavior
  closeSetting.dispatchEvent(new Event('sync'))
  closeSetting.onchange=()=>{state.closeBehavior=closeSetting.value as CloseBehavior;save()}
  void applyShortcut(state.shortcut).then(ok=>{
    if(!ok)toast('Quick chat shortcut is off',get('shortcutStatus').textContent??'','warn')
  })
  for(const key of ['sttCommand','ttsCommand'] as const){
    const input=get<HTMLInputElement>(key)
    input.value=state[key]
    input.onchange=()=>{state[key]=input.value.trim();save()}
  }
  const hours=get<HTMLSelectElement>('backupHours'),keep=get<HTMLInputElement>('backupKeep')
  hours.value=String(state.backupHours)
  hours.dispatchEvent(new Event('sync'))
  hours.onchange=()=>{state.backupHours=Number(hours.value);save();void autoBackup()}
  keep.value=String(state.backupKeep)
  keep.onchange=()=>{
    if(keep.value&&keep.checkValidity()){state.backupKeep=keep.valueAsNumber;save()}
    keep.value=String(state.backupKeep)
  }
  void autoBackup()
}
get('restoreOpen').onclick=()=>void openRestore()


