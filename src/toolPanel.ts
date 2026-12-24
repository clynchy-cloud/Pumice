import {invoke} from './ipc'
import {type ApprovalMode, type ToolPermissions, DEFAULT_PERMISSIONS, type McpConfig, type McpServerConfig, mcpBlocked, isDestructiveTool, evaluatePermission, isLikelyMutatingMcpTool, TOOL_CATALOG, type PermissionMode, type McpToolInfo} from './tools'
import {ui, get, toolApprovalModal, state, mcpDiscovered, draft, toolsDrawer, save} from './state'
import {type AgentWorkflow} from './protocol'
import {wholePcTools,type ToolCallSpec, parseMcpToolName, buildOpenAiTools} from './agent'
import {refreshAfterTool} from './editor'
import {type AgentOptions, busy} from './inference'
import {button} from './view'
import {running, report} from './engine'
import {extractVars, interpolatePrompt} from './prompts'
import {openFormModal, openDrawer} from './dialogs'
import {ensureChat, submit} from './composer'
import {toast} from './notify'
import {controls} from './chat'
import {insertIntoDraft} from './library'
import {toolUseHint} from './protocol'
import {explain, explainText, settingHelp} from './help'

// --- Milestone 9a: Tools, MCP, Permissions & Approval ---
// Discovered tool lists survive restarts. The backend still checks each call against the live server.
const MCP_CACHE='pumice.mcpTools'
const mcpSignature=(s?:McpServerConfig)=>s&&JSON.stringify([s.command,s.args])
function saveMcpCache(){
  const entries=[...mcpDiscovered].map(([id,tools])=>[id,mcpSignature(ui.mcpConfig.servers.find(s=>s.id===id)),tools])
  try{localStorage.setItem(MCP_CACHE,JSON.stringify(entries))}catch{}
}
async function discoverTools(srv:McpServerConfig){
  const res=await invoke<{tools?:McpToolInfo[]}>('mcp_list_tools',{serverId:srv.id,approved:true})
  const list=Array.isArray(res?.tools)?res.tools:[]
  mcpDiscovered.set(srv.id,list)
  saveMcpCache()
  renderMcpList()
  return list.length
}
const confirmStart=async(srv:McpServerConfig)=>ui.toolPermissions.approvalMode==='full'||confirmToolApproval({title:'Start MCP server',scope:srv.command,args:srv.args,destructive:true})

// Turning a server on is enough: load its tools, switch the agent on and give it room to use them.
async function useServer(srv:McpServerConfig){
  try{
    if(!await confirmStart(srv))return
    const count=await discoverTools(srv)
    state.agentEnabled=true
    state.agentMaxSteps=Math.max(state.agentMaxSteps,50)
    get<HTMLInputElement>('agentMaxSteps').value=String(state.agentMaxSteps)
    controls();save()
    toast('Tools ready',`${srv.name}: ${count} tool(s). Agent is on.`,'ok')
  }catch(e){report(e)}
}

// Servers added outside this window have no tool list yet. Full access is the only mode that starts them unasked.
export async function loadNewMcpTools(){
  if(ui.toolPermissions.approvalMode!=='full')return
  for(const srv of ui.mcpConfig.servers){
    if(!srv.enabled||mcpDiscovered.has(srv.id))continue
    try{await discoverTools(srv)}catch(e){report(e)}
  }
}

export async function loadToolsState(){
  try{
    const p=await invoke<ToolPermissions>('tool_permissions_get')
    ui.toolPermissions={...DEFAULT_PERMISSIONS,...p}
  }catch{ui.toolPermissions={...DEFAULT_PERMISSIONS}}
  try{
    const c=await invoke<McpConfig>('mcp_config_get')
    ui.mcpConfig=Array.isArray(c?.servers)?c:{servers:[]}
  }catch{ui.mcpConfig={servers:[]}}
  try{
    for(const [id,signature,tools] of JSON.parse(localStorage.getItem(MCP_CACHE)??'[]')){
      if(Array.isArray(tools)&&signature===mcpSignature(ui.mcpConfig.servers.find(s=>s.id===id)))mcpDiscovered.set(id,tools)
    }
  }catch{}
  try{
    const w=await invoke<{workflows?:AgentWorkflow[]}>('workflows_get')
    ui.workflows=Array.isArray(w?.workflows)?w.workflows:[]
  }catch{ui.workflows=[]}
}

export function setToolsTab(tab:'perms'|'mcp'|'wf'|'run'){
  get('toolsPermsPane').hidden=tab!=='perms'
  get('toolsMcpPane').hidden=tab!=='mcp'
  get('toolsWfPane').hidden=tab!=='wf'
  get('toolsRunPane').hidden=tab!=='run'
  get('toolsTabPerms').classList.toggle('active',tab==='perms')
  get('toolsTabMcp').classList.toggle('active',tab==='mcp')
  get('toolsTabWf').classList.toggle('active',tab==='wf')
  get('toolsTabRun').classList.toggle('active',tab==='run')
  if(tab==='perms')renderPermissionsList()
  if(tab==='mcp')renderMcpList()
  if(tab==='wf')renderWorkflowsList()
  if(tab==='run')updateToolRunScope()
}

export function confirmToolApproval(opts:{title:string,scope:string,args:unknown,destructive:boolean}):Promise<boolean>{
  get('taTitle').textContent=opts.title
  const badge=get('taBadge')
  badge.textContent=opts.destructive?'DESTRUCTIVE':'APPROVAL'
  badge.className='badge'+(opts.destructive?' danger':'')
  explain(badge,opts.destructive?'destructive':'approval')
  get('taScope').textContent=opts.scope
  get('taArgs').textContent=typeof opts.args==='string'?opts.args:JSON.stringify(opts.args,null,2)
  toolApprovalModal.returnValue='deny'
  toolApprovalModal.showModal()
  return new Promise(resolve=>{
    get('taApprove').onclick=()=>{toolApprovalModal.returnValue='approve';toolApprovalModal.close('approve')}
    get('taDeny').onclick=()=>{toolApprovalModal.returnValue='deny';toolApprovalModal.close('deny')}
    toolApprovalModal.onclose=()=>resolve(toolApprovalModal.returnValue==='approve')
  })
}

export async function executeBuiltInTool(toolKey:string,args:Record<string,unknown>,runId?:string){
  const destructive=isDestructiveTool(toolKey)
  const decision=evaluatePermission(ui.toolPermissions,toolKey,destructive)
  if(decision==='blocked'){
    throw Error(`Tool '${toolKey}' is disabled. Enable it in Tools & MCP → Permissions.`)
  }
  const workspaceRoot=ui.wholePc?'*':state.workspaceDir
  if((toolKey==='edit_file'||toolKey==='run_command')&&!workspaceRoot)throw Error('Select a workspace directory first.')
  let approved=false
  if(decision==='approve'){
    const scope=toolKey==='run_command'
      ?`Starts in ${ui.wholePc?'your user folder':workspaceRoot}. This command can access files outside the workspace and the internet with your permissions.`
      :toolKey.startsWith('fs_')||toolKey==='edit_file'
      ?ui.wholePc?'Whole PC: any drive on this computer.':`Workspace: ${state.workspaceDir||'(none selected)'}`
      :toolKey==='python_exec'
        ?'Python runs with your user permissions. It can access your files and network.'
        :'Public web (10s timeout, 256 KiB cap)'
    approved=await confirmToolApproval({title:`Run ${toolKey}`,scope,args,destructive})
    if(!approved)throw Error('Tool execution denied by user.')
  }
  const result=toolKey==='edit_file'
    ?await invoke<unknown>('edit_file',{workspaceRoot,args,approved})
    :toolKey==='run_command'
      ?await invoke<unknown>('run_command',{workspaceRoot,args,approved,runId:runId??null})
      :await invoke<unknown>('tool_execute',{tool:toolKey,args,workspaceRoot:workspaceRoot||null,approved,runId:runId??null})
  if(['fs_write','edit_file','run_command','fs_delete'].includes(toolKey)){
    await refreshAfterTool(workspaceRoot,toolKey,result)
  }
  return result
}

export async function executeMcpTool(serverId:string,toolName:string,args:Record<string,unknown>,runId?:string){
  const server=ui.mcpConfig.servers.find(s=>s.id===serverId)
  const tool=mcpDiscovered.get(serverId)?.find(t=>t.name===toolName)??{name:toolName}
  const destructive=isLikelyMutatingMcpTool(toolName,tool.annotations)
  const permKey=destructive?'mcp_write':'mcp_read'
  const decision=evaluatePermission(ui.toolPermissions,permKey,true,server)
  if(!server||mcpBlocked(ui.toolPermissions,tool,server)){
    throw Error(`MCP tool calls (${permKey}) are disabled in permissions.`)
  }
  let approved=false
  if(decision==='approve'){
    approved=await confirmToolApproval({
      title:`MCP: ${serverId} / ${toolName}`,
      scope:`External stdio MCP server (${serverId})`,
      args,
      destructive
    })
    if(!approved)throw Error('MCP tool call denied by user.')
  }
  return invoke<unknown>('mcp_call_tool',{serverId,toolName,arguments:args,destructive,approved,runId:runId??null})
}

export async function runAgentToolCall(call:ToolCallSpec,runId:string){
  const mcp=parseMcpToolName(call.name)
  try{
    const res=mcp
      ?await executeMcpTool(mcp.serverId,mcp.toolName,call.args,runId)
      :await executeBuiltInTool(call.name,call.args,runId)
    return {status:'ok' as const,output:JSON.stringify(res,null,2),server:mcp?.serverId}
  }catch(e){
    const msg=String(e)
    const status=/denied/i.test(msg)?'denied' as const:/cancelled/i.test(msg)?'cancelled' as const:'error' as const
    return {status,error:msg,server:mcp?.serverId}
  }
}

export function buildAgentOptions():AgentOptions|undefined{
  const wf=ui.activeWorkflowOverride
  if(!state.agentEnabled && !wf)return undefined
  const mcpList:Array<McpToolInfo & {serverId:string,server:McpServerConfig}>=[]
  for(const [serverId,tools] of mcpDiscovered){
    const server=ui.mcpConfig.servers.find(s=>s.id===serverId&&s.enabled)
    if(server)for(const t of tools)mcpList.push({...t,serverId,server})
  }
  const tools=buildOpenAiTools(ui.toolPermissions,mcpList,wf?.tools)
  if(!tools.length)return undefined
  return {
    maxSteps:wf?.maxSteps??state.agentMaxSteps,
    tools:ui.wholePc?wholePcTools(tools):tools,
    onStepStatus(text){get('saved').textContent=text},
    runTool:runAgentToolCall
  }
}

export function renderWorkflowsList(){
  const host=get('wfList')
  host.replaceChildren()
  if(!ui.workflows.length){
    const p=document.createElement('p');p.className='branch-empty'
    p.textContent='No saved workflows yet. Create a reusable multi-step prompt + tool workflow.'
    host.append(p);return
  }
  for(const wf of ui.workflows){
    const card=document.createElement('div');card.className='wf-card'
    const head=document.createElement('div');head.className='wf-head'
    const name=document.createElement('strong');name.textContent=wf.name
    const runBtn=button('Run',async()=>{
      if(!running())return report('Load a model before running a workflow.')
      if(busy())return report('Finish the current request first.')
      const vars=extractVars(wf.prompt)
      let filled=wf.prompt
      if(vars.length){
        const vals=await openFormModal(`Run: ${wf.name}`,'Run',vars.map(v=>({
          key:v.name,label:v.name,value:v.defaultValue,placeholder:`Enter ${v.name}…`
        })))
        if(!vals)return
        filled=interpolatePrompt(wf.prompt,vals)
      }
      openDrawer(null)
      const chat=ensureChat()
      chat.draft=filled
      draft.value=filled
      ui.activeWorkflowOverride={maxSteps:wf.maxSteps,tools:wf.tools}
      try{await submit()}
      finally{ui.activeWorkflowOverride=null}
    })
    runBtn.className='run'
    explain(runBtn,'wf:run')
    const editBtn=button('Edit',async()=>{
      const res=await openFormModal('Edit workflow','Save',[
        {key:'name',label:'Workflow name',help:settingHelp['wf:name'],value:wf.name},
        {key:'description',label:'Description',help:settingHelp['wf:description'],value:wf.description},
        {key:'maxSteps',label:'Max tool uses',help:settingHelp['wf:maxSteps'],value:String(wf.maxSteps)},
        {key:'tools',label:'Allowed tools (comma-separated, blank = all enabled)',help:settingHelp['wf:tools'],value:wf.tools.join(', ')},
        {key:'prompt',label:'Prompt template ({{var}} supported)',help:settingHelp['wf:prompt'],value:wf.prompt,multiline:true}
      ])
      if(!res||!res.name.trim()||!res.prompt.trim())return
      wf.name=res.name.trim()
      wf.description=res.description.trim()
      wf.maxSteps=Math.max(1,Math.floor(Number(res.maxSteps))||6)
      wf.tools=res.tools.split(',').map(s=>s.trim()).filter(Boolean)
      wf.prompt=res.prompt.trim()
      try{
        const savedWf=await invoke<{workflows:AgentWorkflow[]}>('workflows_save',{data:{workflows:ui.workflows}})
        ui.workflows=savedWf.workflows
        renderWorkflowsList()
      }catch(e){report(e)}
    })
    const delBtn=button('×',async()=>{
      ui.workflows=ui.workflows.filter(x=>x.id!==wf.id)
      try{
        const savedWf=await invoke<{workflows:AgentWorkflow[]}>('workflows_save',{data:{workflows:ui.workflows}})
        ui.workflows=savedWf.workflows
        renderWorkflowsList()
      }catch(e){report(e)}
    })
    delBtn.setAttribute('aria-label','Delete workflow')
    explain(editBtn,'wf:edit')
    explain(delBtn,'wf:delete')
    head.append(name,runBtn,editBtn,delBtn)
    card.append(head)
    if(wf.description){
      const p=document.createElement('p');p.textContent=wf.description;card.append(p)
    }
    const meta=document.createElement('div');meta.className='wf-meta'
    meta.textContent=`max ${wf.maxSteps} tool uses · ${wf.tools.length?wf.tools.join(', '):'all enabled tools'}`
    card.append(meta)
    host.append(card)
  }
}

const approvalLabels={ask:'Ask',auto:'Auto',full:'Full access'}
function renderApproval(){
  const mode=ui.toolPermissions.approvalMode??'auto'
  const locked=ui.toolPermissions.readOnly===true
  const trigger=get('approvalsBtn')
  const label=locked?'Read-only':approvalLabels[mode]
  trigger.dataset.mode=mode
  trigger.dataset.locked=String(locked)
  get('approvalLabel').textContent=label
  trigger.setAttribute('aria-label','Tool approvals: '+label)
  get('approvals').querySelectorAll<HTMLButtonElement>('[data-policy-mode]').forEach(option=>{
    option.setAttribute('aria-pressed',String(option.dataset.policyMode===mode))
  })
  get('approvalTitle').textContent=locked?'Read-only lock is on':'How should Pumice approve tools?'
}

async function persist(savePolicy:()=>Promise<void>){
  const trigger=get<HTMLButtonElement>('approvalsBtn')
  if(trigger.disabled)return
  trigger.disabled=true
  get('toolsPermsPane').querySelectorAll<HTMLInputElement|HTMLSelectElement>('#readOnlyLock,select').forEach(c=>c.disabled=true)
  try{await savePolicy()}catch(e){report(e)}
  finally{
    trigger.disabled=false
    renderApproval()
    renderPermissionsList()
    updateToolRunScope()
  }
}

function wireApprovals(){
  const menu=get('approvals')
  const trigger=get('approvalsBtn')
  const position=()=>{
    const rect=trigger.getBoundingClientRect()
    const left=Math.min(rect.left,innerWidth-menu.offsetWidth-12)
    const top=rect.top-menu.offsetHeight-8
    menu.style.left=Math.max(12,left)+'px'
    menu.style.top=Math.max(12,top>=12?top:Math.min(rect.bottom+8,innerHeight-menu.offsetHeight-12))+'px'
  }
  menu.ontoggle=event=>{
    if((event as ToggleEvent).newState==='open'){
      position()
      window.addEventListener('resize',position)
    }else window.removeEventListener('resize',position)
  }
  get('approvalSettings').onclick=()=>{
    menu.hidePopover?.()
    openDrawer('tools')
    setToolsTab('perms')
    get('readOnlyLock').focus()
  }
  menu.querySelectorAll<HTMLButtonElement>('[data-policy-mode]').forEach(option=>{
    option.onclick=async()=>{
      menu.hidePopover?.()
      const approvalMode=option.dataset.policyMode as ApprovalMode
      if(approvalMode!==ui.toolPermissions.approvalMode){
        await persist(async()=>{
          ui.toolPermissions=await invoke<ToolPermissions>('tool_permissions_save',{
            permissions:{...ui.toolPermissions,approvalMode}
          })
        })
      }
      trigger.focus()
    }
  })
  renderApproval()
}

const modeLabels={allow:'Always allow',ask:'Ask first',disabled:'Disabled'}

async function allowAll(){
  const ok=await confirmToolApproval({title:'Enable all tools',scope:'Every tool will be set to Always allow. With Full access, the AI can then change or delete files and run commands without asking you.',args:'',destructive:true})
  if(!ok)return
  await persist(async()=>{
    const permissions={...ui.toolPermissions}
    for(const spec of TOOL_CATALOG)permissions[spec.key]='allow'
    ui.toolPermissions=await invoke<ToolPermissions>('tool_permissions_save',{permissions})
    const servers=ui.mcpConfig.servers.map(s=>({...s,permissions:{}}))
    ui.mcpConfig=await invoke<McpConfig>('mcp_config_save',{config:{servers}})
    toast('All tools enabled','Every tool is set to Always allow.','ok')
  })
}

export function renderPermissionsList(){
  get('allowAll').onclick=allowAll
  get('toolUseHint').textContent=toolUseHint()
  explain(get('allowAll'),'allowAll')
  const lock=get<HTMLInputElement>('readOnlyLock')
  lock.checked=ui.toolPermissions.readOnly===true
  lock.disabled=false
  lock.onchange=()=>persist(async()=>{
    ui.toolPermissions=await invoke<ToolPermissions>('tool_permissions_save',{permissions:{...ui.toolPermissions,readOnly:lock.checked}})
  })
  const host=get('permsList')
  host.replaceChildren()
  for(const spec of TOOL_CATALOG){
    const row=document.createElement('div')
    row.className='perm-row'
    row.dataset.tooltip=settingHelp['perm:'+spec.key]
    const top=document.createElement('div')
    top.className='perm-top'
    const label=document.createElement('strong')
    label.textContent=spec.label
    explain(label,'perm:'+spec.key)
    top.append(label)
    if(spec.destructive){
      const d=document.createElement('span')
      d.className='tag-danger'
      d.textContent=lock.checked?'Locked':'Changes things'
      row.classList.toggle('locked',lock.checked)
      explain(d,'destructive')
      top.append(d)
    }
    const sel=document.createElement('select')
    sel.dataset.permKey=spec.key
    sel.setAttribute('aria-label',spec.label)
    explain(sel,'permMode')
    for(const [val,text] of [['allow','Always allow'],['ask','Ask first'],['disabled','Disabled']] as const){
      const o=document.createElement('option')
      o.value=val;o.textContent=text
      sel.append(o)
    }
    sel.disabled=lock.checked&&spec.destructive
    sel.value=String(ui.toolPermissions[spec.key]??'ask')
    sel.onchange=()=>persist(async()=>{
      const permissions={...ui.toolPermissions,[spec.key]:sel.value as PermissionMode}
      ui.toolPermissions=await invoke<ToolPermissions>('tool_permissions_save',{permissions})
      toast('Permission updated',spec.label+': '+sel.value,'ok')
    })
    top.append(sel)
    const desc=document.createElement('div')
    desc.className='perm-desc'
    desc.textContent=`${spec.category} · ${spec.desc}`
    row.append(top,desc)
    host.append(row)
  }
  const policies=get('serverPolicies')
  policies.replaceChildren()
  for(const server of ui.mcpConfig.servers){
    const card=document.createElement('div')
    card.className='mcp-card'
    const title=document.createElement('strong')
    title.textContent=server.name+' (added tools)'
    card.append(title)
    for(const key of ['mcp_read','mcp_write'] as const){
      const label=document.createElement('label')
      label.className='perm-top'
      label.textContent=key==='mcp_read'?'Tools that only read':lock.checked?'Tools that change things (locked)':'Tools that change things'
      const select=document.createElement('select')
      select.dataset.serverId=server.id
      select.dataset.policy=key
      for(const [value,text] of [['',`Same as above: ${modeLabels[(ui.toolPermissions[key] as PermissionMode|undefined)??'ask']}`],['allow','Always allow'],['ask','Ask first'],['disabled','Disabled']]){
        select.append(new Option(text,value))
      }
      select.disabled=lock.checked&&key==='mcp_write'
      select.value=server.permissions?.[key]??''
      select.onchange=()=>persist(async()=>{
        const permissions={...server.permissions}
        if(select.value)permissions[key]=select.value as PermissionMode
        else delete permissions[key]
        const servers=ui.mcpConfig.servers.map(s=>s.id===server.id?{...s,permissions}:s)
        ui.mcpConfig=await invoke<McpConfig>('mcp_config_save',{config:{servers}})
      })
      label.append(select)
      explain(select,'serverPolicy')
      card.append(label)
    }
    policies.append(card)
  }
}

export function renderMcpList(){
  const host=get('mcpList')
  host.replaceChildren()
  if(!ui.mcpConfig.servers.length){
    const p=document.createElement('p');p.className='branch-empty'
    p.textContent='No MCP servers configured. Add a local stdio MCP server to discover and call its tools.'
    host.append(p);return
  }
  for(const srv of ui.mcpConfig.servers){
    const card=document.createElement('div');card.className='mcp-card'
    const top=document.createElement('div');top.className='mcp-top'
    const name=document.createElement('strong');name.textContent=srv.name
    const en=document.createElement('input')
    en.type='checkbox';en.checked=srv.enabled;en.setAttribute('aria-label','Enable '+srv.name)
    explain(en,'mcp:enable')
    en.onchange=async()=>{
      const servers=ui.mcpConfig.servers.map(s=>s===srv?{...s,enabled:en.checked}:s)
      try{ui.mcpConfig=await invoke<McpConfig>('mcp_config_save',{config:{servers}})}
      catch(e){report(e);renderMcpList();return}
      renderMcpList()
      const saved=ui.mcpConfig.servers.find(s=>s.id===srv.id)
      if(saved?.enabled)await useServer(saved)
    }
    top.append(name,en)
    const cmd=document.createElement('div');cmd.className='mcp-cmd'
    cmd.textContent=[srv.command,...srv.args].join(' ')
    const acts=document.createElement('div');acts.className='mcp-acts'
    acts.append(
      button('Discover tools',async()=>{
        try{
          if(!await confirmStart(srv))return
          const count=await discoverTools(srv)
          toast('MCP connected',`${srv.name}: ${count} tool(s)`,'ok')
        }catch(e){report(e)}
      }),
      button('Remove',async()=>{
        ui.mcpConfig.servers=ui.mcpConfig.servers.filter(s=>s.id!==srv.id)
        mcpDiscovered.delete(srv.id)
        saveMcpCache()
        try{ui.mcpConfig=await invoke<McpConfig>('mcp_config_save',{config:ui.mcpConfig});renderMcpList()}
        catch(e){report(e)}
      })
    )
    const discover=acts.children[0] as HTMLButtonElement
    discover.disabled=!srv.enabled||evaluatePermission(ui.toolPermissions,'mcp_read',true,srv)==='blocked'
    explain(discover,'mcp:discover')
    explain(acts.children[1] as HTMLElement,'mcp:remove')
    card.append(top,cmd,acts)
    const tools=mcpDiscovered.get(srv.id)
    if(srv.enabled&&!tools){
      const note=document.createElement('small');note.className='hint'
      note.textContent='Tools not loaded, so the AI can’t use them yet. Press Discover tools.'
      card.append(note)
    }
    if(tools?.length){
      const tbox=document.createElement('div');tbox.className='mcp-tools'
      for(const t of tools){
        const btn=button(t.name,async()=>{
          const res=await openFormModal(`Call MCP: ${t.name}`,'Continue',[
            {key:'args',label:'JSON arguments',help:settingHelp.toolRunArgs,value:'{}',multiline:true}
          ])
          if(!res)return
          try{
            const parsed=JSON.parse(res.args||'{}')
            const out=await executeMcpTool(srv.id,t.name,parsed)
            ui.lastToolOutput=JSON.stringify(out,null,2)
            get('toolRunOut').textContent=ui.lastToolOutput
            get('toolInsertDraft').hidden=false
            setToolsTab('run')
            toast('MCP tool finished',t.name,'ok')
          }catch(e){report(e)}
        })
        btn.disabled=mcpBlocked(ui.toolPermissions,t,srv)
        explainText(btn,settingHelp['mcp:call']+(t.description?'\n'+t.description.slice(0,400):''))
        tbox.append(btn)
      }
      card.append(tbox)
    }
    host.append(card)
  }
}

export function updateToolRunScope(){
  const sel=get<HTMLSelectElement>('toolRunSelect')
  const key=sel.value
  const spec=TOOL_CATALOG.find(t=>t.key===key)
  const decision=evaluatePermission(ui.toolPermissions,key)
  const mode=ui.toolPermissions.readOnly&&spec?.destructive?'locked':{blocked:'disabled',approve:'ask',run:'allow'}[decision]
  get('toolRunScope').textContent=`Permission: ${mode}${spec?.destructive?' · destructive (confirms args)':''}`
}

export async function runSelectedTool(){
  const key=get<HTMLSelectElement>('toolRunSelect').value
  const rawArgs=get<HTMLTextAreaElement>('toolRunArgs').value.trim()||'{}'
  const outEl=get('toolRunOut')
  try{
    const parsed=JSON.parse(rawArgs)
    outEl.textContent=`Running ${key}…`
    const result=await executeBuiltInTool(key,parsed)
    ui.lastToolOutput=JSON.stringify(result,null,2)
    outEl.textContent=ui.lastToolOutput
    get('toolInsertDraft').hidden=false
  }catch(e){
    outEl.textContent=`[blocked/error] ${String(e)}`
    report(e)
  }
}

export function renderToolsView(){
  get<HTMLInputElement>('agentMaxSteps').value=String(state.agentMaxSteps)
  const sel=get<HTMLSelectElement>('toolRunSelect')
  if(!sel.childElementCount){
    for(const spec of TOOL_CATALOG.filter(t=>!t.key.startsWith('mcp_'))){
      const o=document.createElement('option')
      o.value=spec.key;o.textContent=`${spec.label} (${spec.key})`
      sel.append(o)
    }
    get<HTMLTextAreaElement>('toolRunArgs').value=JSON.stringify(TOOL_CATALOG[0].sampleArgs,null,2)
  }
  renderPermissionsList()
  renderMcpList()
  renderWorkflowsList()
  updateToolRunScope()
}

export function wireTools(){
  wireApprovals()
  get('toolsBtn').onclick=()=>openDrawer(toolsDrawer.hidden?'tools':null)
  get('toolsClose').onclick=()=>openDrawer(null)
  get('toolsTabPerms').onclick=()=>setToolsTab('perms')
  get('toolsTabMcp').onclick=()=>setToolsTab('mcp')
  get('toolsTabWf').onclick=()=>setToolsTab('wf')
  get('toolsTabRun').onclick=()=>setToolsTab('run')
  get('agentToggle').onclick=()=>{state.agentEnabled=!state.agentEnabled;controls();save()}
  const maxStepsInput=get<HTMLInputElement>('agentMaxSteps')
  maxStepsInput.value=String(state.agentMaxSteps)
  maxStepsInput.onchange=()=>{
    if(maxStepsInput.value&&maxStepsInput.checkValidity()){
      state.agentMaxSteps=Math.max(1,maxStepsInput.valueAsNumber)
      controls();save()
    }
    maxStepsInput.value=String(state.agentMaxSteps)
  }
  get('wfAdd').onclick=async()=>{
    const res=await openFormModal('New agent workflow','Save',[
      {key:'name',label:'Workflow name',help:settingHelp['wf:name'],placeholder:'e.g. Inspect & Fix'},
      {key:'description',label:'Description',help:settingHelp['wf:description'],placeholder:'Multi-step workflow summary'},
      {key:'maxSteps',label:'Max tool uses',help:settingHelp['wf:maxSteps'],value:String(state.agentMaxSteps)},
      {key:'tools',label:'Allowed tools (comma-separated, blank = all enabled)',help:settingHelp['wf:tools'],placeholder:'fs_list, fs_read, fs_search'},
      {key:'prompt',label:'Prompt template ({{var}} supported)',help:settingHelp['wf:prompt'],multiline:true,placeholder:'Inspect {{target}} and summarize issues.'}
    ])
    if(!res||!res.name.trim()||!res.prompt.trim())return
    ui.workflows.unshift({
      id:'',
      name:res.name.trim(),
      description:res.description.trim(),
      maxSteps:Math.max(1,Math.floor(Number(res.maxSteps))||6),
      tools:res.tools.split(',').map(s=>s.trim()).filter(Boolean),
      prompt:res.prompt.trim()
    })
    try{
      const savedWf=await invoke<{workflows:AgentWorkflow[]}>('workflows_save',{data:{workflows:ui.workflows}})
      ui.workflows=savedWf.workflows
      renderWorkflowsList()
      toast('Workflow saved',res.name.trim(),'ok')
    }catch(e){report(e)}
  }
  get<HTMLSelectElement>('toolRunSelect').onchange=e=>{
    const key=(e.target as HTMLSelectElement).value
    const spec=TOOL_CATALOG.find(t=>t.key===key)
    if(spec)get<HTMLTextAreaElement>('toolRunArgs').value=JSON.stringify(spec.sampleArgs,null,2)
    updateToolRunScope()
  }
  get('toolRunExec').onclick=()=>void runSelectedTool()
  get('toolInsertDraft').onclick=()=>{if(ui.lastToolOutput)insertIntoDraft('```json\n'+ui.lastToolOutput+'\n```\n')}
  get('mcpAdd').onclick=async()=>{
    const res=await openFormModal('Add stdio MCP server','Save',[
      {key:'name',label:'Server name',help:settingHelp['mcp:name'],placeholder:'e.g. Local Files'},
      {key:'command',label:'Command / executable',help:settingHelp['mcp:command'],placeholder:'e.g. python or npx'},
      {key:'args',label:'Arguments (one per line)',help:settingHelp['mcp:args'],multiline:true,placeholder:'server.py'}
    ])
    if(!res||!res.name.trim()||!res.command.trim())return
    const args=res.args.split(/\r?\n/).map(s=>s.trim()).filter(Boolean)
    ui.mcpConfig.servers.push({id:'',name:res.name.trim(),command:res.command.trim(),args,enabled:true})
    try{
      ui.mcpConfig=await invoke<McpConfig>('mcp_config_save',{config:ui.mcpConfig})
      renderMcpList()
      toast('MCP server saved',res.name.trim(),'ok')
      const saved=ui.mcpConfig.servers.at(-1)
      if(saved)await useServer(saved)
    }catch(e){report(e)}
  }
}
