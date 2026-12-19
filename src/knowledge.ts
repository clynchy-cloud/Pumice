import type {Chat,Citation,KnowledgeProject,MemoryItem} from './protocol'

export const MAX_RAG_TOKENS=4096
const MAX_RAG_CHARS=Math.floor(MAX_RAG_TOKENS*3.5)

export function selectChatMemories(memories:MemoryItem[],chat?:Chat):MemoryItem[]{
  const mode=chat?.memoryMode??'all'
  if(mode==='none')return []
  if(mode==='custom'){
    const allowed=new Set(chat?.memoryIds??[])
    return memories.filter(m=>allowed.has(m.id) && m.content.trim())
  }
  return memories.filter(m=>m.enabled && m.content.trim())
}

// Static prefix only (memories + project instructions) so system prompt stays byte-identical for KV cache reuse.
export function buildStaticKnowledgeSystem(opts:{
  memories:MemoryItem[]
  project?:KnowledgeProject
}){
  const parts:string[]=[]
  if(opts.memories.length){
    parts.push(
      '[User Memory]\n'+
      opts.memories.map(m=>`- ${m.title?m.title+': ':''}${m.content.trim()}`).join('\n')
    )
  }
  if(opts.project?.instructions?.trim()){
    parts.push(`[Project Instructions: ${opts.project.name}]\n${opts.project.instructions.trim()}`)
  }
  return parts.join('\n\n')
}

// Per-turn retrieved RAG chunks appended to the current user message (never mutating system prompt) and capped at 4,096 tokens.
export function buildRagUserContext(citations:Citation[],maxTokens=MAX_RAG_TOKENS){
  if(!citations.length)return ''
  const maxChars=Math.min(MAX_RAG_CHARS,Math.floor(maxTokens*3.5))
  const header='[Retrieved Local Knowledge — cite inline as [1], [2], etc.]\n'
  let out=header
  const included:Citation[]=[]
  for(const c of citations){
    const entry=`\n[${c.index}] ${c.docName} (${c.location})\n${c.snippet}\n`
    if(out.length+entry.length>maxChars){
      const room=maxChars-out.length-40
      if(room>120 && !included.length){
        out+=`\n[${c.index}] ${c.docName} (${c.location})\n${c.snippet.slice(0,room)}…\n`
        included.push(c)
      }
      break
    }
    out+=entry
    included.push(c)
  }
  return included.length?out.trim():''
}

export function formatBytes(bytes=0){
  if(bytes<1024)return bytes+' B'
  if(bytes<1024*1024)return (bytes/1024).toFixed(1)+' KB'
  return (bytes/(1024*1024)).toFixed(2)+' MB'
}
