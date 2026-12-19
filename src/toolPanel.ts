import {invoke} from './ipc'
import {type ToolPermissions, DEFAULT_PERMISSIONS, type McpConfig, isDestructiveTool, evaluatePermission, isLikelyMutatingMcpTool, TOOL_CATALOG, type PermissionMode, type McpToolInfo} from './tools'
import {ui, get, toolApprovalModal, state, mcpDiscovered, draft, toolsDrawer, save} from './state'
import {type AgentWorkflow} from './protocol'
import {type ToolCallSpec, parseMcpToolName, buildOpenAiTools} from './agent'
import {openWorkspaceDir} from './editor'
import {type AgentOptions, busy} from './inference'
import {button} from './view'
import {running, report} from './engine'
import {extractVars, interpolatePrompt} from './prompts'
import {openFormModal, openDrawer} from './dialogs'
import {ensureChat, submit} from './composer'
import {toast} from './notify'
import {controls} from './chat'
import {insertIntoDraft} from './library'
import {explain, explainText, settingHelp} from './help'

// --- Milestone 9a: Tools, MCP, Permissions & Approval ---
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
  let approved=false
  if(decision==='approve'){
    const scope=toolKey.startsWith('fs_')
      ?`Workspace: ${state.workspaceDir||'(none selected)'}`
      :toolKey==='python_exec'
        ?'Python runs with your user permissions. It can access your files and network.'
        :'Public web (10s timeout, 256 KiB cap)'
    approved=await confirmToolApproval({title:`Run ${toolKey}`,scope,args,destructive})
    if(!approved)throw Error('Tool execution denied by user.')
  }
  return invoke<unknown>('tool_execute',{
    tool:toolKey,
    args,
    workspaceRoot:state.workspaceDir||null,
    approved,
    runId:runId??null
  })
}

export async function executeMcpTool(serverId:string,toolName:string,args:Record<string,unknown>,runId?:string){
  const destructive=isLikelyMutatingMcpTool(toolName)
  const permKey=destructive?'mcp_write':'mcp_read'
  const decision=evaluatePermission(ui.toolPermissions,permKey,true)
  if(decision==='blocked'){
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
    if(!mcp && (call.name==='fs_write'||call.name==='fs_delete') && state.workspaceDir){
      void openWorkspaceDir(state.workspaceDir)
    }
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
  const mcpList:Array<{serverId:string,name:string,description?:string,inputSchema?:Record<string,unknown>}>=[]
  for(const [serverId,tools] of mcpDiscovered){
    for(const t of tools)mcpList.push({serverId,name:t.name,description:t.description,inputSchema:t.inputSchema})
  }
  const tools=buildOpenAiTools(ui.toolPermissions,mcpList,wf?.tools)
  if(!tools.length)return undefined
  return {
    maxSteps:wf?.maxSteps??state.agentMaxSteps,
    tools,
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
        {key:'maxSteps',label:'Max steps (1–16)',help:settingHelp['wf:maxSteps'],value:String(wf.maxSteps)},
        {key:'tools',label:'Allowed tools (comma-separated, blank = all enabled)',help:settingHelp['wf:tools'],value:wf.tools.join(', ')},
        {key:'prompt',label:'Prompt template ({{var}} supported)',help:settingHelp['wf:prompt'],value:wf.prompt,multiline:true}
      ])
      if(!res||!res.name.trim()||!res.prompt.trim())return
      wf.name=res.name.trim()
      wf.description=res.description.trim()
      wf.maxSteps=Math.max(1,Math.min(16,Number(res.maxSteps)||6))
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
    meta.textContent=`max ${wf.maxSteps} steps · ${wf.tools.length?wf.tools.join(', '):'all enabled tools'}`
    card.append(meta)
    host.append(card)
  }
}

export function renderPermissionsList(){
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
      d.textContent='Destructive'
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
    sel.value=ui.toolPermissions[spec.key]??'ask'
    sel.onchange=async()=>{
      const next:ToolPermissions={...ui.toolPermissions,[spec.key]:sel.value as PermissionMode}
      try{
        ui.toolPermissions=await invoke<ToolPermissions>('tool_permissions_save',{permissions:next})
        toast('Permission updated',`${spec.label}: ${sel.value}`,'ok')
      }catch(e){report(e);sel.value=ui.toolPermissions[spec.key]??'ask'}
    }
    top.append(sel)
    const desc=document.createElement('div')
    desc.className='perm-desc'
    desc.textContent=`${spec.category} · ${spec.desc}`
    row.append(top,desc)
    host.append(row)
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
      srv.enabled=en.checked
      try{ui.mcpConfig=await invoke<McpConfig>('mcp_config_save',{config:ui.mcpConfig})}
      catch(e){report(e)}
    }
    top.append(name,en)
    const cmd=document.createElement('div');cmd.className='mcp-cmd'
    cmd.textContent=[srv.command,...srv.args].join(' ')
    const acts=document.createElement('div');acts.className='mcp-acts'
    acts.append(
      button('Discover tools',async()=>{
        try{
          if(!await confirmToolApproval({title:'Start MCP server',scope:srv.command,args:srv.args,destructive:true}))return
          const res=await invoke<{tools?:McpToolInfo[]}>('mcp_list_tools',{serverId:srv.id,approved:true})
          const list=Array.isArray(res?.tools)?res.tools:[]
          mcpDiscovered.set(srv.id,list)
          renderMcpList()
          toast('MCP connected',`${srv.name}: ${list.length} tool(s)`,'ok')
        }catch(e){report(e)}
      }),
      button('Remove',async()=>{
        ui.mcpConfig.servers=ui.mcpConfig.servers.filter(s=>s.id!==srv.id)
        mcpDiscovered.delete(srv.id)
        try{ui.mcpConfig=await invoke<McpConfig>('mcp_config_save',{config:ui.mcpConfig});renderMcpList()}
        catch(e){report(e)}
      })
    )
    explain(acts.children[0] as HTMLElement,'mcp:discover')
    explain(acts.children[1] as HTMLElement,'mcp:remove')
    card.append(top,cmd,acts)
    const tools=mcpDiscovered.get(srv.id)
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
  const mode=ui.toolPermissions[key]??'ask'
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
    if((key==='fs_write'||key==='fs_delete') && state.workspaceDir){
      void openWorkspaceDir(state.workspaceDir)
    }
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
      state.agentMaxSteps=Math.max(1,Math.min(16,maxStepsInput.valueAsNumber))
      controls();save()
    }
    maxStepsInput.value=String(state.agentMaxSteps)
  }
  get('wfAdd').onclick=async()=>{
    const res=await openFormModal('New agent workflow','Save',[
      {key:'name',label:'Workflow name',help:settingHelp['wf:name'],placeholder:'e.g. Inspect & Fix'},
      {key:'description',label:'Description',help:settingHelp['wf:description'],placeholder:'Multi-step workflow summary'},
      {key:'maxSteps',label:'Max steps (1–16)',help:settingHelp['wf:maxSteps'],value:String(state.agentMaxSteps)},
      {key:'tools',label:'Allowed tools (comma-separated, blank = all enabled)',help:settingHelp['wf:tools'],placeholder:'fs_list, fs_read, fs_search'},
      {key:'prompt',label:'Prompt template ({{var}} supported)',help:settingHelp['wf:prompt'],multiline:true,placeholder:'Inspect {{target}} and summarize issues.'}
    ])
    if(!res||!res.name.trim()||!res.prompt.trim())return
    ui.workflows.unshift({
      id:'',
      name:res.name.trim(),
      description:res.description.trim(),
      maxSteps:Math.max(1,Math.min(16,Number(res.maxSteps)||6)),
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
    }catch(e){report(e)}
  }
}
