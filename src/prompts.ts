import type {PromptTemplate} from './protocol'

export type PromptVar={name:string,defaultValue:string}

export const defaultPrompts:PromptTemplate[]=[
  {
    id:'starter-review',
    name:'Code review',
    category:'Engineering',
    body:'Review this {{language:TypeScript}} code for bugs, edge cases, performance, and security:\n\n```{{language:TypeScript}}\n{{code}}\n```'
  },
  {
    id:'starter-refactor',
    name:'Targeted refactor',
    category:'Engineering',
    body:'Refactor the following {{language:TypeScript}} code to {{goal:improve readability and reduce duplication}} without changing behavior:\n\n```{{language:TypeScript}}\n{{code}}\n```'
  },
  {
    id:'starter-explain',
    name:'Explain clearly',
    category:'General',
    body:'Explain {{topic}} concisely for a {{audience:senior developer}} audience. Include one concrete example.'
  }
]

const VAR_RE=/\{\{\s*([a-zA-Z0-9_.-]+)(?:\s*:\s*([^}]+?))?\s*\}\}/g

export function extractVars(body:string):PromptVar[]{
  const seen=new Map<string,string>()
  for(const match of body.matchAll(VAR_RE)){
    const name=match[1]
    const def=(match[2]??'').trim()
    if(!seen.has(name) || (!seen.get(name) && def))seen.set(name,def)
  }
  return Array.from(seen,([name,defaultValue])=>({name,defaultValue}))
}

export function interpolatePrompt(body:string,values:Record<string,string>){
  return body.replace(VAR_RE,(_,name:string,def?:string)=>{
    const raw=values[name]
    if(raw!==undefined && raw!=='')return raw
    return (def??'').trim()
  })
}
