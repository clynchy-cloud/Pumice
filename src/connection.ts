import {invoke} from './ipc'
import {get} from './state'

type Connection={kind:string,url:string,first?:boolean}
const defaults:Record<string,string>={studio:'http://127.0.0.1:1234',ollama:'http://127.0.0.1:11434'}
export async function wireConnection(){
  const modal=get<HTMLDialogElement>('connection')
  const form=get<HTMLFormElement>('connectionForm')
  const feedback=get('connectionFeedback')
  const field=(name:string)=>form.elements.namedItem(name) as HTMLInputElement
  const info=await invoke<Connection>('connection_info')
  if(!info)return
  for(const [name,title,folder] of [
    ['basalt','Basalt binary',false],['models','Basalt models',true],
    ['strata','Strata launcher',false],['strataData','Strata data',true],
    ['profiles','Strata profiles',true],['llamaBinary','llama-server',false],
    ['gguf','GGUF models',true],['backup','Backup folder',true]
  ] as const){
    const label=document.createElement('label')
    const input=document.createElement('input')
    input.name=name
    input.placeholder=name==='backup'?'Default · data/backups':'Optional'
    const pick=document.createElement('button')
    pick.type='button'
    pick.textContent='Browse'
    pick.onclick=async e=>{
      e.preventDefault()
      try{const path=await invoke<string|null>('pick_path',{folder});if(path)input.value=path}
      catch(err){feedback.textContent=String(err)}
    }
    label.append(title,input,pick)
    get(name==='backup'?'backupPath':'localPaths').append(label)
  }
  for(const [key,value] of Object.entries(info)){
    if(field(key)&&value!=null)field(key).value=String(value)
  }
  const show=()=>{
    const local=field('kind').value==='managed'
    get('endpointFields').hidden=local
    get('localPaths').hidden=!local
  }
  field('kind').onchange=()=>{
    get<HTMLInputElement>('serverSecret').value=''
    field('url').value=defaults[field('kind').value]??'http://127.0.0.1:8080'
    show()
  }
  show()
  const open=async()=>{
    modal.showModal()
    const box=get('detected')
    box.textContent='Checking local servers…'
    try{
      const found=await invoke<Connection[]>('probe')
      box.textContent=found.length?'Detected nearby':'No local servers detected'
      for(const server of found){
        const pick=document.createElement('button')
        pick.type='button'
        pick.textContent=server.kind+' · '+server.url
        pick.onclick=()=>{field('kind').value=server.kind;field('url').value=server.url;show()}
        box.append(pick)
      }
    }catch{box.textContent='Local detection unavailable'}
  }
  get('connectionOpen').onclick=open
  modal.onclose=()=>{get<HTMLInputElement>('serverSecret').value=''}
  field('url').oninput=modal.onclose
  get('connectionLater').onclick=()=>modal.close()
  form.onsubmit=async e=>{
    e.preventDefault()
    const config=Object.fromEntries(new FormData(form))
    try{
      const secret=get<HTMLInputElement>('serverSecret')
      const clear=get<HTMLInputElement>('clearSecret')
      await invoke('configure',{secret:secret.value,clear:clear.checked,config:{...config,context:Number(config.context)||null}})
      secret.value='';clear.checked=false
      feedback.textContent='Saved. Reopen Pumice to apply changes.'
    }catch(err){feedback.textContent=String(err)}
  }
  if(info.first)await open()
}
