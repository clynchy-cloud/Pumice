import {busy,cancel,generate,quickBusy} from './inference'
import {running} from './engine'
import {kvCache} from './kvCache'
import {modelLabel,type Chat,type Turn} from './protocol'
import {sampling} from './settings'
import {state,ui} from './state'

// Only text and display state cross this channel. The main window owns inference.
export function wireQuickChat(){
  const name=(window as Window & {__pumiceQuick?:string}).__pumiceQuick
  if(!name)return
  const port=new BroadcastChannel(name)
  const fresh=():Chat=>({id:crypto.randomUUID(),draft:'',files:[],turns:[],temp:true,system:state.system})
  let chat=fresh()
  const send=(data:object)=>port.postMessage(data)
  const status=()=>{
    const engine=running()
    send({model:engine?modelLabel(engine.model):'',active:quickBusy(),busy:busy()})
  }
  const sync=()=>{
    send({history:chat.turns.map(({role,text,notice})=>({role,text,notice})),draft:chat.draft})
    status()
  }
  document.addEventListener('enginechange',status)
  port.onmessage=async({data})=>{
    if(data?.action==='ready'){sync();return}
    if(data?.action==='stop'){if(quickBusy())cancel();return}
    if(data?.action==='clear'&&!quickBusy()){chat=fresh();sync();return}
    if(data?.action==='draft'&&typeof data.text==='string'){chat.draft=data.text;return}
    if(data?.action!=='send'||typeof data.text!=='string'||!data.text.trim())return
    if(!running()||busy()||ui.attaching||ui.failed){
      status()
      send({error:busy()?'Wait for the current reply to finish.':'Load a model in Pumice first.'})
      return
    }
    const text=data.text.trim()
    chat.turns.push({role:'user',text})
    chat.draft=''
    send({accepted:text})
    let reply:Turn|undefined
    let last=0
    kvCache.invalidate()
    await generate(chat,state.effort,sampling(),state.maxOutput,{
      quick:true,
      begin(turn){reply=turn;chat.turns.push(turn)},
      paint(){},
      progress(){
        if(!reply||performance.now()-last<50)return
        last=performance.now()
        send({reply:reply.text,thinking:!!reply.thought&&!reply.text})
      },
      finish({turn}){
        if(!reply)chat.turns.pop()
        if(!turn.text&&reply)chat.turns.splice(-2)
        send({reply:turn.text,notice:turn.notice||(!turn.text?'No answer returned.':''),finished:true})
      }
    })
  }
}
