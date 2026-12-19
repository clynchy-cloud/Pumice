import {renderPreview,clearPreview} from './preview'
import {preview, preferences, branchesDrawer, extensionsDrawer, knowledgeDrawer, workspaceDrawer, toolsDrawer, ui, get, branchBtn, citeModal, dialog, promptModal} from './state'
import {invoke} from './ipc'
import {renderBranches} from './chat'
import {renderExtensions} from './library'
import {renderKnowledge} from './knowledgePanel'
import {renderWorkspaceView} from './editor'
import {renderToolsView} from './toolPanel'
import {type Citation, buildPreviewDoc} from './protocol'

export type Drawer='discover'|'preferences'|'preview'|'branches'|'extensions'|'knowledge'|'workspace'|'tools'|null

export function openDrawer(which:Drawer){
  if(which!=='preferences'&&!preferences.hidden){
    get<HTMLInputElement>('serverSecret').value=''
    get<HTMLInputElement>('clearSecret').checked=false
    get('restoreView').hidden=true
    get('backupHome').hidden=false
  }
  const discover=get('discover')
  if(which!=='discover'&&!discover.hidden)discover.dispatchEvent(new Event('dismiss'))
  discover.hidden=which!=='discover'
  get('discoverOpen').setAttribute('aria-expanded',String(!discover.hidden))
  const prevOpen=!preview.hidden
  preferences.hidden=which!=='preferences'
  preview.hidden=which!=='preview'
  branchesDrawer.hidden=which!=='branches'
  extensionsDrawer.hidden=which!=='extensions'
  knowledgeDrawer.hidden=which!=='knowledge'
  workspaceDrawer.hidden=which!=='workspace'
  toolsDrawer.hidden=which!=='tools'
  if(prevOpen && which!=='preview'){
    clearPreview()
    ui.previewSource=''
  }
  for(const id of ['settings','options'])get(id).setAttribute('aria-expanded',String(which==='preferences'))
  branchBtn.setAttribute('aria-expanded',String(which==='branches'))
  get('extensionsBtn').setAttribute('aria-expanded',String(which==='extensions'))
  get('knowledgeBtn').setAttribute('aria-expanded',String(which==='knowledge'))
  get('workspaceBtn').setAttribute('aria-expanded',String(which==='workspace'))
  get('toolsBtn').setAttribute('aria-expanded',String(which==='tools'))
  if(which==='preferences' && !ui.resultDirty){
    void invoke<boolean>('backup_available').then(ok=>{
      if(!ui.resultDirty)get('result').textContent=ok
        ?'Backup folder ready'
        :'Backup drive offline — local data stays on this device'
    }).catch(()=>{})
  }
  if(which==='branches')renderBranches()
  if(which==='extensions')renderExtensions()
  if(which==='knowledge')renderKnowledge()
  if(which==='workspace')renderWorkspaceView()
  if(which==='tools')renderToolsView()
  if(which===null && preferences.contains(document.activeElement)){
    (ui.settingsOpener.offsetWidth?ui.settingsOpener:get('options')).focus()
  }
}
export function showCitation(c:Citation){
  get('citeTitle').textContent=`[${c.index}] ${c.docName}`
  get('citeMeta').textContent=`${c.source} · ${c.location} · relevance ${(c.score*100).toFixed(0)}%`
  get('citeBody').textContent=c.snippet
  citeModal.showModal()
}
export function openPreview(code:string){
  ui.previewSource=code
  void renderPreview(buildPreviewDoc(code))
  openDrawer('preview')
}
export function closePreview(){
  if(!preview.hidden)openDrawer(null)
}

export function ask(label:string,action:string,detail:string,value?:string){
  dialog.querySelector('h3')!.textContent=label
  dialog.querySelector('p')!.textContent=detail
  const input=dialog.querySelector('input')!
  input.hidden=value===undefined
  input.value=value??''
  dialog.querySelector('button[value=ok]')!.textContent=action
  dialog.querySelector('button')!.onclick=()=>dialog.close('cancel')
  dialog.returnValue=''
  dialog.showModal()
  if(!input.hidden)input.select()
  return new Promise<string|null>(resolve=>{
    dialog.onclose=()=>resolve(dialog.returnValue==='ok'?input.value.trim():null)
  })
}

export type ModalField={key:string,label:string,value?:string,multiline?:boolean,placeholder?:string}
export function openFormModal(heading:string,okLabel:string,spec:ModalField[]){
  promptModal.classList.toggle('summary-editor',spec.some(field=>field.key==='summary'))
  get('pmTitle').textContent=heading
  get('pmOk').textContent=okLabel
  const host=get('pmFields')
  host.replaceChildren()
  const inputs=new Map<string,HTMLInputElement|HTMLTextAreaElement>()
  for(const f of spec){
    const label=document.createElement('label')
    label.textContent=f.label
    const el=document.createElement(f.multiline?'textarea':'input')
    el.value=f.value??''
    if(f.placeholder)el.placeholder=f.placeholder
    label.append(el)
    host.append(label)
    inputs.set(f.key,el)
  }
  get('pmCancel').onclick=()=>promptModal.close('cancel')
  promptModal.returnValue=''
  promptModal.showModal()
  const first=inputs.values().next().value
  if(first)first.focus()
  return new Promise<Record<string,string>|null>(resolve=>{
    promptModal.onclose=()=>{
      if(promptModal.returnValue!=='ok'){resolve(null);return}
      const out:Record<string,string>={}
      for(const [k,el] of inputs)out[k]=el.value
      resolve(out)
    }
  })
}

