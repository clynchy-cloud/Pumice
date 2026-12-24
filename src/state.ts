import {defaultOutput, type Chat, type Folder, type PromptTemplate, type InstalledExtension, type MemoryItem, type KnowledgeProject, type AgentWorkflow} from './protocol'
import {defaultPrompts} from './prompts'
import {defaultAppearance} from './appearance'
import {type McpToolInfo, DEFAULT_PERMISSIONS, type ToolPermissions, type McpConfig} from './tools'
import {type TreeEntry, type PendingChange, type SnapshotMeta} from './workspace'
import {invoke} from './ipc'
import {ThreadFinder} from './find'
import {ensureTree} from './tree'

export type Model = {engine:string, name:string, file:string, modelId?:string, local?:boolean, storageOnly?:boolean, quant?:string|null, size?:number|null, shards?:number, found?:number}
export const get = <T extends HTMLElement=HTMLElement>(id:string) => document.getElementById(id) as T
export const draft = get<HTMLTextAreaElement>('draft')
export const search = get<HTMLInputElement>('search')
export const effort = get<HTMLSelectElement>('effort')
export const systemPrompt = get<HTMLTextAreaElement>('system')
export const compactBtn = get<HTMLButtonElement>('compact')
export const exportMdBtn = get<HTMLButtonElement>('exportMd')
export const exportJsonBtn = get<HTMLButtonElement>('exportJson')
export const steerBtn = get<HTMLButtonElement>('steer')
export const findBtn = get<HTMLButtonElement>('findBtn')
export const branchBtn = get<HTMLButtonElement>('branchBtn')
export const branchCount = get('branchCount')
export const tempBadge = get('tempBadge')
export const preview = get('preview')
export const previewFrame = get<HTMLIFrameElement>('previewFrame')
export const branchesDrawer = get('branches')
export const extensionsDrawer = get('extensions')
export const knowledgeDrawer = get('knowledge')
export const workspaceDrawer = get('workspace')
export const toolsDrawer = get('tools')
export const preferences = get('preferences')
export const citeModal = get<HTMLDialogElement>('citeModal')
export const toolApprovalModal = get<HTMLDialogElement>('toolApprovalModal')
export const kbPill = get<HTMLButtonElement>('kbPill')
export type CloseBehavior='ask'|'tray'|'unload_quit'
export const fields = ['temperature','topP','topK','presencePenalty'] as const
export const defaults = {
  maxOutput:defaultOutput,revision:0, collapsed:false, selected:'', active:'', chats:[] as Chat[],
  folders:[] as Folder[], prompts:structuredClone(defaultPrompts) as PromptTemplate[],
  effort:'High', system:'', workspaceDir:'',
  agentEnabled:false, agentMaxSteps:6,
  autoCompact:true, notifications:true, sound:true,
  appearance:defaultAppearance, coldNotice:true, shortcut:'Ctrl+Alt+C', sttCommand:'', ttsCommand:'',
  closeBehavior:'ask' as CloseBehavior,
  backupHours:24, backupKeep:10,
  direct:{temperature:0.7,topP:0.8,topK:20,presencePenalty:0},
  thinking:{temperature:1,topP:0.95,topK:20,presencePenalty:0}
}
export const state=structuredClone(defaults)

export const wsCollapsedDirs = new Set<string>()

export const mcpDiscovered = new Map<string,McpToolInfo[]>()

export const ui={
  extensions: [] as InstalledExtension[],
  memories: [] as MemoryItem[],
  projects: [] as KnowledgeProject[],
  selectedKbId: '',
  wsEntries: [] as TreeEntry[],
  // Not saved: Whole PC is off again at every launch.
  wholePc: false,
  wsOpenPath: '',
  wsDirty: false,
  wsPendingChanges: [] as PendingChange[],
  wsSnapshots: [] as SnapshotMeta[],
  wsPendingCommand: '',
  toolPermissions: {...DEFAULT_PERMISSIONS} as ToolPermissions,
  mcpConfig: {servers:[]} as McpConfig,
  workflows: [] as AgentWorkflow[],
  activeWorkflowOverride: null as {maxSteps:number,tools:string[]}|null,
  lastToolOutput: '',
  pending: Promise.resolve(),
  failed: false,
  storedRevision: -1,
  previewSource: '',
  resultDirty: false,
  activeTag: '',
  lastPersistentActive: '',
  steering: false,
  draggedChatId: '',
  follow: true,
  attaching: false,
  writeTimer: 0,
  settingsOpener: get('options') as HTMLElement,
  attachedModel: undefined as Model|undefined
}
export function error(reason:unknown) {
  ui.failed = true
  get('error').hidden=false
  get('error').textContent='Workspace unavailable. '+String(reason)
  get('saved').textContent='Unsaved'
}
export function persistSnapshot(){
  const persistentChats=state.chats.filter(c=>!c.temp)
  const activeChat=state.chats.find(c=>c.id===state.active)
  const persistedActive=activeChat?.temp
    ?(persistentChats.some(c=>c.id===ui.lastPersistentActive)?ui.lastPersistentActive:'')
    :state.active
  return structuredClone({...state,active:persistedActive,chats:persistentChats})
}
export function save() {
  clearTimeout(ui.writeTimer)
  ui.writeTimer=0
  if(ui.failed) return
  const revision=++state.revision
  const snapshot = persistSnapshot()
  snapshot.revision=revision
  get('saved').textContent='Saving…'
  ui.pending=ui.pending.then(async()=>{
    if(ui.failed) return
    if(await invoke<boolean>('save',{state:snapshot}))ui.storedRevision=revision
    if(revision===state.revision) get('saved').textContent=''
  }).catch(error)
}
export function saveIfPersistent(chat?:Chat){
  if(chat?.temp)return
  save()
}

export const thread=get('thread'),messages=get('messages'),latest=get('latest')
export const send=get<HTMLButtonElement>('send'),picker=get<HTMLInputElement>('files')
export const dialog=get<HTMLDialogElement>('action')
export const promptModal=get<HTMLDialogElement>('promptModal')
export const finder=new ThreadFinder(get('findBar'),messages)
export async function hydrateChat(chat:Chat){
  if(!chat._lazy)return chat
  await ui.pending
  const full=await invoke<Chat>('load_chat',{chatId:chat.id})
  const {_lazy,_preview,_hash,files,turns,draft,...metadata}=chat
  full.files??=[]
  full.turns??=[]
  full.draft??=''
  ensureTree(full)
  delete chat._lazy
  delete chat._preview
  delete chat._hash
  Object.assign(chat,full,metadata)
  return chat
}
// Evict only after Rust confirms that this exact revision is durable.
export function releaseChat(chat:Chat){
  const revision=state.revision
  void ui.pending.then(()=>{
    if(ui.failed||revision!==ui.storedRevision||revision!==state.revision||chat.temp||chat._lazy||chat===active())return
    const i=state.chats.indexOf(chat)
    if(i<0)return
    const {id,title:label,tags,pinned,folderId,projectId}=chat
    state.chats[i]={id,title:label,tags,pinned,folderId,projectId,_lazy:true,_preview:title(chat),turns:[],files:[],draft:''}
  })
}
export const active=()=>state.chats.find(c=>c.id===state.active)
export const title=(c:Chat)=>c.title||c._preview||c.turns[0]?.text.trim().slice(0,64)||c.draft.trim().slice(0,64)||c.files[0]?.name||(c.temp?'Temporary chat':'New chat')


