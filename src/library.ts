import {refreshCacheNotice} from './cacheNotice'
import {get, ui, draft, state, save} from './state'
import {invoke} from './ipc'
import {type InstalledExtension,limit} from './protocol'
import {buildAgentOptions} from './toolPanel'
import {parseMcpToolName} from './agent'
import {report} from './engine'
import {button} from './view'
import {ask, openFormModal} from './dialogs'
import {toast} from './notify'
import {updateDraft} from './composer'
import {extensionPrompts} from './extensions'
import {extractVars, interpolatePrompt} from './prompts'

type DownloadPreview=Pick<InstalledExtension,'id'|'name'|'kind'|'version'|'description'> & {
  filename:string,url:string,bytes:number,promptCount:number,content:string
}

function reviewDownload(file:DownloadPreview){
  const modal=get<HTMLDialogElement>('extReview')
  const replacing=ui.extensions.some(ext=>ext.id===file.id)
  get('extReviewFile').textContent=file.filename
  get('extReviewSource').textContent=file.url
  get('extReviewMeta').textContent=[file.name,file.kind,`v${file.version}`,`${file.bytes.toLocaleString()} bytes`,`${file.promptCount} prompts`].join(' · ')
  get('extReviewDesc').textContent=file.description??''
  get('extReviewBody').textContent=file.content
  get('extReviewWarning').textContent=(replacing?`Replaces the existing extension “${file.id}”. `:'')+
    'Enabled extensions can add instructions to your chats. Install only content you trust.'
  get('extReviewConfirm').textContent=replacing?'Replace and enable':'Install and enable'
  modal.returnValue=''
  modal.showModal()
  modal.scrollTop=get('extReviewBody').scrollTop=0
  return new Promise<boolean>(resolve=>{
    get('extReviewCancel').onclick=()=>modal.close('cancel')
    get('extReviewConfirm').onclick=()=>modal.close('install')
    modal.onclose=()=>{
      get('extReviewBody').textContent=''
      modal.onclose=null
      resolve(modal.returnValue==='install')
    }
  })
}

async function installFile(filename:string,content:string){
  const installed=await invoke<InstalledExtension>('install_extension',{filename,content})
  const existingIdx=ui.extensions.findIndex(e=>e.id===installed.id)
  if(existingIdx>=0)ui.extensions[existingIdx]=installed
  else ui.extensions.push(installed)
  ui.extensions.sort((a,b)=>a.name.localeCompare(b.name))
  renderExtensions()
  renderPromptList()
  toast(`Installed ${installed.kind}`,installed.name,'ok')
}

function wireUrlInstall(){
  const input=get<HTMLInputElement>('extUrl')
  const install=get<HTMLButtonElement>('extUrlInstall')
  const status=get('extUrlStatus')
  const hint=status.textContent
  input.oninput=()=>{status.textContent=hint}
  input.onkeydown=e=>{
    if(e.key==='Enter'&&!e.isComposing){e.preventDefault();install.click()}
  }
  install.onclick=async()=>{
    const url=input.value.trim()
    if(!url){status.textContent='Paste a GitHub or raw Gist file URL.';input.focus();return}
    install.disabled=input.disabled=true
    status.textContent='Downloading for review…'
    let message=hint
    try{
      const file=await invoke<DownloadPreview>('preview_url_extension',{url})
      if(get('extensions').hidden||!await reviewDownload(file))return
      status.textContent='Installing…'
      await installFile(file.filename,file.content)
      input.value=''
    }catch(error){
      message=String(error)
    }finally{
      install.disabled=input.disabled=false
      status.textContent=message
    }
  }
}

// Enabled add-ons and agent tools ride along with every message, so show what they cost.
// Same 3.5 characters per token as the prompt estimate in protocol.ts.
function promptBudget(){
  const tokens=(text:string)=>Math.ceil(text.length/3.5)
  const groups=[
    {label:'Skills',items:[] as [string,number][]},{label:'Plugins',items:[] as [string,number][]},
    {label:'Agent tools',items:[] as [string,number][]},{label:'MCP tools',items:[] as [string,number][]}]
  for(const e of ui.extensions)if(e.enabled&&e.instructions?.trim())groups[e.kind==='skill'?0:1].items.push([e.name,tokens(e.instructions)])
  for(const tool of buildAgentOptions()?.tools??[]){
    const name=(tool.function as {name:string}).name,mcp=parseMcpToolName(name)
    groups[mcp?3:2].items.push([mcp?`${mcp.serverId}: ${mcp.toolName}`:name,tokens(JSON.stringify(tool))])
  }
  const used=groups.filter(g=>g.items.length).map(g=>({...g,total:g.items.reduce((n,[,t])=>n+t,0)}))
  const total=used.reduce((n,g)=>n+g.total,0)
  // A quarter of the context: past that, little room is left for the chat itself.
  const budget=Math.floor(limit/4)
  const pct=(n:number)=>(n/budget*100).toFixed(1)+'%'
  const fmt=(n:number)=>n.toLocaleString('en-US')
  const el=(tag:string,cls='',text='')=>{const e=document.createElement(tag);if(cls)e.className=cls;if(text)e.textContent=text;return e}
  const box=el('div','ext-budget')
  box.classList.toggle('warn',total>budget)
  box.append(el('p','ext-note',`Skills, plugins and agent tools are sent with every message. Keep them under a quarter of the context (${fmt(budget)} tokens) so the chat has room.`))
  const head=el('div','ext-head')
  head.append(el('strong','','Sent with every message'),el('span','',`${fmt(total)} / ${fmt(budget)} tokens (${pct(total)})`))
  const bar=el('div','ext-bar')
  bar.setAttribute('role','img')
  bar.setAttribute('aria-label',total?used.map(g=>`${g.label} ${fmt(g.total)} tokens`).join(', '):'Nothing sent')
  for(const g of used){
    const seg=el('span')
    seg.dataset.group=String(groups.indexOf(groups.find(x=>x.label===g.label)!))
    seg.style.width=Math.min(100,g.total/budget*100)+'%'
    bar.append(seg)
  }
  box.append(head,bar)
  for(const g of used){
    const row=el('div','ext-row')
    const dot=el('i')
    dot.dataset.group=String(groups.indexOf(groups.find(x=>x.label===g.label)!))
    const list=el('ul')
    list.hidden=true
    for(const [name,t] of g.items.sort((a,b)=>b[1]-a[1]))list.append(el('li','',`${name} · ${fmt(t)} tokens`))
    const more=el('button','ext-more',`Show ${g.items.length}`) as HTMLButtonElement
    more.setAttribute('aria-expanded','false')
    more.onclick=()=>{list.hidden=!list.hidden;more.setAttribute('aria-expanded',String(!list.hidden));more.textContent=`${list.hidden?'Show':'Hide'} ${g.items.length}`}
    row.append(dot,el('span','ext-label',g.label),el('span','ext-count',`${fmt(g.total)} tokens · ${pct(g.total)}`),more)
    box.append(row,list)
  }
  return box
}
export function renderExtensions(){
  refreshCacheNotice()
  const host=get('extList')
  host.replaceChildren(promptBudget())
  if(!ui.extensions.length){
    const empty=document.createElement('p')
    empty.className='branch-empty'
    empty.textContent='No skills or plugins installed yet. Install a .md skill (SKILL.md) or .json plugin manifest.'
    host.append(empty)
    return
  }
  for(const ext of ui.extensions){
    const card=document.createElement('div')
    card.className='ext-card'+(ext.enabled?'':' disabled')
    const top=document.createElement('div')
    top.className='ext-top'
    const name=document.createElement('strong')
    name.textContent=ext.name
    name.title=ext.name
    const badge=document.createElement('span')
    badge.className='ext-kind'
    badge.textContent=ext.kind
    const toggle=document.createElement('input')
    toggle.type='checkbox'
    toggle.checked=ext.enabled
    toggle.title=ext.enabled?'Disable':'Enable'
    toggle.onchange=async()=>{
      try{
        const updated=await invoke<InstalledExtension>('toggle_extension',{id:ext.id,enabled:toggle.checked})
        const idx=ui.extensions.findIndex(e=>e.id===ext.id)
        if(idx>=0)ui.extensions[idx]=updated
        renderExtensions()
        renderPromptList()
      }catch(e){report(e);toggle.checked=ext.enabled}
    }
    top.append(name,badge,toggle)
    card.append(top)
    if(ext.description){
      const desc=document.createElement('p')
      desc.textContent=ext.description
      card.append(desc)
    }
    const foot=document.createElement('div')
    foot.className='ext-foot'
    const meta=[
      ext.version?`v${ext.version}`:'',
      ext.instructions?`${ext.instructions.length} chars`:'',
      ext.prompts?.length?`${ext.prompts.length} prompt${ext.prompts.length===1?'':'s'}`:''
    ].filter(Boolean).join(' · ')
    const info=document.createElement('span')
    info.textContent=meta||'Active'
    const remove=button('Remove',async()=>{
      if(await ask('Remove extension?','Remove',ext.name)===null)return
      try{
        await invoke('remove_extension',{id:ext.id})
        ui.extensions=ui.extensions.filter(e=>e.id!==ext.id)
        renderExtensions()
        renderPromptList()
        toast('Removed',ext.name,'info')
      }catch(e){report(e)}
    })
    foot.append(info,remove)
    card.append(foot)
    host.append(card)
  }
}

export async function loadExtensions(){
  try{
    ui.extensions=await invoke<InstalledExtension[]>('list_extensions')
  }catch{
    ui.extensions=[]
  }
}

export function insertIntoDraft(text:string){
  const start=draft.selectionStart??draft.value.length
  const end=draft.selectionEnd??draft.value.length
  draft.setRangeText(text,start,end,'end')
  draft.focus()
  updateDraft()
}

export function renderPromptList(){
  const host=get('promptList')
  host.replaceChildren()
  const q=get<HTMLInputElement>('promptSearch').value.trim().toLowerCase()
  const all=[...state.prompts,...extensionPrompts(ui.extensions)]
  const matched=all.filter(p=>!q||[p.name,p.category??'',p.body].some(s=>s.toLowerCase().includes(q)))
  if(!matched.length){
    const empty=document.createElement('p')
    empty.className='branch-empty'
    empty.textContent=q?'No matching prompts':'No saved prompts yet.'
    host.append(empty)
    return
  }
  for(const tpl of matched){
    const item=document.createElement('div')
    item.className='prompt-item'
    const top=document.createElement('div')
    top.className='prompt-item-top'
    const useBtn=button(tpl.name+(tpl.fromPlugin?` · ${tpl.fromPlugin}`:''),async()=>{
      get('prompts').hidePopover?.()
      const vars=extractVars(tpl.body)
      if(!vars.length){
        insertIntoDraft(tpl.body)
        return
      }
      const values=await openFormModal(tpl.name,'Insert',vars.map(v=>({
        key:v.name,
        label:v.name,
        value:v.defaultValue,
        multiline:v.name.toLowerCase()==='code'||v.name.toLowerCase()==='text'||v.name.toLowerCase()==='context',
        placeholder:v.defaultValue||`Enter ${v.name}…`
      })))
      if(values)insertIntoDraft(interpolatePrompt(tpl.body,values))
    })
    useBtn.className='pi-use'
    top.append(useBtn)
    if(!tpl.fromPlugin){
      const editBtn=button('Edit',async()=>{
        get('prompts').hidePopover?.()
        const res=await openFormModal('Edit prompt','Save',[
          {key:'name',label:'Name',value:tpl.name},
          {key:'category',label:'Category',value:tpl.category??''},
          {key:'body',label:'Template body ({{variable}} supported)',value:tpl.body,multiline:true}
        ])
        if(!res||!res.name.trim()||!res.body.trim())return
        tpl.name=res.name.trim()
        tpl.category=res.category.trim()||undefined
        tpl.body=res.body
        save()
        renderPromptList()
      })
      editBtn.className='pi-act'
      const delBtn=button('×',()=>{
        state.prompts=state.prompts.filter(p=>p.id!==tpl.id)
        save()
        renderPromptList()
      })
      delBtn.className='pi-act'
      delBtn.title='Delete prompt'
      top.append(editBtn,delBtn)
    }
    const body=document.createElement('div')
    body.className='prompt-item-body'
    body.textContent=tpl.body.replace(/\s+/g,' ').trim()
    item.append(top,body)
    const vars=extractVars(tpl.body)
    if(vars.length){
      const row=document.createElement('div')
      row.className='prompt-vars'
      for(const v of vars){
        const chip=document.createElement('span')
        chip.textContent=`{{${v.name}}}`
        row.append(chip)
      }
      item.append(row)
    }
    host.append(item)
  }
}

export function wireLibrary(){
  // Prompt library wiring
  renderPromptList()
  get('promptsBtn').onclick=renderPromptList
  get('prompts').ontoggle=()=>{if(get('prompts').matches(':popover-open'))renderPromptList()}
  get<HTMLInputElement>('promptSearch').oninput=renderPromptList
  get('newPrompt').onclick=async()=>{
    get('prompts').hidePopover?.()
    const res=await openFormModal('New prompt template','Save',[
      {key:'name',label:'Name',placeholder:'e.g. Bug triage'},
      {key:'category',label:'Category',placeholder:'Optional'},
      {key:'body',label:'Template ({{variable}} or {{var:default}})',multiline:true,placeholder:'Analyze {{issue}} in {{file:src/main.ts}}'}
    ])
    if(!res||!res.name.trim()||!res.body.trim())return
    state.prompts.unshift({
      id:crypto.randomUUID(),
      name:res.name.trim(),
      category:res.category.trim()||undefined,
      body:res.body
    })
    save()
    renderPromptList()
    toast('Prompt saved',res.name.trim(),'ok')
  }

  // Extensions & Skills wiring
  wireUrlInstall()
  const extFile=get<HTMLInputElement>('extFile')
  get('extInstall').onclick=()=>extFile.click()
  extFile.onchange=async()=>{
    const file=extFile.files?.[0]
    extFile.value=''
    if(!file)return
    try{
      const content=await file.text()
      await installFile(file.name,content)
    }catch(e){report(e)}
  }
  get('extCreate').onclick=async()=>{
    const res=await openFormModal('Create skill','Install',[
      {key:'name',label:'Skill name',placeholder:'e.g. concise-rust'},
      {key:'description',label:'Description',placeholder:'Short summary'},
      {key:'instructions',label:'Instructions',multiline:true,placeholder:'Rules appended when this skill is enabled'}
    ])
    if(!res||!res.name.trim()||!res.instructions.trim())return
    const md=`---\nname: ${res.name.trim()}\ndescription: ${res.description.trim()}\n---\n\n${res.instructions.trim()}\n`
    try{
      const installed=await invoke<InstalledExtension>('install_extension',{filename:`${res.name.trim()}.md`,content:md})
      const existingIdx=ui.extensions.findIndex(e=>e.id===installed.id)
      if(existingIdx>=0)ui.extensions[existingIdx]=installed
      else ui.extensions.push(installed)
      ui.extensions.sort((a,b)=>a.name.localeCompare(b.name))
      renderExtensions()
      toast('Skill installed',installed.name,'ok')
    }catch(e){report(e)}
  }

}
