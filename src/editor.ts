import {renderPreview} from './preview'
import {get, ui, active, state, save, wsCollapsedDirs, saveIfPersistent, workspaceDrawer} from './state'
import {langForPath, type TreeEntry, computeHunks, applyAcceptedHunks, type SnapshotMeta, buildSandboxRunDoc} from './workspace'
import {highlightCode, button, type TurnCallbacks} from './view'
import {invoke} from './ipc'
import {report} from './engine'
import {explain, explainText} from './help'
import {toast} from './notify'
import {ensureChat} from './composer'
import {updateKbPill} from './knowledgePanel'
import {openDrawer, openPreview, showCitation, ask} from './dialogs'
import {setToolsTab, updateToolRunScope, runSelectedTool} from './toolPanel'

// --- Milestone 8: Coding Workspace ---
export function setWsTab(tab:'editor'|'diffs'|'snaps'|'term'){
  get('wsEditorPane').hidden=tab!=='editor'
  get('wsDiffPane').hidden=tab!=='diffs'
  get('wsSnapPane').hidden=tab!=='snaps'
  get('wsTermPane').hidden=tab!=='term'
  get('wsTabEditor').classList.toggle('active',tab==='editor')
  get('wsTabDiffs').classList.toggle('active',tab==='diffs')
  get('wsTabSnaps').classList.toggle('active',tab==='snaps')
  get('wsTabTerm').classList.toggle('active',tab==='term')
  if(tab==='diffs')renderWsDiffs()
  if(tab==='snaps')void refreshWsSnapshots()
}

export function updateWsHighlight(){
  const editor=get<HTMLTextAreaElement>('wsEditor')
  const codeEl=get('wsHighlight').querySelector('code')!
  const text=editor.value
  const lang=langForPath(ui.wsOpenPath)
  const html=highlightCode(text,lang)
  if(html)codeEl.innerHTML=html+(text.endsWith('\n')?' ':'')
  else codeEl.textContent=text+(text.endsWith('\n')?' ':'')
}

export function updateWsContextBadge(){
  const ctxFiles=active()?.contextFiles??[]
  const badge=get('wsCtxBadge')
  badge.hidden=!ctxFiles.length
  get<HTMLButtonElement>('wsClearSelection').disabled=!ctxFiles.length
  badge.textContent=ctxFiles.length>12?ctxFiles.length+' selected (first 12 only)':`${ctxFiles.length} in context`
  const inc=get<HTMLInputElement>('wsIncludeFile')
  inc.disabled=!ui.wsOpenPath
  inc.checked=!!ui.wsOpenPath && ctxFiles.includes(ui.wsOpenPath)
  const runnable=/\.(html?|css|m?js)$/i.test(ui.wsOpenPath)
  get('wsRunWeb').hidden=!runnable
}

async function chooseWorkspace(){
  const shortcut=get<HTMLButtonElement>('chooseWorkspace')
  if(shortcut.disabled||state.workspaceDir)return
  shortcut.disabled=true
  try{
    const folder=await invoke<string|null>('pick_path',{folder:true})
    if(!folder||state.workspaceDir)return
    await openWorkspaceDir(folder)
    if(state.workspaceDir){
      toast('Workspace ready',state.workspaceDir,'ok')
      get('draft').focus()
    }
  }catch(e){report(e)}
  finally{shortcut.disabled=false}
}

export async function openWorkspaceDir(dirPath:string){
  const trimmed=dirPath.trim()
  if(!trimmed)return
  try{
    const res=await invoke<{root:string,entries:TreeEntry[]}>('ws_tree',{root:trimmed})
    state.workspaceDir=res.root
    get('chooseWorkspace').hidden=true
    document.querySelectorAll('.step-card .choose-workspace').forEach(el=>el.remove())
    ui.wsEntries=res.entries
    get<HTMLInputElement>('wsDirInput').value=res.root
    save()
    renderWsTree()
    void refreshWsSnapshots()
  }catch(e){report(e)}
}

export async function refreshAfterTool(root:string,key:string,result:unknown){
  const whole=root==='*'
  if(whole)root=state.workspaceDir
  if(!root||root!==state.workspaceDir)return
  const path=ui.wsOpenPath
  const target=result as {path?:string,deleted?:string}|null
  let changed=target?.path??target?.deleted
  // Whole PC results are full paths, and the open file is named from the workspace folder.
  if(whole&&changed){
    const folder=root.replace(/^\\\\\?\\/,'').replace(/\\/g,'/').replace(/\/*$/,'/')
    if(changed.toLowerCase().startsWith(folder.toLowerCase()))changed=changed.slice(folder.length)
  }
  await openWorkspaceDir(root)
  if(!path||state.workspaceDir!==root||ui.wsOpenPath!==path)return
  if(key!=='run_command'&&changed?.toLowerCase()!==path.toLowerCase())return
  const editor=get<HTMLTextAreaElement>('wsEditor')
  if(ui.wsDirty){
    toast('Unsaved edits kept','Check the file on disk before saving over it.','warn')
    return
  }
  if(key==='fs_delete'){
    ui.wsOpenPath=''
    editor.value=''
    editor.disabled=true
    get('wsFilePath').textContent='Select a file'
    updateWsHighlight()
    updateWsContextBadge()
    return
  }
  try{
    const file=await invoke<{content:string}>('ws_read',{root,path})
    if(state.workspaceDir!==root||ui.wsOpenPath!==path||ui.wsDirty)return
    if(editor.value!==file.content){
      editor.value=file.content
      updateWsHighlight()
    }
  }catch(e){report(e)}
}

export async function openWorkspaceFile(relPath:string){
  if(!state.workspaceDir)return
  try{
    const res=await invoke<{path:string,content:string}>('ws_read',{root:state.workspaceDir,path:relPath})
    ui.wsOpenPath=res.path
    ui.wsDirty=false
    get('wsFilePath').textContent=res.path
    const editor=get<HTMLTextAreaElement>('wsEditor')
    editor.disabled=false
    editor.value=res.content
    get<HTMLButtonElement>('wsSaveFile').disabled=true
    updateWsHighlight()
    updateWsContextBadge()
    renderWsTree()
    setWsTab('editor')
  }catch(e){report(e)}
}

export async function saveWorkspaceFile(){
  if(!state.workspaceDir||!ui.wsOpenPath||!ui.wsDirty)return
  const editor=get<HTMLTextAreaElement>('wsEditor')
  try{
    await invoke('ws_write',{approved:true,root:state.workspaceDir,path:ui.wsOpenPath,content:editor.value,reason:'manual-save'})
    ui.wsDirty=false
    get<HTMLButtonElement>('wsSaveFile').disabled=true
    toast('Saved',ui.wsOpenPath,'ok')
    void refreshWsSnapshots()
  }catch(e){report(e)}
}

export function renderWsTree(){
  const host=get('wsTree')
  host.replaceChildren()
  const paths:string[]=[]
  function collect(entries:TreeEntry[]){
    for(const entry of entries){
      if(entry.dir)collect(entry.children??[])
      else paths.push(entry.path)
    }
  }
  collect(ui.wsEntries)
  const selectAll=get<HTMLButtonElement>('wsSelectAll')
  selectAll.disabled=!paths.length
  selectAll.onclick=()=>{
    const chat=ensureChat()
    const loaded=new Set(paths)
    const previous=(chat.contextFiles??[]).filter(path=>loaded.has(path))
    chat.contextFiles=Array.from(new Set([...previous,...paths]))
    updateWsContextBadge();updateKbPill();saveIfPersistent(chat);renderWsTree()
  }
  if(!ui.wsEntries.length){
    const p=document.createElement('p');p.className='branch-empty';p.textContent='Open a folder to browse files.'
    host.append(p);return
  }
  const ctxSet=new Set(active()?.contextFiles??[])
  function build(items:TreeEntry[],parent:HTMLElement){
    for(const item of items){
      if(item.dir){
        const collapsed=wsCollapsedDirs.has(item.path)
        const row=document.createElement('div');row.className='ws-node'
        const btn=button(`${collapsed?'▸':'▾'} ${item.name}`,()=>{
          if(collapsed)wsCollapsedDirs.delete(item.path);else wsCollapsedDirs.add(item.path)
          renderWsTree()
        })
        row.append(btn)
        parent.append(row)
        if(!collapsed && item.children?.length){
          const kids=document.createElement('div');kids.className='ws-children'
          build(item.children,kids)
          parent.append(kids)
        }
      }else{
        const row=document.createElement('div')
        row.className='ws-node'+(item.path===ui.wsOpenPath?' active':'')
        const chk=document.createElement('input')
        chk.type='checkbox'
        chk.checked=ctxSet.has(item.path)
        chk.title='Include in multi-file chat context'
        chk.onchange=()=>{
          const chat=ensureChat()
          const set=new Set(chat.contextFiles??[])
          if(chk.checked)set.add(item.path);else set.delete(item.path)
          chat.contextFiles=Array.from(set)
          updateWsContextBadge();updateKbPill();saveIfPersistent(chat)
        }
        const btn=button(item.name,()=>void openWorkspaceFile(item.path))
        btn.title=item.path
        row.append(chk,btn)
        parent.append(row)
      }
    }
  }
  build(ui.wsEntries,host)
}

export async function proposeFileChange(relPath:string,proposed:string){
  if(!state.workspaceDir){
    report('Open a workspace directory first to review file diffs.')
    openDrawer('workspace')
    return
  }
  let original='',isNew=false
  try{
    const res=await invoke<{path:string,content:string}>('ws_read',{root:state.workspaceDir,path:relPath})
    original=res.content
  }catch{
    isNew=true
  }
  const hunks=computeHunks(original,proposed)
  if(!hunks.length){
    toast('No diff',`${relPath} matches workspace file.`,'info')
    return
  }
  ui.wsPendingChanges=ui.wsPendingChanges.filter(c=>c.path!==relPath)
  ui.wsPendingChanges.unshift({id:crypto.randomUUID(),path:relPath,original,proposed,hunks,isNew})
  get('wsDiffCount').textContent=String(ui.wsPendingChanges.length)
  renderWsDiffs()
}

export function renderWsDiffs(){
  const host=get('wsDiffList')
  host.replaceChildren()
  get('wsDiffCount').textContent=ui.wsPendingChanges.length?String(ui.wsPendingChanges.length):''
  if(!ui.wsPendingChanges.length){
    const p=document.createElement('p');p.className='branch-empty'
    p.textContent='No pending AI file diffs. Ask the model to edit files (```ts:path/file.ts) or click Diff on any code block.'
    host.append(p);return
  }
  for(const change of ui.wsPendingChanges){
    const card=document.createElement('div');card.className='diff-card'
    const head=document.createElement('div');head.className='diff-head'
    const name=document.createElement('strong')
    name.textContent=(change.isNew?'[new] ':'')+change.path
    const acceptAll=button('Accept all',()=>{change.hunks.forEach(h=>h.status='accepted');renderWsDiffs()})
    const applyBtn=button('Apply',async()=>{
      const nextText=applyAcceptedHunks(change.original,change.hunks)
      const anyAccepted=change.hunks.some(h=>h.status==='accepted')
      if(!anyAccepted){report('Accept at least one hunk first.');return}
      try{
        await invoke('ws_write',{approved:true,root:state.workspaceDir,path:change.path,content:nextText,reason:'ai-diff'})
        ui.wsPendingChanges=ui.wsPendingChanges.filter(c=>c.id!==change.id)
        if(ui.wsOpenPath===change.path){
          get<HTMLTextAreaElement>('wsEditor').value=nextText
          ui.wsDirty=false
          updateWsHighlight()
        }
        renderWsDiffs()
        void openWorkspaceDir(state.workspaceDir)
        toast('Applied diff (snapshot saved)',change.path,'ok')
      }catch(e){report(e)}
    })
    applyBtn.className='apply'
    const dropBtn=button('Dismiss',()=>{ui.wsPendingChanges=ui.wsPendingChanges.filter(c=>c.id!==change.id);renderWsDiffs()})
    head.append(name,acceptAll,applyBtn,dropBtn)
    card.append(head)
    for(const hunk of change.hunks){
      const box=document.createElement('div');box.className='hunk-box'
      const hhead=document.createElement('div');hhead.className='hunk-head'
      const label=document.createElement('span')
      label.textContent=`@@ -${hunk.oldStart},${hunk.oldCount} +${hunk.newStart},${hunk.newCount} @@ · ${hunk.status}`
      const acc=button('Accept',()=>{hunk.status='accepted';renderWsDiffs()})
      if(hunk.status==='accepted')acc.className='accepted'
      const rej=button('Reject',()=>{hunk.status='rejected';renderWsDiffs()})
      if(hunk.status==='rejected')rej.className='rejected'
      hhead.append(label,acc,rej)
      const pre=document.createElement('pre');pre.className='hunk-code'
      for(const l of hunk.lines){
        const span=document.createElement('span')
        span.className=l.type
        span.textContent=(l.type==='add'?'+ ':l.type==='del'?'- ':'  ')+l.text
        pre.append(span)
      }
      box.append(hhead,pre)
      card.append(box)
    }
    host.append(card)
  }
}

export async function refreshWsSnapshots(){
  const roots=[state.workspaceDir,ui.wholePc?'*':''].filter(Boolean)
  if(!roots.length)return
  const lists=await Promise.all(roots.map(async root=>{
    // Whole PC backups are filed by drive and carry it in their path.
    try{return (await invoke<SnapshotMeta[]>('ws_snapshots',{root})).map(s=>({...s,root:root==='*'?s.path.slice(0,3):root}))}
    catch{return []}
  }))
  ui.wsSnapshots=lists.flat()
  const host=get('wsSnapList')
  host.replaceChildren()
  if(!ui.wsSnapshots.length){
    const p=document.createElement('p');p.className='branch-empty';p.textContent='Automatic snapshots appear here before each file edit.'
    host.append(p);return
  }
  for(const s of ui.wsSnapshots){
    const card=document.createElement('div');card.className='snap-card'
    const info=document.createElement('div');info.className='snap-info'
    const strong=document.createElement('strong');strong.textContent=s.path
    const sm=document.createElement('small');sm.textContent=`${s.at} · ${s.reason}`
    info.append(strong,sm)
    const rb=button('Rollback',async()=>{
      try{
        const res=await invoke<{path:string,restored:boolean,content?:string}>('ws_rollback',{approved:true,root:s.root,id:s.id})
        if(res.restored && s.root===state.workspaceDir && ui.wsOpenPath===res.path && res.content!==undefined){
          get<HTMLTextAreaElement>('wsEditor').value=res.content
          ui.wsDirty=false;updateWsHighlight()
        }
        toast('Rolled back',res.path,'ok')
        void openWorkspaceDir(state.workspaceDir)
      }catch(e){report(e)}
    })
    card.append(info,rb)
    host.append(card)
  }
}

export function queueTerminalCommand(cmd:string){
  const trimmed=cmd.trim()
  if(!trimmed)return
  ui.wsPendingCommand=trimmed
  get('wsPendingCmd').textContent=trimmed
  get('wsApproval').hidden=false
  openDrawer('workspace')
  setWsTab('term')
}

export async function runWorkspaceSandbox(){
  if(!state.workspaceDir||!ui.wsOpenPath)return
  const content=get<HTMLTextAreaElement>('wsEditor').value
  const extras:Record<string,string>={}
  if(/\.html?$/i.test(ui.wsOpenPath)){
    for(const m of content.matchAll(/(?:href|src)=["']([^"']+\.(?:css|js))["']/gi)){
      const rel=m[1].replace(/^\.\//,'')
      if(!rel.includes('..')&&!rel.startsWith('http')){
        try{
          const r=await invoke<{content:string}>('ws_read',{root:state.workspaceDir,path:rel})
          extras[rel]=r.content
        }catch{}
      }
    }
  }
  ui.previewSource=buildSandboxRunDoc(ui.wsOpenPath,content,extras)
  void renderPreview(ui.previewSource)
  openDrawer('preview')
}

export function renderWorkspaceView(){
  get<HTMLInputElement>('wsDirInput').value=state.workspaceDir
  renderWsTree()
  renderWsDiffs()
  updateWsContextBadge()
  if(state.workspaceDir && !ui.wsEntries.length)void openWorkspaceDir(state.workspaceDir)
}

export const turnCallbacks:TurnCallbacks={
  workspaceAction(){
    if(state.workspaceDir)return null
    const choose=button('Choose workspace',chooseWorkspace,'folder')
    choose.className='choose-workspace'
    explain(choose,'chooseWorkspace')
    return choose
  },
  onPreview:openPreview,
  onCite:showCitation,
  onRunCommand:queueTerminalCommand,
  onRunPython(code){
    openDrawer('tools')
    setToolsTab('run')
    get<HTMLSelectElement>('toolRunSelect').value='python_exec'
    get<HTMLTextAreaElement>('toolRunArgs').value=JSON.stringify({code},null,2)
    updateToolRunScope()
    void runSelectedTool()
  },
  onProposeCode(code){
    const target=ui.wsOpenPath||active()?.contextFiles?.[0]||''
    if(!state.workspaceDir){report('Open a workspace directory first.');openDrawer('workspace');return}
    if(target){
      void proposeFileChange(target,code).then(()=>{openDrawer('workspace');setWsTab('diffs')})
    }else{
      void ask('Target relative file path','Compare','e.g. src/app.ts','').then(p=>{
        if(p)void proposeFileChange(p,code).then(()=>{openDrawer('workspace');setWsTab('diffs')})
      })
    }
  }
}

export function wireEditor(){
  const shortcut=get<HTMLButtonElement>('chooseWorkspace')
  shortcut.hidden=!!state.workspaceDir
  shortcut.onclick=chooseWorkspace
  get('workspaceBtn').onclick=()=>openDrawer(workspaceDrawer.hidden?'workspace':null)
  get('wsClose').onclick=()=>openDrawer(null)
  const open=get<HTMLButtonElement>('wsOpenDir')
  open.onclick=async()=>{
    const path=get<HTMLInputElement>('wsDirInput').value.trim()
    if(path&&path!==state.workspaceDir)return openWorkspaceDir(path)
    open.disabled=true
    try{
      const folder=await invoke<string|null>('pick_path',{folder:true,initial:state.workspaceDir||null})
      if(folder)await openWorkspaceDir(folder)
    }catch(e){report(e)}
    finally{open.disabled=false}
  }
  get<HTMLInputElement>('wsDirInput').onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();void openWorkspaceDir(get<HTMLInputElement>('wsDirInput').value)}}
  explainText(get('wsSelectAll'),'Select every file in the loaded tree, including collapsed folders. Chat reads only the first 12 selected files.')
  explainText(get('wsClearSelection'),'Remove all workspace files from chat context. Files stay on disk.')
  get('wsClearSelection').onclick=()=>{
    const chat=active()
    if(!chat)return
    chat.contextFiles=[]
    updateWsContextBadge();updateKbPill();saveIfPersistent(chat);renderWsTree()
  }
  const whole=get<HTMLButtonElement>('wsWholePc')
  whole.onclick=()=>{
    ui.wholePc=!ui.wholePc
    whole.setAttribute('aria-pressed',String(ui.wholePc))
    void refreshWsSnapshots()
    if(ui.wholePc)toast('Whole PC is on','The AI can reach every drive. With Full access it can change files without asking.','warn')
  }
  get('wsRefresh').onclick=()=>{if(state.workspaceDir)void openWorkspaceDir(state.workspaceDir)}
  get('wsTabEditor').onclick=()=>setWsTab('editor')
  get('wsTabDiffs').onclick=()=>setWsTab('diffs')
  get('wsTabSnaps').onclick=()=>setWsTab('snaps')
  get('wsTabTerm').onclick=()=>setWsTab('term')
  const wsEditor=get<HTMLTextAreaElement>('wsEditor')
  const wsHighlight=get('wsHighlight')
  wsEditor.oninput=()=>{
    ui.wsDirty=true
    get<HTMLButtonElement>('wsSaveFile').disabled=false
    updateWsHighlight()
  }
  wsEditor.onscroll=()=>{wsHighlight.scrollTop=wsEditor.scrollTop;wsHighlight.scrollLeft=wsEditor.scrollLeft}
  wsEditor.onkeydown=e=>{if(e.ctrlKey && e.key.toLowerCase()==='s'){e.preventDefault();void saveWorkspaceFile()}}
  get('wsSaveFile').onclick=()=>void saveWorkspaceFile()
  get<HTMLInputElement>('wsIncludeFile').onchange=e=>{
    if(!ui.wsOpenPath)return
    const chat=ensureChat()
    const set=new Set(chat.contextFiles??[])
    if((e.target as HTMLInputElement).checked)set.add(ui.wsOpenPath);else set.delete(ui.wsOpenPath)
    chat.contextFiles=Array.from(set)
    updateWsContextBadge();renderWsTree();saveIfPersistent(chat)
  }
  get('wsRunWeb').onclick=()=>void runWorkspaceSandbox()
  get('wsQueueCmd').onclick=()=>{
    const input=get<HTMLInputElement>('wsCmdInput')
    if(!state.workspaceDir){report('Open a workspace directory first.');return}
    queueTerminalCommand(input.value)
  }
  get<HTMLInputElement>('wsCmdInput').onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();get('wsQueueCmd').click()}}
  get('wsRejectCmd').onclick=()=>{ui.wsPendingCommand='';get('wsApproval').hidden=true}
  get('wsApproveCmd').onclick=async()=>{
    const cmd=ui.wsPendingCommand
    if(!cmd||!state.workspaceDir)return
    ui.wsPendingCommand=''
    get('wsApproval').hidden=true
    const out=get('wsTermOut')
    out.textContent+=`$ ${cmd}\n`
    try{
      const res=await invoke<{code:number,timedOut:boolean,stdout:string,stderr:string}>('ws_run_command',{approved:true,root:state.workspaceDir,command:cmd})
      if(res.stdout)out.textContent+=res.stdout
      if(res.stderr)out.textContent+=res.stderr
      out.textContent+=`[exit ${res.code}${res.timedOut?' · timed out':''}]\n\n`
    }catch(e){
      out.textContent+=`[error] ${String(e)}\n\n`
    }
    out.scrollTop=out.scrollHeight
  }
}
