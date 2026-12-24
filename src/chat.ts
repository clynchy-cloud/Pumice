import {type Chat, formatChatMarkdown, formatChatJson, compactSplit, limit, type Turn} from './protocol'
import {savedFile} from './preferences'
import {refreshCacheNotice} from './cacheNotice'
import {hydrateChat, get, ui, title, active, saveIfPersistent, branchesDrawer, tempBadge, findBtn, branchBtn, branchCount, send, draft, steerBtn, effort, compactBtn, exportMdBtn, exportJsonBtn, state, thread, latest, messages, finder} from './state'
import {invoke} from './ipc'
import {toast, notify} from './notify'
import {report, running} from './engine'
import {busy, quickBusy, compact, metrics} from './inference'
import {renderChats} from './sidebar'
import {renderBranchNavigator} from './branches'
import {branchStats, syncTurns, appendNode, ensureTree, activePath, childIndex, siblingInfo, switchSibling, selectNode, deleteNode} from './tree'
import {files, button, compactionView, turnView} from './view'
import {updateKbPill} from './knowledgePanel'
import {updateDraft, submit} from './composer'
import {silence} from './speech'
import {turnCallbacks} from './editor'
import {speakButton} from './desktop'
import {openDrawer, openFormModal, ask} from './dialogs'
import {explain} from './help'

export async function exportSingleChat(chat:Chat,format:'md'|'json'){
  const result=get('result')
  result.title=''
  ui.resultDirty=true
  result.textContent=`Exporting .${format}…`
  try{
    if(chat._lazy)await hydrateChat(chat)
    const content=format==='md'?formatChatMarkdown(chat,title(chat)):formatChatJson(chat,title(chat))
    const path=await invoke<string>('export_chat',{name:title(chat),ext:format,content})
    savedFile(result,'Exported',path)
    toast('Chat exported',path,'ok')
  }catch(e){
    const msg=String(e)
    result.textContent=msg
    report(msg)
  }
}

const keepBranches=new Set<string>()
export async function runCompaction(auto:boolean){
  const chat=active()
  if(!chat||ui.failed||busy()||ui.attaching||!running())return
  const {hasBranches,branches}=branchStats(chat)
  if(hasBranches){
    if(auto&&(keepBranches.has(chat.id)||document.querySelector('dialog[open]')))return
    const copy=chat.temp?'This temporary chat has no archive, so they cannot be recovered.':'A full copy is archived first.'
    const answer=await ask('Compact a chat with branches?','Compact',
      `This chat has ${branches} branches. Compaction keeps the current one and removes the rest from the chat. ${copy}`+
      (auto?' If you cancel, automatic compaction stays off for this chat until you reopen Pumice.':''))
    if(answer===null){
      if(auto)keepBranches.add(chat.id)
      return
    }
    if(active()!==chat||busy()||ui.failed||ui.attaching||!running())return
  }
  const savedLabel=get('saved')
  savedLabel.textContent='Compacting…'
  controls()
  try{
    const record=await compact(chat,{
      auto,
      onProgress(status){savedLabel.textContent=status}
    })
    savedLabel.textContent=''
    renderTurns(false)
    metrics(chat.turns.at(-1),record.afterTokens)
    renderChats()
    saveIfPersistent(chat)
    const detail=`${record.beforeTokens.toLocaleString('en-US')} → ${record.afterTokens.toLocaleString('en-US')} tokens`
    if(auto)notify({title:'Context compacted automatically',body:detail,kind:'ok'})
    else toast('Context compacted',detail,'ok')
  }catch(e){
    savedLabel.textContent=''
    report(e)
  }finally{
    controls()
  }
}

export function renderBranches(){
  if(branchesDrawer.hidden)return
  const chat=active()
  renderBranchNavigator(get('branchGraph'),chat,{
    onSelect(){
      if(!chat)return
      renderTurns()
      renderBranches()
      saveIfPersistent(chat)
    },
    onPrune(){
      if(!chat)return
      renderTurns()
      renderBranches()
      renderChats()
      saveIfPersistent(chat)
    }
  })
}

export function controls(){
  const available=running()
  const chat=active()
  const generating=busy()
  const canCompact=compactSplit(chat?.turns??[])>0
  const hasContent=!!(chat&&(chat.turns.length||chat.summary))
  const isTemp=!!chat?.temp
  document.querySelector('main')!.classList.toggle('temp-chat',isTemp)
  tempBadge.hidden=!isTemp
  findBtn.hidden=!hasContent
  branchBtn.hidden=!hasContent
  if(chat&&hasContent){
    const stats=branchStats(chat)
    branchCount.textContent=stats.branches>1?String(stats.branches):''
  }else{
    branchCount.textContent=''
  }
  send.disabled=ui.failed||generating||ui.attaching||!available||(!draft.value.trim()&&!chat?.files.length)
  send.title=!available?'Load a model first':'Send (Enter)'
  steerBtn.hidden=!(generating&&!quickBusy()&&!ui.steering&&!!available&&!!draft.value.trim())
  draft.placeholder=quickBusy()?'Quick Chat is replying...':generating?'Type to steer response…':'Ask anything…'
  draft.readOnly=false
  get<HTMLButtonElement>('attach').disabled=ui.attaching||generating
  effort.disabled=generating
  get<HTMLButtonElement>('new').disabled=generating||ui.attaching
  get<HTMLButtonElement>('newTemp').disabled=generating||ui.attaching
  compactBtn.hidden=!canCompact
  compactBtn.disabled=ui.failed||generating||ui.attaching||!available||!canCompact
  const total=chat?.turns.at(-1)?.total??chat?.compaction?.afterTokens
  compactBtn.classList.toggle('hot',total!==undefined&&total>=Math.floor(limit*0.85))
  exportMdBtn.disabled=!hasContent
  exportJsonBtn.disabled=!hasContent
  const agentBtn=get<HTMLButtonElement>('agentToggle')
  agentBtn.classList.toggle('on',state.agentEnabled)
  agentBtn.setAttribute('aria-pressed',String(state.agentEnabled))
  agentBtn.textContent=state.agentEnabled?`Agent on · max ${state.agentMaxSteps}`:'Agent off'
  agentBtn.disabled=generating
  updateKbPill()
}

export function scroll(){
  if(ui.follow)thread.scrollTop=thread.scrollHeight
  latest.hidden=ui.follow||thread.hidden
}
thread.onscroll=()=>{ui.follow=thread.scrollHeight-thread.scrollTop-thread.clientHeight<64;latest.hidden=ui.follow}
latest.onclick=()=>{ui.follow=true;scroll()}
export function showFiles(){
  const chat=active()
  files(get('attachments'),chat?.files??[],i=>{
    if(!chat||busy())return
    chat.files.splice(i,1)
    updateDraft()
    showFiles()
  })
  controls()
}

export function startInlineEdit(chat:Chat,nodeId:string,turn:Turn,article:HTMLElement){
  const bodyEl=article.querySelector<HTMLElement>('.body')!
  const editor=document.createElement('div')
  editor.className='inline-edit'
  const area=document.createElement('textarea')
  area.value=turn.text
  const bar=document.createElement('div')
  bar.className='ie-bar'
  const cancelBtn=button('Cancel',()=>renderTurns(false))
  const saveBtn=button('Save & Branch',()=>{
    const nextText=area.value.trim()
    if(!nextText && !(turn.files?.length))return
    const node=chat.nodes?.[nodeId]
    const parentId=node?node.parentId:null
    appendNode(chat,{role:'user',text:nextText,files:[...(turn.files??[])]},parentId)
    renderTurns()
    renderBranches()
    renderChats()
    saveIfPersistent(chat)
    if(running())void submit({existingUser:true})
  })
  saveBtn.className='ie-save'
  area.onkeydown=e=>{
    if(e.key==='Enter'&&!e.shiftKey){e.preventDefault();saveBtn.click()}
    else if(e.key==='Escape'){e.preventDefault();cancelBtn.click()}
  }
  bar.append(cancelBtn,saveBtn)
  editor.append(area,bar)
  bodyEl.replaceWith(editor)
  area.focus()
  area.select()
}

export function renderTurns(reset=true){
  silence()
  const chat=active()
  // New messages are guessed at 160px until drawn, which threw the view to the top after a reply.
  // When the same chat is redrawn, carry the real heights and the reader's place across.
  const heights=reset?[]:Array.from(messages.children,n=>(n as HTMLElement).offsetHeight),top=thread.scrollTop
  messages.replaceChildren()
  thread.hidden=!chat?.turns.length&&!chat?.summary
  document.querySelector('main')!.classList.toggle('chatting',!thread.hidden)
  if(chat){
    ensureTree(chat)
    const banner=compactionView(chat,async()=>{
      if(busy()||ui.attaching)return
      const original=chat.summary
      const result=await openFormModal('Edit summary','Save',[
        {key:'summary',label:'Context sent with future messages',value:original,multiline:true}
      ])
      if(!result||active()!==chat||busy()||chat.summary!==original)return
      if(!result.summary.trim())return report('The summary cannot be empty.')
      if(result.summary===original)return
      chat.summary=result.summary
      saveIfPersistent(chat)
      renderTurns(false)
      renderChats()
    })
    if(banner)messages.append(banner)
    const index=childIndex(chat)
    const path=activePath(chat,index)
    path.forEach((node,i)=>{
      const turn=node.turn
      const sib=siblingInfo(chat,node.id,index)
      const view=turnView(turn,turnCallbacks,{
        index:sib.index,
        total:sib.total,
        onSwitch(delta){
          if(busy()||ui.attaching)return
          if(switchSibling(chat,node.id,delta)){
            renderTurns()
            renderBranches()
            saveIfPersistent(chat)
          }
        }
      })
      view.update()
      if(turn.role==='user'){
        view.actions.append(button('Edit',()=>{
          if(busy()||ui.attaching)return
          startInlineEdit(chat,node.id,turn,view.node)
        },'pen'))
      }else if(i>0 && path[i-1].turn.role==='user'){
        const parentUserId=path[i-1].id
        view.actions.append(button('Regenerate',()=>{
          if(!running())return report('Load a model first.')
          if(busy()||ui.attaching)return
          selectNode(chat,parentUserId)
          void submit({existingUser:true,parentId:parentUserId})
        },'refresh'))
      }
      if(turn.role==='assistant'&&turn.text){
        const read=speakButton(view.node)
        explain(read,'message:speak')
        view.actions.append(read)
      }
      const pin=button('',()=>{
        if(busy()||ui.attaching)return
        turn.pinned=!turn.pinned
        syncTurns(chat)
        refreshPin()
        controls()
        saveIfPersistent(chat)
      })
      function refreshPin(){
        pin.textContent=turn.pinned?'Unpin':'Pin'
        explain(pin,turn.pinned?'message:unpin':'message:pin')
        pin.setAttribute('aria-pressed',String(!!turn.pinned))
      }
      pin.className='turn-pin'
      refreshPin()
      view.actions.append(pin)
      const fork=button('Branch',()=>{
        if(busy()||ui.attaching)return
        selectNode(chat,node.id)
        openDrawer('branches')
      },'branch')
      explain(fork,'message:branch')
      view.actions.append(fork)
      view.actions.append(button('Delete',async()=>{
        if(busy()||ui.attaching)return
        const pair=turn.role==='user'&&path[i+1]?.turn.role==='assistant'
        if(await ask('Delete message?','Delete',pair?'The paired response will also be deleted.':'This removes the message from this chat.')===null)return
        deleteNode(chat,node.id,pair)
        renderTurns();renderBranches();renderChats();saveIfPersistent(chat)
      },'trash'))
      messages.append(view.node)
    })
  }
  if(reset)metrics(chat?.turns.at(-1),chat?.turns.at(-1)?.total??chat?.compaction?.afterTokens)
  if(finder.open)finder.refresh()
  controls()
  refreshCacheNotice()
  heights.forEach((h,i)=>{
    const node=messages.children[i] as HTMLElement|undefined
    if(node&&h)node.style.containIntrinsicSize='auto '+h+'px'
  })
  if(!reset&&!ui.follow)thread.scrollTop=top
  scroll()
}
