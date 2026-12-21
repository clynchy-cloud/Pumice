import {refreshCacheNotice} from './cacheNotice'
import {ui, active, kbPill, get, saveIfPersistent, citeModal, state, save} from './state'
import {invoke} from './ipc'
import {type MemoryItem, type KnowledgeProject, type KbSearchResult} from './protocol'
import {report} from './engine'
import {selectChatMemories, formatBytes} from './knowledge'
import {button} from './view'
import {openFormModal, openDrawer, ask, showCitation} from './dialogs'
import {ensureChat} from './composer'
import {toast} from './notify'
const count=(n:number,word:string)=>`${n} ${word}${n===1?'':'s'}`
import {loadEmbeddings,renderEmbeddings,wireEmbeddings} from './embeddings'

export async function loadKnowledge(){
  try{ui.memories=await invoke<MemoryItem[]>('memory_list')}catch{ui.memories=[]}
  try{ui.projects=await invoke<KnowledgeProject[]>('kb_list')}catch{ui.projects=[]}
  if(!ui.selectedKbId || !ui.projects.some(p=>p.id===ui.selectedKbId)){
    ui.selectedKbId=ui.projects[0]?.id??''
  }
}

export async function persistMemories(){
  try{await invoke('memory_save',{items:ui.memories})}
  catch(e){report(e)}
}

export function updateKbPill(){
  const chat=active()
  const proj=chat?.projectId?ui.projects.find(p=>p.id===chat.projectId):undefined
  const activeMems=selectChatMemories(ui.memories,chat)
  const parts:string[]=[]
  if(proj)parts.push(`KB: ${proj.name}`)
  if(activeMems.length)parts.push(`Mem: ${activeMems.length}`)
  else if(chat?.memoryMode==='none')parts.push('Mem: Off')
  kbPill.hidden=!parts.length
  kbPill.textContent=parts.join(' · ')
}

export function renderKnowledge(){
  refreshCacheNotice()
  const chat=active()
  // Memory tab
  const modeSel=get<HTMLSelectElement>('chatMemoryMode')
  modeSel.value=chat?.memoryMode??'all'
  const memList=get('memList')
  memList.replaceChildren()
  if(!ui.memories.length){
    const empty=document.createElement('p')
    empty.className='branch-empty'
    empty.textContent='No saved memories yet. Add persistent preferences, hardware specs, or facts.'
    memList.append(empty)
  }else{
    const customMode=chat?.memoryMode==='custom'
    const selectedSet=new Set(chat?.memoryIds??[])
    for(const mem of ui.memories){
      const card=document.createElement('div')
      card.className='mem-card'+(mem.enabled?'':' disabled')
      const top=document.createElement('div')
      top.className='mem-top'
      if(customMode && chat){
        const pick=document.createElement('input')
        pick.type='checkbox'
        pick.checked=selectedSet.has(mem.id)
        pick.title='Use in this conversation'
        pick.onchange=()=>{
          const set=new Set(chat.memoryIds??[])
          if(pick.checked)set.add(mem.id);else set.delete(mem.id)
          chat.memoryIds=Array.from(set)
          updateKbPill()
          saveIfPersistent(chat)
        }
        top.append(pick)
      }
      const titleEl=document.createElement('strong')
      titleEl.textContent=mem.title||'Memory'
      const en=document.createElement('input')
      en.type='checkbox'
      en.checked=mem.enabled
      en.title='Enable globally'
      en.onchange=async()=>{
        mem.enabled=en.checked
        await persistMemories()
        renderKnowledge();updateKbPill()
      }
      top.append(titleEl,en)
      const body=document.createElement('p')
      body.textContent=mem.content
      const acts=document.createElement('div')
      acts.className='mem-acts'
      acts.append(
        button('Edit',async()=>{
          const res=await openFormModal('Edit memory','Save',[
            {key:'title',label:'Title',value:mem.title},
            {key:'content',label:'Memory content',value:mem.content,multiline:true}
          ])
          if(!res||!res.content.trim())return
          mem.title=res.title.trim()||'Memory'
          mem.content=res.content.trim()
          mem.updatedAt=new Date().toISOString()
          await persistMemories()
          renderKnowledge();updateKbPill()
        }),
        button('Delete',async()=>{
          ui.memories=ui.memories.filter(m=>m.id!==mem.id)
          await persistMemories()
          renderKnowledge();updateKbPill()
        })
      )
      card.append(top,body,acts)
      memList.append(card)
    }
  }

  // Projects & KB tab
  const sel=get<HTMLSelectElement>('kbSelect')
  sel.replaceChildren()
  if(!ui.projects.length){
    const opt=document.createElement('option')
    opt.value='';opt.textContent='No projects yet'
    sel.append(opt)
    ui.selectedKbId=''
  }else{
    if(!ui.projects.some(p=>p.id===ui.selectedKbId)){
      ui.selectedKbId=(chat?.projectId&&ui.projects.some(p=>p.id===chat.projectId))?chat.projectId:ui.projects[0].id
    }
    for(const p of ui.projects){
      const opt=document.createElement('option')
      opt.value=p.id
      opt.textContent=`${p.name} (${count(p.docs.length,'doc')})`
      sel.append(opt)
    }
    sel.value=ui.selectedKbId
  }
  const cur=ui.projects.find(p=>p.id===ui.selectedKbId)
  renderEmbeddings(cur)
  const bind=get<HTMLInputElement>('kbBindChat')
  bind.disabled=!cur
  bind.checked=!!(cur && chat?.projectId===cur.id)
  get<HTMLButtonElement>('kbEdit').disabled=!cur
  get<HTMLButtonElement>('kbDelete').disabled=!cur
  get<HTMLButtonElement>('kbUpload').disabled=!cur
  get<HTMLButtonElement>('kbPathBtn').disabled=!cur
  get('kbMeta').textContent=cur?.instructions||''
  get('kbStatus').textContent=cur
    ?`${count(cur.totalChunks??0,'chunk')} · ${formatBytes(cur.indexBytes??0)}`
    :'Select a project to search or index documents.'
  const docsHost=get('kbDocs')
  docsHost.replaceChildren()
  if(cur){
    if(!cur.docs.length){
      const p=document.createElement('p')
      p.className='branch-empty'
      p.textContent='No documents indexed. Ingest PDF, Markdown, text, or a codebase folder.'
      docsHost.append(p)
    }else{
      for(const d of cur.docs){
        const row=document.createElement('div')
        row.className='doc-row'
        const kind=document.createElement('span')
        kind.className='doc-kind'
        kind.textContent=d.kind
        const name=document.createElement('span')
        name.className='doc-name'
        name.textContent=`${d.name} (${d.chunks})`
        name.title=d.source
        const rm=button('×',async()=>{
          try{
            const updated=await invoke<KnowledgeProject>('kb_remove_doc',{kbId:cur.id,docId:d.id})
            const i=ui.projects.findIndex(x=>x.id===cur.id)
            if(i>=0)ui.projects[i]=updated
            renderKnowledge()
          }catch(e){report(e)}
        })
        rm.title='Remove document'
        row.append(kind,name,rm)
        docsHost.append(row)
      }
    }
  }
  updateKbPill()
}

export function wireKnowledge(){
  wireEmbeddings(renderKnowledge)
  kbPill.onclick=()=>openDrawer('knowledge')
  get('kbClose').onclick=()=>openDrawer(null)
  get('citeClose').onclick=()=>citeModal.close()
  get('tabMem').onclick=()=>{
    get('tabMem').classList.add('active');get('tabKb').classList.remove('active')
    get('memPane').hidden=false;get('kbPane').hidden=true
  }
  get('tabKb').onclick=()=>{
    void loadEmbeddings()
    get('tabKb').classList.add('active');get('tabMem').classList.remove('active')
    get('kbPane').hidden=false;get('memPane').hidden=true
  }
  get<HTMLSelectElement>('chatMemoryMode').onchange=e=>{
    const chat=ensureChat()
    const val=(e.target as HTMLSelectElement).value as 'all'|'custom'|'none'
    chat.memoryMode=val
    if(val==='custom' && !chat.memoryIds)chat.memoryIds=ui.memories.filter(m=>m.enabled).map(m=>m.id)
    renderKnowledge();saveIfPersistent(chat)
  }
  get('addMemory').onclick=async()=>{
    const res=await openFormModal('Add user memory','Save',[
      {key:'title',label:'Title',placeholder:'e.g. Hardware or coding style'},
      {key:'content',label:'Fact / preference',multiline:true,placeholder:'Remembered across conversations'}
    ])
    if(!res||!res.content.trim())return
    ui.memories.unshift({
      id:crypto.randomUUID(),
      title:res.title.trim()||'Memory',
      content:res.content.trim(),
      enabled:true,
      updatedAt:new Date().toISOString()
    })
    await persistMemories()
    renderKnowledge()
    toast('Memory saved',res.title.trim()||'Memory','ok')
  }
  get<HTMLSelectElement>('kbSelect').onchange=e=>{
    ui.selectedKbId=(e.target as HTMLSelectElement).value
    get('kbHits').replaceChildren()
    renderKnowledge()
  }
  get('kbNew').onclick=async()=>{
    const res=await openFormModal('New knowledge project','Create',[
      {key:'name',label:'Project name',placeholder:'e.g. Pumice'},
      {key:'instructions',label:'Project instructions',multiline:true,placeholder:'Optional rules applied when this project is active'}
    ])
    if(!res||!res.name.trim())return
    try{
      const created=await invoke<KnowledgeProject>('kb_create',{name:res.name.trim(),instructions:res.instructions})
      ui.projects.unshift(created)
      ui.selectedKbId=created.id
      renderKnowledge()
      toast('Project created',created.name,'ok')
    }catch(e){report(e)}
  }
  get('kbEdit').onclick=async()=>{
    const cur=ui.projects.find(p=>p.id===ui.selectedKbId)
    if(!cur)return
    const res=await openFormModal('Edit project','Save',[
      {key:'name',label:'Project name',value:cur.name},
      {key:'instructions',label:'Project instructions',value:cur.instructions,multiline:true}
    ])
    if(!res||!res.name.trim())return
    try{
      const updated=await invoke<KnowledgeProject>('kb_update',{id:cur.id,name:res.name.trim(),instructions:res.instructions})
      const idx=ui.projects.findIndex(p=>p.id===cur.id)
      if(idx>=0)ui.projects[idx]=updated
      renderKnowledge()
    }catch(e){report(e)}
  }
  get('kbDelete').onclick=async()=>{
    const cur=ui.projects.find(p=>p.id===ui.selectedKbId)
    if(!cur)return
    if(await ask('Delete project KB?','Delete',cur.name)===null)return
    try{
      await invoke('kb_delete',{id:cur.id})
      ui.projects=ui.projects.filter(p=>p.id!==cur.id)
      for(const c of state.chats)if(c.projectId===cur.id)c.projectId=null
      ui.selectedKbId=ui.projects[0]?.id??''
      renderKnowledge();save()
    }catch(e){report(e)}
  }
  get<HTMLInputElement>('kbBindChat').onchange=e=>{
    const cur=ui.projects.find(p=>p.id===ui.selectedKbId)
    if(!cur)return
    const chat=ensureChat()
    chat.projectId=(e.target as HTMLInputElement).checked?cur.id:null
    updateKbPill();saveIfPersistent(chat)
  }
  const kbFile=get<HTMLInputElement>('kbFile')
  get('kbUpload').onclick=()=>kbFile.click()
  kbFile.onchange=async()=>{
    const cur=ui.projects.find(p=>p.id===ui.selectedKbId)
    const items=Array.from(kbFile.files??[])
    kbFile.value=''
    if(!cur||!items.length)return
    get('kbStatus').textContent=`Indexing ${items.length} file(s)…`
    try{
      let totalChunks=0, warning=''
      for(const f of items){
        const bytes=Array.from(new Uint8Array(await f.arrayBuffer()))
        const res=await invoke<{project:KnowledgeProject,addedChunks:number,warning?:string}>('kb_ingest_upload',{kbId:cur.id,name:f.name,bytes})
        const idx=ui.projects.findIndex(p=>p.id===cur.id)
        if(idx>=0)ui.projects[idx]=res.project
        totalChunks+=res.addedChunks
        warning ||= res.warning??''
      }
      renderKnowledge()
      if(warning)get('kbStatus').textContent=warning
      toast('Documents indexed',count(totalChunks,'chunk'),'ok')
    }catch(e){get('kbStatus').textContent=String(e);report(e)}
  }
  get('kbPathBtn').onclick=async()=>{
    const cur=ui.projects.find(p=>p.id===ui.selectedKbId)
    if(!cur)return
    const path=await ask('Ingest file or codebase folder','Index','Local path to a PDF, Markdown, code file, or project folder:','')
    if(!path)return
    get('kbStatus').textContent='Indexing path…'
    try{
      const res=await invoke<{project:KnowledgeProject,indexedDocs:number,unchangedDocs?:number,totalChunks:number,indexBytes:number,elapsedMs?:number,warning?:string}>('kb_ingest_path',{kbId:cur.id,path})
      const idx=ui.projects.findIndex(p=>p.id===cur.id)
      if(idx>=0)ui.projects[idx]=res.project
      renderKnowledge()
      get('kbStatus').textContent=`${count(res.totalChunks,'chunk')} · ${formatBytes(res.indexBytes)} · ${res.indexedDocs} updated, ${res.unchangedDocs??0} unchanged (${res.elapsedMs??0} ms)`
      if(res.warning)get('kbStatus').textContent+=' · '+res.warning
      toast('Indexed path',`${res.indexedDocs} updated · ${count(res.totalChunks,'chunk')}`,'ok')
    }catch(e){get('kbStatus').textContent=String(e);report(e)}
  }
  async function runKbSearch(){
    const cur=ui.projects.find(p=>p.id===ui.selectedKbId)
    const q=get<HTMLInputElement>('kbQuery').value.trim()
    const host=get('kbHits')
    host.replaceChildren()
    if(!cur||!q)return
    try{
      const res=await invoke<KbSearchResult>('kb_search',{kbId:cur.id,query:q,topK:6})
      if(ui.selectedKbId!==cur.id||get<HTMLInputElement>('kbQuery').value.trim()!==q)return
      get('kbStatus').textContent=`${count(res.chunkCount,'chunk')} · ${formatBytes(res.indexBytes)} · ${res.latencyMs} ms · ${res.warning||(res.hybrid?'Hybrid':'CPU')}`
      const hits=res.hits??[]
      if(!hits.length){
        const p=document.createElement('p');p.className='branch-empty';p.textContent='No matching chunks above relevance threshold.'
        host.append(p);return
      }
      for(const h of hits){
        const card=document.createElement('button')
        card.type='button';card.className='hit-card'
        const head=document.createElement('div');head.className='hit-head'
        const left=document.createElement('span');left.textContent=`[${h.index}] ${h.docName} · ${h.location}`
        const right=document.createElement('span');right.textContent=`${(h.score*100).toFixed(0)}%`
        head.append(left,right)
        const p=document.createElement('p')
        p.textContent=h.snippet.slice(0,180)+(h.snippet.length>180?'…':'')
        card.append(head,p)
        card.onclick=()=>showCitation(h)
        host.append(card)
      }
    }catch(e){report(e)}
  }
  get('kbSearchBtn').onclick=()=>void runKbSearch()
  get<HTMLInputElement>('kbQuery').onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();void runKbSearch()}}
}
