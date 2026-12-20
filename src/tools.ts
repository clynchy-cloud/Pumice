export type PermissionMode='allow'|'ask'|'disabled'
export type ApprovalMode='ask'|'auto'|'full'
export type ToolPermissions=Record<string,PermissionMode|ApprovalMode|boolean> & {approvalMode?:ApprovalMode}
export type McpServerConfig={
  permissions?:Partial<Record<'mcp_read'|'mcp_write',PermissionMode>>
  id:string,name:string,command:string,args:string[],env?:Record<string,string>,enabled:boolean
}
export type McpConfig={servers:McpServerConfig[]}
export type McpToolInfo={annotations?:{readOnlyHint?:boolean,destructiveHint?:boolean},name:string,description?:string,inputSchema?:Record<string,unknown>}

export type ToolSpec={
  key:string,label:string,category:string,destructive:boolean,desc:string,sampleArgs:Record<string,unknown>
}

export const TOOL_CATALOG:ToolSpec[]=[
  {key:'fs_list',label:'List files',category:'Workspace FS',destructive:false,desc:'List directory contents inside active workspace',sampleArgs:{path:''}},
  {key:'fs_read',label:'Read file',category:'Workspace FS',destructive:false,desc:'Read UTF-8 file inside active workspace',sampleArgs:{path:'README.md'}},
  {key:'fs_search',label:'Search files',category:'Workspace FS',destructive:false,desc:'Search text inside active workspace',sampleArgs:{query:'TODO',path:''}},
  {key:'fs_write',label:'Write / overwrite file',category:'Workspace FS',destructive:true,desc:'Create or overwrite workspace file (auto-snapshots)',sampleArgs:{path:'notes.txt',content:'Hello'}},
  {key:'edit_file',label:'Edit file',category:'Workspace FS',destructive:true,desc:'Replace specific text inside a workspace file (auto-snapshots)',sampleArgs:{path:'notes.txt',old_text:'Hello',new_text:'Welcome',all_occurrences:false}},
  {key:'fs_delete',label:'Delete file',category:'Workspace FS',destructive:true,desc:'Delete workspace file (snapshots before removal)',sampleArgs:{path:'notes.txt'}},
  {key:'python_exec',label:'Local Python',category:'Execution',destructive:true,desc:'Run Python with your user permissions in a temporary folder',sampleArgs:{code:'print(2 + 2)'}},
  {key:'run_command',label:'Run command',category:'Workspace',destructive:true,desc:'Execute terminal command inside active workspace',sampleArgs:{command:'git',args:['status']}},
  {key:'web_search',label:'Web search',category:'Web (opt-in)',destructive:false,desc:'Search public web via DuckDuckGo (disabled by default)',sampleArgs:{query:'Tauri v2'}},
  {key:'web_fetch',label:'Webpage extract',category:'Web (opt-in)',destructive:false,desc:'Fetch & extract readable text from public URL',sampleArgs:{url:'https://example.com'}},
  {key:'mcp_read',label:'MCP read tools',category:'MCP',destructive:false,desc:'Call read-only stdio MCP server tools',sampleArgs:{}},
  {key:'mcp_write',label:'MCP mutating tools',category:'MCP',destructive:true,desc:'Call external MCP tools that modify state',sampleArgs:{}}
]

export const DEFAULT_PERMISSIONS:ToolPermissions={
  readOnly:false,
  approvalMode:'auto',
  fs_read:'allow',
  fs_list:'allow',
  fs_search:'allow',
  fs_write:'ask',
  edit_file:'ask',
  fs_delete:'ask',
  python_exec:'ask',
  run_command:'ask',
  web_search:'disabled',
  web_fetch:'disabled',
  mcp_read:'ask',
  mcp_write:'ask'
}

export function isDestructiveTool(key:string){
  return TOOL_CATALOG.find(t=>t.key===key)?.destructive??true
}

export function isLikelyMutatingMcpTool(name:string,hints?:McpToolInfo['annotations']){
  if(hints?.destructiveHint===true||hints?.readOnlyHint===false)return true
  if(/(write|edit|delete|remove|create|update|insert|drop|exec|run|send|post|put|patch|modify|set|kill|stop|rename|move|upload|install|append|save)/i.test(name))return true
  return hints?.readOnlyHint!==true&&!/^(read|get|list|search|fetch|find|lookup|query|inspect|describe|check|count|view|show|echo|ping)/i.test(name)
}

export function evaluatePermission(
  perms:ToolPermissions,
  key:string,
  destructive=isDestructiveTool(key),
  server?:McpServerConfig
):'blocked'|'approve'|'run'{
  const mcp=key==='mcp_read'||key==='mcp_write'
  const mode=(mcp?server?.permissions?.[key]:undefined)??perms[key]??'ask'
  if(mode==='disabled'||(perms.readOnly&&isDestructiveTool(key)))return 'blocked'
  if(mode!=='allow')return 'approve'
  const policy=perms.approvalMode??'auto'
  // Full access runs every tool set to Always allow without asking, MCP and commands included.
  if(policy==='full')return 'run'
  if(destructive||isDestructiveTool(key)||mcp||policy==='ask'||(policy==='auto'&&(key==='web_search'||key==='web_fetch')))return 'approve'
  return 'run'
}

export function mcpBlocked(perms:ToolPermissions,tool:McpToolInfo,server?:McpServerConfig){
  if(server?.enabled===false||(perms.readOnly&&tool.annotations?.readOnlyHint!==true))return true
  const key=isLikelyMutatingMcpTool(tool.name,tool.annotations)?'mcp_write':'mcp_read'
  return evaluatePermission(perms,key,true,server)==='blocked'
}
