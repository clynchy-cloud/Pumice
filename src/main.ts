import {renderPreview} from './preview'
import './art'
import './fonts'
import {wireUpdates} from './updates'
import {wireConnection} from './connection'
import {renderAgents} from './agents'
import {invoke} from './ipc'
import {defaults, state, ui, draft, findBtn, finder, branchBtn, branchesDrawer, get, extensionsDrawer, knowledgeDrawer, dialog, promptModal, citeModal, toolApprovalModal, preview, workspaceDrawer, toolsDrawer, preferences, thread, search, error, save} from './state'
import {defaultPrompts} from './prompts'
import {cleanAppearance} from './appearance'
import {wirePreferences} from './preferences'
import {wireHelp} from './help'
import {wireDesktop, quit, findInterrupted, openRestore} from './desktop'
import {configureNotifications} from './notify'
import {button} from './view'
import {ensureTree} from './tree'
import {loadExtensions, wireLibrary} from './library'
import {loadKnowledge, wireKnowledge} from './knowledgePanel'
import {loadToolsState, loadNewMcpTools, wireTools} from './toolPanel'
import {wireDraft, newTemporaryChat, openChat} from './composer'
import {wireSidebar} from './sidebar'
import {openDrawer, closePreview} from './dialogs'
import {wireEditor} from './editor'
import {buildPreviewDoc} from './protocol'
import {wireDiscover} from './discover'
import {wireEngines} from './engines'
import {wireSettings} from './settings'
import {catalog, wireModelPicker} from './modelPicker'
import {busy, cancel} from './inference'
import {startMonitor, report} from './engine'

async function start(){
  wirePreferences()
  wireHelp()
  get('settingsClose').onclick=()=>openDrawer(null)
  const stored=await invoke<typeof defaults|null>('workspace')
  if(stored!==null){
    if(!Array.isArray(stored.chats)||!stored.revision) throw Error('Invalid workspace. Original preserved.')
    Object.assign(state,{
      ...defaults,
      ...stored,
      folders:Array.isArray(stored.folders)?stored.folders:[],
      prompts:Array.isArray(stored.prompts)?stored.prompts:structuredClone(defaultPrompts),
      direct:{...defaults.direct,...stored.direct},
      thinking:{...defaults.thinking,...stored.thinking},
      appearance:cleanAppearance(stored.appearance)
    })
  }
  wireDesktop()
  wireEngines()
  void wireConnection().catch(report)
  void renderAgents()
  state.chats=state.chats.filter(c=>!c.temp)
  ui.lastPersistentActive=state.active
  configureNotifications(()=>({notifications:state.notifications,sound:state.sound}))
  for(const chat of state.chats){chat.files??=[];chat.turns??=[];chat.draft??="";if(!chat._lazy)ensureTree(chat)}
  await Promise.all([loadExtensions(),loadKnowledge(),loadToolsState()])
  void loadNewMcpTools()
  document.body.classList.toggle('collapsed',state.collapsed)
  draft.value=state.chats.find(c=>c.id===state.active)?.draft??''
  wireDraft()
  wireSidebar()
  wireLibrary()
  // Right drawers & find wiring
  findBtn.onclick=()=>finder.open?finder.close():finder.show()
  branchBtn.onclick=()=>openDrawer(branchesDrawer.hidden?'branches':null)
  get('branchClose').onclick=()=>openDrawer(null)
  get('extensionsBtn').onclick=()=>openDrawer(extensionsDrawer.hidden?'extensions':null)
  get('extClose').onclick=()=>openDrawer(null)
  get('knowledgeBtn').onclick=()=>openDrawer(knowledgeDrawer.hidden?'knowledge':null)
  wireTools()
  wireEditor()
  wireKnowledge()
  get('previewClose').onclick=closePreview
  get('previewReload').onclick=()=>{if(ui.previewSource)void renderPreview(buildPreviewDoc(ui.previewSource))}

  wireSettings()
  wireModelPicker()
  wireDiscover()
  document.onkeydown=e=>{
    if(['welcome','discover','removeModel','updateProgress','extReview'].some(id=>get<HTMLDialogElement>(id).open)||dialog.open||quit.open||promptModal.open||citeModal.open||toolApprovalModal.open)return
    if(e.key==='Escape' && document.querySelector(':popover-open'))return
    if(e.key==='Escape' && finder.open){finder.close();return}
    if(e.key==='Escape' && !preferences.hidden){
      e.preventDefault()
      const menu=get<HTMLDetailsElement>('backendMenu')
      if(!e.ctrlKey&&menu.open&&!get('pageEngine').hidden){menu.open=false;menu.querySelector('summary')!.focus()}
      else if(!e.ctrlKey&&!get('restoreView').hidden)get('restoreClose').click()
      else openDrawer(null)
      return
    }
    if(e.key==='Escape' && busy()){cancel();return}
    if(e.key==='Escape' && (!preview.hidden||!branchesDrawer.hidden||!extensionsDrawer.hidden||!knowledgeDrawer.hidden||!workspaceDrawer.hidden||!toolsDrawer.hidden||!preferences.hidden)){
      openDrawer(null)
      return
    }
    if(e.ctrlKey && e.key.toLowerCase()==='f' && !thread.hidden){
      e.preventDefault()
      finder.show()
      return
    }
    if(e.ctrlKey && e.shiftKey && e.key.toLowerCase()==='n'){
      e.preventDefault()
      newTemporaryChat()
      return
    }
    if(!e.ctrlKey || !['n','k'].includes(e.key.toLowerCase())) return
    e.preventDefault()
    document.querySelectorAll<HTMLElement>(':popover-open').forEach(p=>p.hidePopover())
    if(e.key.toLowerCase()==='n') openChat('')
    else {
      if(state.collapsed) get('expand').click()
      search.focus()
    }
  }
  await catalog().catch(report)
  document.addEventListener('visibilitychange',()=>{if(document.hidden&&ui.writeTimer)save()})
  startMonitor((file,id)=>{
    state.selected=file
    if(file.startsWith('attached/')){
      ui.attachedModel={file,name:id??'Local server',engine:file.endsWith('.basalt')?'Basalt':file.toLowerCase().endsWith('.gguf')?'llama.cpp':'Strata'}
    }
    void catalog().catch(report)
  })
  await findInterrupted()
  wireUpdates()
}
start().catch(reason=>{
  error(reason)
  get('error').append(button('Restore a backup…',()=>void openRestore()))
})

// Following a link here would replace Pumice with the page, so it goes to the browser.
for(const type of ['click','auxclick'])document.addEventListener(type,e=>{
  const link=(e.target as Element).closest?.('.body a[href]')
  if(!link)return
  e.preventDefault()
  if((e as MouseEvent).button<2)void invoke('open_link',{url:link.getAttribute('href')}).catch(report)
})
