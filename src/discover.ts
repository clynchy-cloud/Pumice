import {Channel,invoke} from './ipc'
import {get} from './state'
import {openDrawer} from './dialogs'
import {uninstall} from './settings'
import {setMini} from './desktop'

type Repo={id:string,author:string,downloads:number,likes:number,updated?:string}
type ModelFile={installed?:boolean,key:string,path:string,size:number,url:string,quant:string,fit:string,folder?:string,sha?:string,fallback?:boolean}
type Listing={gpu:number,ram:number,files:ModelFile[]}
type Progress={done:number,speed?:number,checking?:boolean}

function size(bytes:number){
  if(!bytes)return '—'
  const power=Math.min(4,Math.max(0,Math.floor(Math.log2(bytes)/10)))
  return (bytes/1024**power).toLocaleString(undefined,{maximumFractionDigits:2})+' '+['B','KiB','MiB','GiB','TiB'][power]
}
function duration(seconds:number){
  const n=Math.ceil(seconds)
  if(n>=3600)return Math.floor(n/3600)+'h '+Math.floor(n%3600/60)+'m'
  return n>=60?Math.floor(n/60)+'m '+n%60+'s':n+'s'
}
function text(tag:string,value:string){
  const node=document.createElement(tag)
  node.textContent=value
  return node
}
export function wireDiscover(){
  const panel=get('discover'),results=get('hubResults'),files=get('hubFiles'),status=get('hubStatus')
  const query=get<HTMLInputElement>('hubQuery'),form=get<HTMLFormElement>('hubForm')
  const download=get<HTMLButtonElement>('hubDownload'),cancel=get<HTMLButtonElement>('hubCancel')
  const progress=get<HTMLProgressElement>('hubProgress')
  let sort='downloads',request='',cancelled=false,lastQuery='',scroll=0
  let selected:ModelFile|undefined
  const remove=get<HTMLButtonElement>('hubRemove')
  let listing:ModelFile[]=[]
  function installed(file:ModelFile){
    const name=file.path.split('/').pop()!
    return listing.some(f=>f.installed&&f.size===file.size&&f.path.split('/').pop()===name)
  }
  function syncActions(){
    const present=!!selected&&installed(selected)
    remove.hidden=!present
    download.hidden=present
    download.disabled=!!request||!selected?.folder||present
  }
  remove.onclick=()=>{
    if(selected&&!request)void uninstall(selected.path.split('/').pop()!)
  }
  document.addEventListener('modelremoved',e=>{
    const name=(e as CustomEvent<string>).detail
    for(const f of listing)if(f.path.split('/').pop()===name)f.installed=false
    if(selected?.path.split('/').pop()===name){
      syncActions()
      status.textContent='Local file removed.'
    }
  })
  const sortButtons=get('hubSort').querySelectorAll('button')

  function lock(on:boolean){
    for(const b of panel.querySelectorAll<HTMLButtonElement>('button:not(#hubCancel,#discoverClose,#hubCopy)'))b.disabled=on
    query.disabled=on
    syncActions()
    cancel.hidden=!on
    cancel.disabled=false
  }
  function stop(){
    if(!request||cancelled)return
    cancelled=true
    cancel.disabled=true
    status.textContent='Cancelling…'
    void invoke('discover_cancel',{id:request}).catch(e=>{status.textContent=String(e)})
  }
  async function action(label:string,fn:(id:string)=>Promise<void>){
    if(request||panel.hidden)return
    request=crypto.randomUUID()
    cancelled=false
    status.textContent=label
    lock(true)
    try{await fn(request)}
    catch(e){status.textContent=String(e)}
    finally{
      request=''
      lock(false)
      get('hubButtons').hidden=false
      get('hubTransfer').hidden=true
    }
  }
  function close(){openDrawer(null);get('models').focus()}
  get('discoverOpen').onclick=async()=>{
    get('picker').hidePopover?.()
    if(document.documentElement.classList.contains('mini'))await setMini(false)
    openDrawer('discover')
    if(results.hidden)get('hubBack').focus()
    else query.focus()
  }
  get('discoverClose').onclick=close
  panel.addEventListener('dismiss',stop)
  window.addEventListener('pagehide',stop)
  cancel.onclick=stop

  function details(on:boolean){
    get('hubSearch').hidden=results.hidden=on
    get('hubHeading').hidden=files.hidden=!on
    get('hubActions').hidden=!on||!selected
    get('hubList').scrollTop=on?0:scroll
  }
  get('hubBack').onclick=()=>{
    selected=undefined
    details(false)
    status.textContent='Choose a repository to see its files.'
    query.focus()
  }
  function choose(file:ModelFile,row:HTMLButtonElement){
    selected=file
    files.querySelector('[aria-pressed=true]')?.setAttribute('aria-pressed','false')
    row.setAttribute('aria-pressed','true')
    const target=get('hubDestination')
    const name=file.path.split('/').pop()!
    get('hubSelected').textContent=file.size.toLocaleString()+' bytes · '+(file.sha?'SHA-256 check':'Size check only')
    const fallback=get('hubFallback')
    fallback.hidden=!file.folder||!file.fallback
    const kind=name.toLowerCase().endsWith('.gguf')?'GGUF':'Basalt'
    target.textContent=target.title=file.folder?file.folder.replace(/[\\/]+$/,'')+'\\'+name:
      'Set the '+kind+' models folder in Settings › Engine › Advanced paths, then restart.'
    syncActions()
    status.textContent=installed(file)?'A local file with this name and size exists.':/-\d{5}-of-\d{5}/i.test(name)?
      'One shard only. Download all shards before loading. Fit is per file.':'Closing Discover pauses the download. Choose Download again to resume.'
  }
  function inspect(repo:Repo){
    return action('Reading repository…',async id=>{
      const data=await invoke<Listing>('discover_files',{id,repo:repo.id})
      if(cancelled||panel.hidden)return
      scroll=get('hubList').scrollTop
      get('hubRepo').textContent=repo.id
      get('hubHardware').textContent='Hardware fit · '+size(data.gpu)+' VRAM + '+size(data.ram)+' RAM. File only, excluding KV cache and runtime.'
      selected=undefined
      listing=data.files
      files.replaceChildren()
      for(const f of data.files){
        const row=document.createElement('button')
        row.setAttribute('aria-pressed','false')
        const badge=text('span',f.fit)
        badge.className='fit'
        badge.dataset.fit=f.fit
        row.append(text('strong',f.quant),text('span',size(f.size)),badge,text('small',f.path))
        row.title=f.path+' · '+f.size.toLocaleString()+' bytes'
        row.onclick=()=>choose(f,row)
        files.append(row)
      }
      const first=Math.max(0,data.files.findIndex(f=>!/mmproj|projector/i.test(f.path)))
      if(data.files.length)choose(data.files[first],files.children[first] as HTMLButtonElement)
      else status.textContent='No supported files with exact sizes found.'
      details(true)
      files.children[first]?.scrollIntoView?.({block:'nearest'})
    })
  }
  form.onsubmit=e=>{
    e.preventDefault()
    const term=query.value.trim()
    if(!term){query.focus();return}
    void action('Searching Hugging Face…',async id=>{
      const repos=await invoke<Repo[]>('discover_search',{id,query:term,sort})
      if(cancelled||panel.hidden)return
      lastQuery=term
      results.replaceChildren()
      for(const repo of repos){
        const card=document.createElement('button')
        const title=repo.id.split('/').pop()!
        const stats=repo.downloads.toLocaleString()+' downloads · '+repo.likes.toLocaleString()+' likes'
        card.append(text('span',repo.author),text('strong',title),text('small',stats+(sort==='lastModified'&&repo.updated?' · '+repo.updated.slice(0,10):'')))
        card.onclick=()=>void inspect(repo)
        results.append(card)
      }
      get('hubList').scrollTop=0
      status.textContent=repos.length?'Choose a repository to see its files.':'No GGUF repositories found.'
    })
  }
  for(const b of sortButtons)b.onclick=()=>{
    if(sort===b.dataset.sort)return
    sort=b.dataset.sort!
    for(const choice of sortButtons)choice.setAttribute('aria-pressed',String(choice===b))
    if(lastQuery&&lastQuery===query.value.trim())form.requestSubmit()
  }
  get('hubCopy').onclick=async()=>{
    if(!selected)return
    try{await navigator.clipboard.writeText(selected.url);status.textContent='Download URL copied.'}
    catch{status.textContent=selected.url}
  }
  download.onclick=()=>{
    const file=selected
    if(!file?.folder)return
    void action('Connecting…',async id=>{
      get('hubButtons').hidden=true
      get('hubTransfer').hidden=false
      progress.value=0
      const rate=get('hubRate')
      rate.textContent='Checking for partial download…'
      const channel=new Channel<Progress>()
      channel.onmessage=({done,speed,checking})=>{
        if(request!==id||cancelled||panel.hidden)return
        progress.value=done/file.size
        status.textContent=checking?'Checking partial file…':done===file.size?'Finishing…':'Downloading · '+(100*progress.value).toFixed(1)+'%'
        rate.textContent=size(done)+' / '+size(file.size)+(speed?' · '+size(speed)+'/s · ETA '+duration((file.size-done)/speed):'')
      }
      const result=await invoke<{verified:boolean}>('discover_download',{id,key:file.key,channel})
      file.installed=true
      status.textContent=result.verified?'Downloaded · SHA-256 verified.':'Downloaded · Size verified.'
    })
  }
}
