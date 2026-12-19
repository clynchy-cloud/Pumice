import {invoke} from './ipc'
import {state, saveIfPersistent, active, ui, title, save, get, search} from './state'
import {type Chat} from './protocol'
import {button} from './view'
import {openChat, newTemporaryChat} from './composer'
import {ask} from './dialogs'
import {report} from './engine'
import {exportSingleChat, controls} from './chat'
import {busy} from './inference'
import {toast} from './notify'
import {insertIntoDraft} from './library'

export function moveChat(chatId:string,targetFolderId:string|null,beforeChatId?:string){
  const idx=state.chats.findIndex(c=>c.id===chatId)
  if(idx<0)return
  const [chat]=state.chats.splice(idx,1)
  chat.folderId=targetFolderId
  if(beforeChatId && beforeChatId!==chatId){
    const targetIdx=state.chats.findIndex(c=>c.id===beforeChatId)
    if(targetIdx>=0){state.chats.splice(targetIdx,0,chat)}
    else state.chats.unshift(chat)
  }else{
    state.chats.unshift(chat)
  }
  renderChats()
  saveIfPersistent(chat)
}

export function buildChatRow(chat:Chat){
  const row=document.createElement('div')
  row.className='chatrow'
  row.classList.toggle('active',chat.id===state.active)
  row.draggable=true
  row.dataset.chatId=chat.id
  row.ondragstart=e=>{
    ui.draggedChatId=chat.id
    e.dataTransfer?.setData('application/x-pumice-chat',chat.id)
    if(e.dataTransfer)e.dataTransfer.effectAllowed='move'
  }
  row.ondragend=()=>{ui.draggedChatId='';document.querySelectorAll('.drop-over').forEach(el=>el.classList.remove('drop-over'))}
  row.ondragover=e=>{
    if(!ui.draggedChatId||ui.draggedChatId===chat.id)return
    e.preventDefault()
    row.classList.add('drop-over')
  }
  row.ondragleave=()=>row.classList.remove('drop-over')
  row.ondrop=e=>{
    row.classList.remove('drop-over')
    const id=e.dataTransfer?.getData('application/x-pumice-chat')||ui.draggedChatId
    if(!id||id===chat.id)return
    e.preventDefault();e.stopPropagation()
    moveChat(id,chat.folderId??null,chat.id)
  }

  const mainCol=document.createElement('div')
  mainCol.className='chatrow-main'
  const prefix=(chat.temp?'◌ ':'')+(chat.pinned?'★ ':'')
  const item=button(prefix+title(chat),()=>openChat(chat.id))
  item.title=title(chat)
  mainCol.append(item)
  if(chat.tags?.length){
    const tagsEl=document.createElement('div')
    tagsEl.className='chatrow-tags'
    for(const t of chat.tags.slice(0,4)){
      const s=document.createElement('span')
      s.textContent='#'+t
      tagsEl.append(s)
    }
    mainCol.append(tagsEl)
  }

  const menu=document.createElement('div')
  menu.popover='auto'
  menu.className='chatmenu'
  const more=button('•••',()=>{
    if(menu.matches(':popover-open')){menu.hidePopover();return}
    const rect=more.getBoundingClientRect()
    menu.style.top=Math.min(rect.bottom,innerHeight-280)+'px'
    menu.style.left=Math.max(6,rect.right-148)+'px'
    menu.showPopover()
  })
  more.title='Chat options'
  const menuButtons:HTMLButtonElement[]=[
    button(chat.pinned?'Unpin':'Pin',()=>{
      chat.pinned=!chat.pinned;renderChats();saveIfPersistent(chat)
    }),
    button('Rename',async()=>{
      menu.hidePopover()
      const name=await ask('Rename chat','Save','',title(chat))
      if(name){chat.title=name;renderChats();saveIfPersistent(chat)}
    }),
    button('Tags…',async()=>{
      menu.hidePopover()
      const raw=await ask('Edit tags','Save','Comma-separated tags (e.g. rust, debug)',(chat.tags??[]).join(', '))
      if(raw===null)return
      chat.tags=Array.from(new Set(raw.split(',').map(s=>s.trim().toLowerCase().replace(/^#/,'')).filter(Boolean)))
      renderChats();saveIfPersistent(chat)
    })
  ]
  if(state.folders.length){
    menuButtons.push(button('Move folder…',async()=>{
      menu.hidePopover()
      const names=state.folders.map((f,i)=>`${i+1}: ${f.name}`).join(', ')
      const chosen=await ask('Move to folder','Move',`Enter folder name (leave empty for Unfiled): ${names}`,state.folders.find(f=>f.id===chat.folderId)?.name??'')
      if(chosen===null)return
      if(!chosen){moveChat(chat.id,null);return}
      const match=state.folders.find(f=>f.name.toLowerCase()===chosen.toLowerCase())
      if(match)moveChat(chat.id,match.id)
      else report('Folder not found: '+chosen)
    }))
  }
  menuButtons.push(
    button('Export .md',()=>{menu.hidePopover();void exportSingleChat(chat,'md')}),
    button('Export .json',()=>{menu.hidePopover();void exportSingleChat(chat,'json')}),
    button('Delete',async()=>{
      menu.hidePopover()
      if(busy()||ui.attaching)return report('Finish the current request first.')
      if(await ask('Delete chat?','Delete',title(chat))===null)return
      const wasTemp=chat.temp
      state.chats=state.chats.filter(c=>c!==chat)
      openChat(chat.id===state.active?'':state.active)
      if(!wasTemp)save()
    })
  )
  menu.append(...menuButtons)
  row.append(mainCol,more,menu)
  return row
}

export function renderTagBar(){
  const bar=get('tagBar')
  const allTags=Array.from(new Set(state.chats.flatMap(c=>c.tags??[]))).sort()
  if(ui.activeTag && !allTags.includes(ui.activeTag))ui.activeTag=''
  bar.replaceChildren()
  bar.hidden=!allTags.length
  if(!allTags.length)return
  for(const tag of allTags){
    const pill=button('#'+tag,()=>{
      ui.activeTag=ui.activeTag===tag?'':tag
      renderChats()
    })
    pill.className='tag-pill'+(ui.activeTag===tag?' active':'')
    bar.append(pill)
  }
}

let searchSequence=0
let matchesOnDisk=new Set<string>()
let lastQuery=''
function diskSearch(q:string){
  if(q===lastQuery)return
  lastQuery=q
  const seq=++searchSequence
  matchesOnDisk.clear()
  if(!q||!state.chats.some(c=>c._lazy))return
  window.setTimeout(async()=>{
    if(seq!==searchSequence)return
    try{
      const ids=await invoke<string[]>('search_chats',{query:q})
      if(seq===searchSequence){matchesOnDisk=new Set(ids);renderChats()}
    }catch(e){report(e)}
  },250)
}
export function renderChats(){
  renderTagBar()
  const nav=document.querySelector('nav')!
  nav.replaceChildren()
  const q=search.value.trim().toLowerCase()
  diskSearch(q)
  const folderById=new Map(state.folders.map(f=>[f.id,f]))
  const matches=(chat:Chat)=>{
    if(ui.activeTag && !(chat.tags??[]).includes(ui.activeTag))return false
    if(!q||chat._lazy&&matchesOnDisk.has(chat.id))return true
    const folderName=chat.folderId?folderById.get(chat.folderId)?.name??'':''
    return [title(chat),chat.draft,chat.summary??'',folderName,...(chat.tags??[]),...chat.turns.map(t=>t.text)]
      .some(s=>s.toLowerCase().includes(q))
  }
  const sortChats=(list:Chat[])=>[...list].sort((a,b)=>Number(!!b.pinned)-Number(!!a.pinned))

  for(const folder of state.folders){
    const items=sortChats(state.chats.filter(c=>c.folderId===folder.id && matches(c)))
    if((q||ui.activeTag)&&!items.length)continue
    const block=document.createElement('div')
    block.className='folder-block'
    const head=document.createElement('div')
    head.className='folder-head'
    const toggle=button(`${folder.collapsed?'▸':'▾'} ${folder.name} (${items.length})`,()=>{
      folder.collapsed=!folder.collapsed
      renderChats();save()
    })
    const menu=document.createElement('div')
    menu.popover='auto'
    menu.className='chatmenu'
    const more=button('•••',()=>{
      if(menu.matches(':popover-open')){menu.hidePopover();return}
      const rect=more.getBoundingClientRect()
      menu.style.top=Math.min(rect.bottom,innerHeight-140)+'px'
      menu.style.left=Math.max(6,rect.right-148)+'px'
      menu.showPopover()
    })
    menu.append(
      button('Rename',async()=>{
        menu.hidePopover()
        const name=await ask('Rename folder','Save','',folder.name)
        if(name){folder.name=name;renderChats();save()}
      }),
      button('Delete folder',async()=>{
        menu.hidePopover()
        if(await ask('Delete folder?','Delete','Chats inside will move to Unfiled.')===null)return
        for(const c of state.chats)if(c.folderId===folder.id)c.folderId=null
        state.folders=state.folders.filter(f=>f.id!==folder.id)
        renderChats();save()
      })
    )
    head.append(toggle,more,menu)
    const onDragOver=(e:DragEvent)=>{if(!ui.draggedChatId)return;e.preventDefault();head.classList.add('drop-over')}
    const onDragLeave=()=>head.classList.remove('drop-over')
    const onDrop=(e:DragEvent)=>{
      head.classList.remove('drop-over')
      const id=e.dataTransfer?.getData('application/x-pumice-chat')||ui.draggedChatId
      if(!id)return
      e.preventDefault();e.stopPropagation()
      folder.collapsed=false
      moveChat(id,folder.id)
    }
    head.ondragover=onDragOver;head.ondragleave=onDragLeave;head.ondrop=onDrop
    block.append(head)
    if(!folder.collapsed){
      const body=document.createElement('div')
      body.className='folder-items'
      body.ondragover=onDragOver;body.ondragleave=onDragLeave;body.ondrop=onDrop
      for(const chat of items)body.append(buildChatRow(chat))
      block.append(body)
    }
    nav.append(block)
  }

  const unfiled=sortChats(state.chats.filter(c=>(!c.folderId||!folderById.has(c.folderId)) && matches(c)))
  const unfiledBox=document.createElement('div')
  unfiledBox.className='unfiled-drop'
  unfiledBox.ondragover=e=>{if(!ui.draggedChatId)return;e.preventDefault();unfiledBox.classList.add('drop-over')}
  unfiledBox.ondragleave=()=>unfiledBox.classList.remove('drop-over')
  unfiledBox.ondrop=e=>{
    unfiledBox.classList.remove('drop-over')
    const id=e.dataTransfer?.getData('application/x-pumice-chat')||ui.draggedChatId
    if(!id)return
    e.preventDefault();e.stopPropagation()
    moveChat(id,null)
  }
  for(const chat of unfiled)unfiledBox.append(buildChatRow(chat))
  if(unfiled.length||state.folders.length)nav.append(unfiledBox)
  if(!nav.querySelector('.chatrow') && !state.folders.length){
    nav.textContent=(q||ui.activeTag)?'No matching chats':'No chats yet'
  }
}

export function wireSidebar(){
  search.oninput=renderChats
  renderChats()
  get('new').onclick=()=>openChat('')
  get('newTemp').onclick=newTemporaryChat
  get('keepTemp').onclick=()=>{
    const chat=active()
    if(!chat?.temp)return
    delete chat.temp
    ui.lastPersistentActive=chat.id
    controls();renderChats();save()
    toast('Temporary chat saved',title(chat),'ok')
  }
  get('newFolder').onclick=async()=>{
    const name=await ask('New folder','Create','Organize chats by dragging them into folders.','')
    if(!name)return
    state.folders.push({id:crypto.randomUUID(),name,collapsed:false})
    renderChats();save()
  }
  get('collapse').onclick=get('expand').onclick=()=>{
    state.collapsed=document.body.classList.toggle('collapsed')
    save()
  }
  for(const btn of document.querySelectorAll<HTMLButtonElement>('[data-prompt]')){
    btn.onclick=()=>{
      if(busy())return
      insertIntoDraft(btn.dataset.prompt!)
    }
  }

}
