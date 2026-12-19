export const coldThreshold=16_000
type Prefix={id:string,engine:string,model:string,hash:number}
type Snapshot=Prefix & {at:number,rate?:number}
type View=Prefix & {tokens:number,streaming:boolean}

// Local change detector only. Do not retain the prompt itself.
export function prefixHash(parts:string[]){
  let hash=2166136261
  for(const part of parts){
    hash=Math.imul(hash^part.length,16777619)
    for(let i=0;i<part.length;i++)hash=Math.imul(hash^part.charCodeAt(i),16777619)
  }
  return hash>>>0
}

function positive(n:unknown):n is number{
  return typeof n==='number'&&Number.isFinite(n)&&n>0
}

export function prefillRate(t?:{prompt_per_second?:number,prompt_n?:number,prompt_ms?:number}){
  if(positive(t?.prompt_per_second))return t.prompt_per_second
  if(positive(t?.prompt_n)&&positive(t.prompt_ms))return t.prompt_n*1000/t.prompt_ms
}

export function prefillLabel(tokens:number,rate?:number){
  const count='~'+Math.round(tokens/1000)+'K tokens'
  return count+(positive(rate)?' · est. ~'+Math.max(1,Math.round(tokens/rate))+'s prefill':'')
}

export class KvCache{
  private chats=new Map<string,Snapshot>()
  private dismissed=new Map<string,string>()
  private last?:Snapshot
  private revision=0

  invalidate(){
    if(!this.last)return
    this.last=undefined
    this.revision++
  }

  record(prefix:Prefix,rate?:number,at=Date.now()){
    const previous=this.last
    const measured=positive(rate)?rate:previous?.model===prefix.model?previous.rate:undefined
    this.last={id:prefix.id,engine:prefix.engine,model:prefix.model,hash:prefix.hash,at,rate:measured}
    this.chats.set(prefix.id,this.last)
    this.revision++
  }

  notice(view:View){
    if(view.streaming||!Number.isFinite(view.tokens)||view.tokens<coldThreshold)return
    const prior=this.chats.get(view.id)
    if(prior&&prior===this.last&&prior.engine===view.engine&&prior.hash===view.hash&&prior.model===view.model)return
    const key=JSON.stringify([this.revision,view.engine,view.model,view.hash])
    if(this.dismissed.get(view.id)===key)return
    const source=this.last?.model===view.model?this.last:prior?.model===view.model?prior:undefined
    return {label:prefillLabel(view.tokens,source?.rate),dismiss:()=>this.dismissed.set(view.id,key)}
  }
}

export const kvCache=new KvCache()
