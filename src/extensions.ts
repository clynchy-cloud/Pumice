import type {Chat,InstalledExtension,PromptTemplate} from './protocol'

// Skills that name a tool only make sense when tools are on.
const NEEDS_TOOLS=/\b(fs_\w+|edit_file|run_command|python_exec|web_fetch|web_search|mcp_\w+)\b/

export function activeSkillInstructions(extensions:InstalledExtension[],chat?:Chat,tools=true){
  const enabled=extensions.filter(e=>e.enabled && e.instructions?.trim() && (tools||!NEEDS_TOOLS.test(e.instructions)))
  const filtered=chat?.skillIds?.length
    ?enabled.filter(e=>chat.skillIds!.includes(e.id))
    :enabled
  if(!filtered.length)return ''
  return filtered
    .map(ext=>`[Active ${ext.kind}: ${ext.name}]\n${ext.instructions!.trim()}`)
    .join('\n\n')
}

export function extensionPrompts(extensions:InstalledExtension[]):PromptTemplate[]{
  const out:PromptTemplate[]=[]
  for(const ext of extensions){
    if(!ext.enabled || !ext.prompts?.length)continue
    ext.prompts.forEach((p,idx)=>{
      if(!p.name||!p.body)return
      out.push({
        id:`ext:${ext.id}:${idx}`,
        name:p.name,
        body:p.body,
        category:p.category||ext.name,
        fromPlugin:ext.name
      })
    })
  }
  return out
}

export function parseSkillMarkdown(filename:string,content:string):Omit<InstalledExtension,'id'|'enabled'>{
  let name=filename.replace(/\.(md|markdown|txt)$/i,'')
  let description=''
  let body=content.trim()
  const fm=body.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n?([\s\S]*)$/)
  if(fm){
    for(const line of fm[1].split(/\r?\n/)){
      const m=line.match(/^([a-zA-Z0-9_-]+)\s*:\s*(.+)$/)
      if(!m)continue
      const key=m[1].toLowerCase()
      const val=m[2].trim().replace(/^["']|["']$/g,'')
      if(key==='name'&&val)name=val
      else if(key==='description'&&val)description=val
    }
    body=fm[2].trim()
  }
  return {kind:'skill',name,description,instructions:body,sourceFile:filename}
}
