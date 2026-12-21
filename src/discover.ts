import {Channel,invoke,speedInputs} from './ipc'
import {get} from './state'
import {catalog,uninstall} from './modelPicker'
import {setMini} from './desktop'
import {offerLlama} from './engines'
import {report} from './engine'
import {toast} from './notify'
import {settingHelp} from './help'
import {activeShare,badge,estimate,fits,quantHelp,recommendedHelp,size,speedBadges,speeds,type Fit,type Machine,type Speed} from './quant'

type Repo={id:string,author:string,downloads:number,likes:number,updated?:string,run?:Speed,size?:number,weights?:number,moe?:boolean,memory?:boolean}
let pc:Machine|null=null
type Variant={
  key:string,path:string,quant:string,size:number,shards:string[],urls:string[],expected:number,
  complete:boolean,auxiliary:boolean,fit:Fit,recommended:boolean,
  done:number,installed:boolean,folder?:string
}
type Listing={gpu:number,ram:number,files:Variant[]}
type Progress={done:number,shard?:number,speed?:number,checking?:boolean}
type Transfer={id:string,cancelled:boolean}

function duration(seconds:number){
  const n=Math.ceil(seconds)
  if(n>=3600)return Math.floor(n/3600)+'h '+Math.floor(n%3600/60)+'m'
  return n>=60?Math.floor(n/60)+'m '+n%60+'s':n+'s'
}
// "6.4 / 24.8 GiB", with both numbers in the unit of the total.
function progressOf(done:number,total:number){
  const [value,unit]=size(total).split(' ')
  const power=['B','KiB','MiB','GiB','TiB'].indexOf(unit)
  return (done/1024**power).toFixed(power?1:0)+' / '+value+' '+unit
}
const rate=(bytes:number)=>bytes>=1e6?Math.round(bytes/1e6)+' MB/s':Math.round(bytes/1e3)+' KB/s'
const compact=new Intl.NumberFormat('en-US',{notation:'compact',maximumFractionDigits:1})
const titled=(file:Variant)=>file.quant==='Other'?file.shards[0]:file.quant
function text(tag:string,value:string){
  const node=document.createElement(tag)
  node.textContent=value
  return node
}

export function wireDiscover(){
  const panel=get<HTMLDialogElement>('discover'),results=get('hubResults'),files=get('hubFiles'),status=get('hubStatus')
  const query=get<HTMLInputElement>('hubQuery'),fitsOnly=get<HTMLInputElement>('hubFits')
  const download=get<HTMLButtonElement>('hubDownload'),cancel=get<HTMLButtonElement>('hubCancel')
  const remove=get<HTMLButtonElement>('hubRemove'),folder=get<HTMLButtonElement>('hubChoose')
  const progress=get<HTMLProgressElement>('hubProgress')
  let sort='downloads',category='all',typing=0
  let repo:Repo|undefined,listing:Variant[]=[],selected:Variant|undefined
  let transfer:Transfer|undefined
  // Only the newest lookup of each kind may change the page. Starting one cancels the one before.
  const latest={list:'',files:''}
  function begin(kind:keyof typeof latest){
    if(latest[kind])void invoke('discover_cancel',{id:latest[kind]}).catch(()=>{})
    return latest[kind]=crypto.randomUUID()
  }

  // --- Repositories
  async function find(){
    clearTimeout(typing)
    const id=begin('list')
    results.setAttribute('aria-busy','true')
    results.replaceChildren(text('p','Searching Hugging Face…'))
    try{
      const [repos,machine]=await Promise.all([invoke<Repo[]>('discover_search',{id,query:query.value.trim(),sort,category}),speedInputs()])
      pc=machine
      if(id!==latest.list)return
      results.replaceChildren(...repos.map(row))
      if(!repos.length)results.append(text('p','No models found. Try a shorter name or another filter.'))
    }catch(e){
      if(id===latest.list)results.replaceChildren(text('p',String(e)))
    }finally{
      if(id===latest.list){
        latest.list=''
        results.removeAttribute('aria-busy')
        results.scrollTop=0
      }
    }
  }
  function row(item:Repo){
    const card=document.createElement('button'),pills=document.createElement('span')
    const likes=compact.format(item.likes)+' likes',updated=item.updated?'Updated '+item.updated.slice(0,10):''
    pills.className='pills'
    if(item.run){
      // About 4.8 bits per weight, the usual Q4_K_M download.
      const guess=pc&&item.weights?speedBadges(estimate(item.weights*.6,activeShare(item.id,!!item.moe),pc)):[]
      const [label,kind,help]=speeds[item.run]
      if(guess.length&&item.run!=='unknown')pills.append(...guess)
      else pills.append(badge(label,kind,help))
      if(item.size)pills.append(badge('≈ '+size(item.size),'size','About how much there is to download at 4 bits per weight. Other versions are smaller or larger.'))
    }
    if(item.moe)pills.append(badge('MoE','kind',settingHelp.hubMoe))
    if(item.memory)pills.append(badge('N-gram','kind',settingHelp.hubMemory))
    // Every result is a GGUF, so the name does not need to say so.
    card.append(text('strong',item.id.split('/').pop()!.replace(/[-_.]GGUF$/i,'')))
    if(pills.childElementCount)card.append(pills)
    card.append(text('small',[item.author,compact.format(item.downloads)+' downloads',sort==='lastModified'&&updated||likes].join(' · ')))
    card.dataset.tooltip=[item.id,likes,updated].filter(Boolean).join(' · ')
    card.setAttribute('aria-description',item.run?speeds[item.run][2]:card.dataset.tooltip)
    card.dataset.repo=item.id
    card.setAttribute('aria-pressed',String(item.id===repo?.id))
    card.onclick=()=>{
      for(const other of results.querySelectorAll('[data-repo]'))other.setAttribute('aria-pressed',String(other===card))
      void inspect(item)
    }
    return card
  }
  get<HTMLFormElement>('hubForm').onsubmit=e=>{e.preventDefault();void find()}
  query.oninput=()=>{
    clearTimeout(typing)
    typing=window.setTimeout(()=>void find(),350)
  }
  function choices(id:string,pick:(value:string)=>void){
    const buttons=[...get(id).querySelectorAll('button')]
    for(const b of buttons)b.onclick=()=>{
      pick(b.value)
      for(const other of buttons)other.setAttribute('aria-pressed',String(other===b))
      void find()
    }
  }
  choices('hubSort',value=>{sort=value})
  choices('hubChips',value=>{category=value})

  // --- Files in one repository
  async function inspect(item:Repo,keep=''){
    const id=begin('files')
    repo=item
    listing=[]
    selected=undefined
    get('hubEmpty').hidden=true
    get('hubDetails').hidden=false
    get('hubRepo').textContent=item.id.split('/').pop()!
    get('hubAuthor').textContent='by '+item.author
    get('hubHardware').textContent=''
    get('hubAux').hidden=true
    files.replaceChildren(text('p','Reading files…'))
    status.textContent=''
    sync()
    try{
      const data=await invoke<Listing>('discover_files',{id,repo:item.id})
      if(id!==latest.files)return
      listing=data.files
      pc??=await speedInputs()
      get('hubHardware').textContent=(data.gpu?size(data.gpu)+' VRAM':'VRAM unknown')+' · '+size(data.ram)+' RAM'
      selected=listing.find(f=>f.key===keep)??listing.find(f=>f.recommended)??listing.find(f=>!f.auxiliary&&f.complete)
      render()
    }catch(e){
      if(id===latest.files)files.replaceChildren(text('p',String(e)))
    }finally{
      if(id===latest.files)latest.files=''
    }
  }
  function card(file:Variant){
    const button=document.createElement('button'),pills=document.createElement('span')
    button.dataset.key=file.key
    button.setAttribute('aria-pressed',String(file===selected))
    pills.className='pills'
    if(file.recommended)pills.append(badge('Recommended','recommended',recommendedHelp))
    if(file.installed)pills.append(badge('Already downloaded','ok','Every file of this model is already in your models folder.'))
    if(!file.complete)pills.append(badge('Incomplete','danger',`This repository has ${file.shards.length} of the ${file.expected} files this model needs, so it cannot run.`))
    else if(!file.auxiliary){
      const e=pc&&repo?estimate(file.size,activeShare(repo.id,!!repo.moe),pc):null
      if(e?.tps)pills.append(...speedBadges({...e,offload:false}))
      pills.append(badge(fits[file.fit][0],file.fit,fits[file.fit][1]))
    }
    const total=text('span',size(file.size))
    total.className='hubSize'
    button.append(text('strong',titled(file)),total)
    if(file.expected>1)button.append(badge(file.expected+' shards','shards','This model is split into several files. Pumice downloads all of them together.'))
    button.append(pills,text('small',file.path))
    button.dataset.tooltip=file.auxiliary?'A helper file. It cannot chat by itself.':quantHelp(file.quant)
    button.setAttribute('aria-description',button.dataset.tooltip)
    button.onclick=()=>{
      selected=file
      for(const other of get('hubList').querySelectorAll('[data-key]'))other.setAttribute('aria-pressed',String(other===button))
      status.textContent=''
      sync()
    }
    return button
  }
  function render(){
    const models=listing.filter(f=>!f.auxiliary),helpers=listing.filter(f=>f.auxiliary)
    const shown=fitsOnly.checked?models.filter(f=>f.complete&&f.fit==='gpu'):models
    if(selected&&!selected.auxiliary&&!shown.includes(selected))selected=undefined
    selected??=shown.find(f=>f.recommended)??shown.find(f=>f.complete)
    files.replaceChildren(...shown.map(card))
    if(!shown.length)files.append(text('p',!models.length?'This repository has no model files that Pumice can download.'
      :'Nothing here fits entirely on your GPU. Turn off “Fits my GPU” to see every file.'))
    get('hubAux').hidden=!helpers.length
    get('hubAuxCount').textContent=String(helpers.length)
    get('hubAuxFiles').replaceChildren(...helpers.map(card))
    sync()
  }
  fitsOnly.onchange=render

  // --- Destination and download
  function sync(){
    const file=selected
    get('hubActions').hidden=!file&&!transfer
    get('hubTransfer').hidden=!transfer
    get('hubChoice').hidden=!file||!!transfer
    if(!file)return
    const gguf=file.path.toLowerCase().endsWith('.gguf')
    get('hubSelected').textContent=[titled(file),file.expected>1?file.expected+' shards':'',size(file.size)].filter(Boolean).join(' · ')
    const target=get('hubDestination')
    target.textContent=target.title=file.folder?'Save to '+file.folder
      :'Set the Basalt models folder in Settings › Engine › Advanced paths.'
    folder.hidden=!gguf
    remove.hidden=!file.installed
    download.hidden=file.installed
    download.disabled=!file.folder||!file.complete
    get('hubDownloadLabel').textContent=file.done&&!file.installed?'Resume · '+progressOf(file.done,file.size):'Download'
  }
  folder.onclick=async()=>{
    try{
      const path=await invoke<string|null>('pick_gguf_folder')
      if(!path)return
      document.dispatchEvent(new CustomEvent('pathchange',{detail:{gguf:path}}))
      void catalog().catch(report)
      if(repo)await inspect(repo,selected?.key)
    }catch(e){status.textContent=String(e)}
  }
  remove.onclick=()=>{if(selected)void uninstall(selected.shards[0])}
  document.addEventListener('modelremoved',e=>{
    const name=(e as CustomEvent<string>).detail
    const gone=listing.filter(f=>f.shards.includes(name))
    if(!gone.length)return
    for(const file of gone){file.installed=false;file.done=0}
    render()
    status.textContent='Local files removed.'
  })
  const entry=get('discoverLabel')
  download.onclick=async()=>{
    const file=selected
    if(!file?.folder||transfer)return
    const current:Transfer=transfer={id:crypto.randomUUID(),cancelled:false}
    const title=repo!.id.split('/').pop()+(file.quant==='Other'?'':' '+file.quant)
    const speed=get('hubRate')
    get('hubActive').textContent=title
    progress.value=file.done/file.size
    speed.textContent='Connecting…'
    status.textContent='You can close this window. The download continues while Pumice is open.'
    cancel.disabled=false
    sync()
    const channel=new Channel<Progress>()
    channel.onmessage=event=>{
      if(transfer!==current||current.cancelled)return
      file.done=event.done
      progress.value=event.done/file.size
      speed.textContent=[
        file.expected>1?`Shard ${event.shard}/${file.expected}`:'',
        event.checking?'Checking what is already here':progressOf(event.done,file.size),
        event.speed?rate(event.speed)+' · ETA '+duration((file.size-event.done)/event.speed):''
      ].filter(Boolean).join(' · ')
      entry.textContent=`Downloading ${Math.floor(100*progress.value)}%`
    }
    let outcome='',ok=false
    try{
      const result=await invoke<{verified:boolean}>('discover_download',{id:current.id,key:file.key,channel})
      ok=true
      outcome=result.verified?'Downloaded. SHA-256 verified.':'Downloaded. Only the size could be checked, because the repository lists no SHA-256.'
    }catch(e){outcome=String(e)}
    transfer=undefined
    entry.textContent='Discover models'
    // The list may have been reloaded while this ran.
    for(const item of new Set([file,...listing.filter(f=>f.key===file.key)])){
      item.installed=ok
      item.done=ok?item.size:file.done
    }
    if(listing.length)render()
    else sync()
    status.textContent=title+': '+outcome
    if(!panel.open&&!current.cancelled)toast(ok?'Model downloaded':'Download stopped',status.textContent,ok?'ok':'warn')
    if(ok)void catalog().then(()=>file.auxiliary||!/\.gguf$/i.test(file.path)?undefined:offerLlama(file.shards[0])).catch(report)
  }
  function stop(){
    if(!transfer||transfer.cancelled)return
    transfer.cancelled=true
    cancel.disabled=true
    get('hubRate').textContent='Cancelling…'
    void invoke('discover_cancel',{id:transfer.id}).catch(e=>{status.textContent=String(e)})
  }
  cancel.onclick=stop
  window.addEventListener('pagehide',stop)
  get('hubCopy').onclick=async()=>{
    if(!selected)return
    const links=selected.urls.join('\n')
    try{await navigator.clipboard.writeText(links);status.textContent=selected.urls.length>1?'Download links copied.':'Download link copied.'}
    catch{status.textContent=links}
  }
  get('hubLink').onclick=()=>{
    if(repo)void invoke('open_repo',{repo:repo.id}).catch(e=>{status.textContent=String(e)})
  }

  // --- Window
  get('discoverOpen').onclick=async()=>{
    get('picker').hidePopover?.()
    if(document.documentElement.classList.contains('mini'))await setMini(false)
    panel.showModal()
    query.focus()
    if(!results.querySelector('[data-repo]')&&!latest.list)void find()
  }
  get('discoverClose').onclick=()=>panel.close()
  panel.addEventListener('close',()=>get('models').focus())
  // A click that starts and ends on the backdrop closes the window.
  let outside=false
  panel.onpointerdown=e=>{outside=e.target===panel}
  panel.onclick=e=>{if(outside&&e.target===panel)panel.close()}
}
