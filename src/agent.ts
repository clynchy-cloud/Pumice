export type ToolCallSpec={id:string,name:string,args:Record<string,unknown>,rawArgs:string}

export type BuiltInToolSchema={
  name:string
  description:string
  parameters:Record<string,unknown>
}

export const BUILTIN_SCHEMAS:BuiltInToolSchema[]=[
  {name:'fs_list',description:'List files and folders inside the active workspace directory.',parameters:{type:'object',properties:{path:{type:'string',description:'Relative directory path (empty for root)'}}}},
  {name:'fs_read',description:'Read a UTF-8 file inside the active workspace directory.',parameters:{type:'object',properties:{path:{type:'string'}},required:['path']}},
  {name:'fs_search',description:'Search text across files in the active workspace directory.',parameters:{type:'object',properties:{query:{type:'string'},path:{type:'string'}},required:['query']}},
  {name:'fs_write',description:'Create or overwrite a file in the active workspace (destructive, auto-snapshots).',parameters:{type:'object',properties:{path:{type:'string'},content:{type:'string'}},required:['path','content']}},
  {name:'fs_delete',description:'Delete a file in the active workspace (destructive).',parameters:{type:'object',properties:{path:{type:'string'}},required:['path']}},
  {name:'python_exec',description:'Run Python code with local user permissions in a temporary folder (destructive, requires approval).',parameters:{type:'object',properties:{code:{type:'string'}},required:['code']}},
  {name:'web_search',description:'Search the public web via DuckDuckGo.',parameters:{type:'object',properties:{query:{type:'string'}},required:['query']}},
  {name:'web_fetch',description:'Fetch and extract readable text from a public HTTP/HTTPS URL.',parameters:{type:'object',properties:{url:{type:'string'}},required:['url']}}
]

export function encodeMcpToolName(serverId:string,toolName:string){
  return `mcp__${serverId}__${toolName}`
}

export function parseMcpToolName(fullName:string):{serverId:string,toolName:string}|null{
  if(!fullName.startsWith('mcp__'))return null
  const rest=fullName.slice(5)
  const sep=rest.indexOf('__')
  if(sep<=0)return null
  return {serverId:rest.slice(0,sep),toolName:rest.slice(sep+2)}
}

export function buildOpenAiTools(
  perms:Record<string,string>,
  mcpTools:Array<{serverId:string,name:string,description?:string,inputSchema?:Record<string,unknown>}>,
  allowedFilter?:string[]
){
  const allowSet=allowedFilter?.length?new Set(allowedFilter):null
  const out:Record<string,unknown>[]=[]
  for(const spec of BUILTIN_SCHEMAS){
    if((perms[spec.name]??'ask')==='disabled')continue
    if(allowSet && !allowSet.has(spec.name))continue
    out.push({type:'function',function:spec})
  }
  const mcpDisabled=(perms.mcp_read??'ask')==='disabled'&&(perms.mcp_write??'ask')==='disabled'
  if(!mcpDisabled){
    for(const t of mcpTools){
      const encoded=encodeMcpToolName(t.serverId,t.name)
      if(allowSet && !allowSet.has(encoded) && !allowSet.has(t.name))continue
      out.push({
        type:'function',
        function:{
          name:encoded,
          description:t.description||`MCP tool ${t.name} on ${t.serverId}`,
          parameters:t.inputSchema||{type:'object',properties:{}}
        }
      })
    }
  }
  return out
}

export class ToolCallAccumulator {
  private slots=new Map<number,{id:string,name:string,args:string}>()
  feed(deltas:Array<{index?:number,id?:string,function?:{name?:string,arguments?:string}}>){
    for(const d of deltas){
      const idx=d.index??0
      const cur=this.slots.get(idx)??{id:`call_${idx+1}`,name:'',args:''}
      if(d.id)cur.id=d.id
      if(d.function?.name)cur.name+=d.function.name
      if(d.function?.arguments)cur.args+=d.function.arguments
      this.slots.set(idx,cur)
    }
  }
  finish():ToolCallSpec[]{
    const out:ToolCallSpec[]=[]
    for(const [,v] of Array.from(this.slots.entries()).sort((a,b)=>a[0]-b[0])){
      if(!v.name.trim())continue
      let parsed:Record<string,unknown>={}
      try{
        const raw=JSON.parse(v.args||'{}')
        if(raw && typeof raw==='object' && !Array.isArray(raw))parsed=raw
      }catch{}
      out.push({id:v.id,name:v.name.trim(),args:parsed,rawArgs:v.args||'{}'})
    }
    return out
  }
}

export function extractFallbackToolCalls(text:string):ToolCallSpec[]{
  const out:ToolCallSpec[]=[]
  const re=/(?:```|~~~)tool\s*\n([\s\S]*?)\n(?:```|~~~)/gi
  let idx=0
  for(const m of text.matchAll(re)){
    try{
      const parsed=JSON.parse(m[1].trim())
      const name=String(parsed.tool||parsed.name||'').trim()
      if(!name)continue
      const args=(parsed.args||parsed.arguments||{}) as Record<string,unknown>
      out.push({id:`fallback_${++idx}`,name,args,rawArgs:JSON.stringify(args)})
    }catch{}
  }
  return out
}

export class AgentController {
  paused=false
  cancelled=false
  private waiters:Array<()=>void>=[]
  private onChange?:()=>void

  constructor(onChange?:()=>void){this.onChange=onChange}

  pause(){
    if(this.cancelled||this.paused)return
    this.paused=true
    this.onChange?.()
  }

  resume(){
    if(!this.paused)return
    this.paused=false
    const list=this.waiters.splice(0)
    list.forEach(fn=>fn())
    this.onChange?.()
  }

  cancel(){
    this.cancelled=true
    this.paused=false
    const list=this.waiters.splice(0)
    list.forEach(fn=>fn())
    this.onChange?.()
  }

  async waitIfPaused(){
    while(this.paused && !this.cancelled){
      await new Promise<void>(resolve=>{this.waiters.push(resolve)})
    }
    return !this.cancelled
  }
}
