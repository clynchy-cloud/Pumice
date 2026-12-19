import {invoke} from './ipc'
import {openDrawer} from './dialogs'
import {showTab} from './preferences'
import {get} from './state'
import {explain} from './help'
import {welcomeIfNew} from './engines'

type Connection={kind:string,url:string,first?:boolean,backup?:string,gguf?:string,context?:number|null}
const defaults:Record<string,string>={studio:'http://127.0.0.1:1234',ollama:'http://127.0.0.1:11434'}
export async function wireConnection(){
  const folderStatus=get('folderStatus')
  const folderButton=get<HTMLButtonElement>('saveFolder')
  const form=get<HTMLFormElement>('connectionForm')
  const feedback=get('connectionFeedback')
  const field=(name:string)=>form.elements.namedItem(name) as HTMLInputElement
  const info=await invoke<Connection>('connection_info')
  if(!info)return
  let saved:Connection={...info}
  for(const [name,title,folder] of [
    ['basalt','Basalt binary',false],['models','Basalt models',true],
    ['strata','Strata launcher',false],['strataData','Strata data',true],
    ['profiles','Strata profiles',true],['llamaBinary','llama-server',false],
    ['gguf','GGUF models',true],['backup','Backup folder',true]
  ] as const){
    const label=document.createElement('label')
    const input=document.createElement('input')
    input.name=name
    input.oninput=()=>{input.title=input.value}
    input.placeholder=name==='backup'?'Default · data/backups':name==='gguf'?'Default · data/models/gguf':'Optional'
    const pick=document.createElement('button')
    pick.type='button'
    pick.textContent='Browse'
    pick.onclick=async e=>{
      e.preventDefault()
      try{const path=await invoke<string|null>('pick_path',{folder});if(path)input.title=input.value=path}
      catch(err){const status=name==='backup'?folderStatus:feedback;status.textContent=String(err)}
    }
    const row=document.createElement('span')
    row.append(input,pick)
    label.append(title,row)
    explain(input,'path:'+name)
    get(name==='backup'?'backupPath':'localPaths').append(label)
  }
  // Paths chosen elsewhere are already saved, so the next save here must not undo them.
  document.addEventListener('pathchange',e=>{
    const paths=(e as CustomEvent<Record<string,string|null>>).detail
    saved={...saved,...paths}
    for(const [key,path] of Object.entries(paths))field(key).title=field(key).value=path??''
  })
  document.addEventListener('localbackend',()=>{
    saved={...saved,kind:'managed'}
    resetKey()
    field('kind').value='managed'
    show()
  })
  const backup=get('backupPath').querySelector('input')!
  backup.title=backup.value=info.backup??''
  folderButton.disabled=false
  for(const [key,value] of Object.entries(info)){
    if(field(key)&&value!=null)field(key).title=field(key).value=String(value)
  }
  const secret=get<HTMLInputElement>('serverSecret')
  const clear=get<HTMLInputElement>('clearSecret')
  function resetKey(){secret.value='';clear.checked=false}
  const show=()=>{
    const local=field('kind').value==='managed'
    get('endpointFields').hidden=local
    field('context').disabled=local
    get('managedFields').hidden=!local
    get<HTMLDetailsElement>('backendMenu').open=false
    field('url').title=field('url').value
    field('kind').dispatchEvent(new Event('sync'))
  }
  field('kind').onchange=()=>{
    resetKey()
    field('url').value=defaults[field('kind').value]??'http://127.0.0.1:8080'
    show()
  }
  field('url').oninput=()=>{resetKey();field('url').title=field('url').value}
  show()
  const detect=get<HTMLButtonElement>('detectServers')
  detect.onclick=async()=>{
    detect.disabled=true
    const box=get('detected')
    box.textContent='Checking local servers…'
    try{
      const found=await invoke<Connection[]>('probe')
      box.textContent=found.length?'Detected nearby':'No local servers detected'
      for(const server of found){
        const pick=document.createElement('button')
        pick.type='button'
        pick.textContent=server.kind+' · '+server.url
        explain(pick,'detectedServer')
        pick.onclick=()=>{resetKey();field('kind').value=server.kind;field('url').value=server.url;show()}
        box.append(pick)
      }
    }catch{box.textContent='Local detection unavailable'}
    finally{detect.disabled=false}
  }

  // Each save starts with the last accepted configuration, never another tab's draft.
  const submit=form.querySelector<HTMLButtonElement>('button[type=submit]')!
  async function persist(folderOnly:boolean){
    const status=folderOnly?folderStatus:feedback
    folderButton.disabled=submit.disabled=true
    const config=folderOnly?{...saved,backup:backup.value.trim()}:{
      ...saved,...Object.fromEntries(new FormData(form)),context:Number(field('context').value)||null
    }
    const credentials=!folderOnly&&config.kind!=='managed'
    try{
      if(folderOnly)await invoke('configure_backup',{folder:config.backup})
      else await invoke('configure',{secret:credentials?secret.value:'',clear:credentials&&clear.checked,config})
      saved=config
      if(!folderOnly)resetKey()
      status.textContent='Saved. Reopen Pumice to apply changes.'
    }catch(err){status.textContent=String(err)}
    finally{folderButton.disabled=submit.disabled=false}
  }
  folderButton.onclick=()=>void persist(true)
  form.onsubmit=e=>{e.preventDefault();void persist(false)}
  const welcomed=info.kind==='managed'&&await welcomeIfNew(()=>invoke<Connection[]>('probe')).catch(()=>false)
  if(info.first&&!welcomed){
    showTab('tabEngine',false)
    openDrawer('preferences')
    detect.click()
  }
}
