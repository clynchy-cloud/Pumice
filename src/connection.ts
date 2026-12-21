import {invoke} from './ipc'
import {openDrawer} from './dialogs'
import {showTab} from './preferences'
import {get} from './state'
import {explain,explainText} from './help'
import {tunableModels} from './modelPicker'
import {modelLabel} from './protocol'
import {welcomeIfNew} from './engines'

type Profile=Record<string,number|string|boolean>
type Connection={llamaTuning?:Record<string,Profile>,basaltTuning?:Record<string,Profile>,strataTuning?:Record<string,Profile>,kind:string,url:string,first?:boolean,backup?:string,gguf?:string,context?:number|null}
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
  const tuning=wireTuning(info)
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
      ...saved,...Object.fromEntries(new FormData(form)),...tuning(),context:Number(field('context').value)||null
    }
    const credentials=!folderOnly&&config.kind!=='managed'
    try{
      if(folderOnly)await invoke('configure_backup',{folder:config.backup})
      else await invoke('configure',{secret:credentials?secret.value:'',clear:credentials&&clear.checked,config})
      saved=config
      if(!folderOnly)resetKey()
      status.textContent=!folderOnly&&config.kind==='managed'
        ?'Saved. Reload the model for tuning changes. Restart Pumice for other connection changes.'
        :'Saved. Reopen Pumice to apply changes.'
    }catch(err){status.textContent=String(err)}
    finally{folderButton.disabled=submit.disabled=false}
  }
  folderButton.onclick=()=>void persist(true)
  form.onsubmit=e=>{e.preventDefault();void persist(false)}
  const welcomed=info.kind==='managed'&&await welcomeIfNew(()=>invoke<Connection[]>('probe'),info.first).catch(()=>false)
  if(info.first&&!welcomed){
    showTab('tabEngine',false)
    openDrawer('preferences')
    detect.click()
  }
}

type Group='llamaTuning'|'basaltTuning'|'strataTuning'
const group=(engine:string):Group=>engine==='llama.cpp'?'llamaTuning':engine==='Strata'?'strataTuning':'basaltTuning'

function wireTuning(info:Connection){
  const profiles={llamaTuning:new Map(Object.entries(info.llamaTuning??{})),basaltTuning:new Map(Object.entries(info.basaltTuning??{})),strataTuning:new Map(Object.entries(info.strataTuning??{}))}
  const panel=get<HTMLDetailsElement>('llamaTuning')
  const host=get('tuningModels')
  explainText(get('tuningHelp'),'Change how each model is started: context size, KV cache, drafting and memory limits. Pumice applies these when it starts the model and leaves the engine\'s own files unchanged. Defaults are recommended unless you know the model and hardware limits.')
  function render(){
    if(!panel.open){host.replaceChildren();return}
    host.replaceChildren()
    for(const model of tunableModels()){
      const kind=group(model.engine)
      const saved=profiles[kind]
      const row=document.createElement('details')
      const label=document.createElement('summary')
      const profile={...saved.get(model.file)}
      const update=()=>{
        const tuned=Object.keys(profile).length>0
        if(tuned)saved.set(model.file,profile)
        else saved.delete(model.file)
        label.textContent=modelLabel(model.name)+' \u00b7 '+model.engine+(tuned?' \u00b7 Custom':'')
      }
      update()
      row.append(label)
      host.append(row)
      row.ontoggle=()=>{
        if(!row.open||row.children.length>1)return
        const section=(text:string)=>{
          const title=document.createElement('h2')
          title.textContent=text
          row.append(title)
        }
        const control=(key:string,title:string,help:string,range?:[number,number],placeholder='Auto')=>{
          const line=document.createElement('label')
          const input=document.createElement('input')
          input.dataset.tune=key
          input.oninvalid=()=>{panel.open=true;row.open=true}
          input.type=range?'number':'checkbox'
          if(range){
            input.min=String(range[0])
            input.max=String(range[1])
            input.placeholder=placeholder
            input.value=String(profile[key]??'')
          }else{
            line.className='toggle'
            input.checked=profile[key]===true
          }
          explainText(input,help)
          input.oninput=()=>{
            if(range&&input.value)profile[key]=Number(input.value)
            else if(!range&&input.checked)profile[key]=true
            else delete profile[key]
            update()
          }
          line.append(title,input)
          row.append(line)
          return input
        }
        // One row of buttons for a setting with named values. The first button clears it.
        const choices=(key:string,name:string,options:string[][],onPick?:(value:string)=>void)=>{
          const box=document.createElement('div')
          box.className='choiceGrid'
          box.setAttribute('role','group')
          box.setAttribute('aria-label',name)
          section(name)
          row.append(box)
          const sync=()=>{
            for(const btn of box.querySelectorAll('button'))btn.setAttribute('aria-pressed',String(btn.value===(profile[key]??'')))
          }
          for(const [value,title,help] of options){
            const btn=document.createElement('button')
            btn.type='button'
            btn.value=value
            btn.textContent=title
            explainText(btn,help)
            btn.onclick=()=>{
              if(value)profile[key]=value
              else delete profile[key]
              onPick?.(value)
              update()
              sync()
            }
            box.append(btn)
          }
          sync()
          return sync
        }
        // Recommended clears the setting so the engine or profile decides. Presets cover common values, and the box takes any other.
        const pick=(key:string,title:string,help:string,range:[number,number],presets:[string,number][],unit='')=>{
          section(title)
          const grid=document.createElement('div')
          grid.className='choiceGrid'
          grid.setAttribute('role','group')
          grid.setAttribute('aria-label',title)
          row.append(grid)
          const line=document.createElement('label')
          const input=document.createElement('input')
          input.type='number'
          input.dataset.tune=key
          input.min=String(range[0])
          input.max=String(range[1])
          input.placeholder='Any value'
          input.value=String(profile[key]??'')
          input.oninvalid=()=>{panel.open=true;row.open=true}
          explainText(input,help)
          const pressed=()=>{
            for(const btn of grid.querySelectorAll('button'))btn.setAttribute('aria-pressed',String(btn.value===String(profile[key]??'')))
          }
          for(const [label,value] of [['Recommended',NaN] as [string,number],...presets]){
            const btn=document.createElement('button')
            btn.type='button'
            btn.value=Number.isNaN(value)?'':String(value)
            btn.textContent=label
            explainText(btn,Number.isNaN(value)?'Use the value the engine or profile picks for this model.':help)
            btn.onclick=()=>{
              if(Number.isNaN(value))delete profile[key]
              else profile[key]=value
              input.value=String(profile[key]??'')
              update()
              pressed()
            }
            grid.append(btn)
          }
          input.oninput=()=>{
            if(input.value)profile[key]=Number(input.value)
            else delete profile[key]
            update()
            pressed()
          }
          line.append(unit?`Custom (${unit})`:'Custom',input)
          row.append(line)
          pressed()
          return {input,grid}
        }
        const K=(n:number):[string,number]=>[`${n/1024}K`,n]
        const contexts=[K(8192),K(16384),K(32768),K(65536),K(131072)]
        if(kind==='llamaTuning'){
          pick('draft','MTP draft tokens','Only for models with built-in MTP heads. Recommended leaves it off. Try 3 on supported models.',[1,16],[['2',2],['3',3],['4',4]])
          const note=document.createElement('small')
          note.textContent='Requires built-in MTP weights. Unsupported models may fail to load.'
          row.append(note)
          section('Mixture of experts')
          const all=control('allExperts','All experts on CPU','Moves all expert weights to system RAM. Saves VRAM but may slow decoding.')
          const experts=pick('experts','Expert layers on CPU','Move expert weights for the first N layers to RAM. Only affects MoE models.',[1,1024],[['8',8],['16',16],['24',24],['32',32]])
          const lock=()=>{
            experts.input.disabled=all.checked
            for(const btn of experts.grid.querySelectorAll('button'))btn.disabled=all.checked
          }
          lock()
          all.onchange=()=>{
            lock()
            if(all.checked){experts.input.value='';delete profile.experts;update()}
          }
          pick('context','Context tokens','Longer contexts use more memory. Recommended uses Pumice\'s default context.',[256,16777216],contexts)
          pick('layers','GPU layers','How many layers use VRAM. Recommended places them automatically.',[0,1024],[['CPU only',0]])
          pick('threads','CPU threads','Threads for decoding. Recommended picks automatically.',[1,512],[['4',4],['8',8],['16',16]])
          section('Other')
          const flash=control('flash','Force Flash Attention','Use supported hardware to reduce attention memory. Leave off for automatic selection.')
          const sync=choices('cache','KV cache precision',[['','Recommended','Let llama.cpp choose. Best for compatibility.'],['q8_0','Q8','Save memory with 8-bit keys and values. Enables Flash Attention.'],['q5_1','Q5_1','Smaller than Q8 with little quality loss. Enables Flash Attention.'],['q5_0','Q5','Slightly smaller than Q5_1. Enables Flash Attention.'],['q4_1','Q4_1','Slightly more accurate than Q4. Enables Flash Attention.'],['q4_0','Q4','Smallest cache. May reduce answer quality. Enables Flash Attention.']],
            value=>{if(value){profile.flash=true;flash.checked=true}})
          flash.onchange=()=>{if(!flash.checked){delete profile.cache;update();sync()}}
        }else{
          const strata=kind==='strataTuning'
          const note=document.createElement('small')
          note.textContent=strata
            ?'Applied to a copy of this Strata profile when Pumice starts it. Strata\'s own profile is not changed.'
            :'Applied to a copy of the Basalt config when Pumice starts the model. Your basalt_config.json is not changed.'
          row.append(note)
          pick('context','Context tokens','The longest conversation the model can hold. Longer contexts use more memory for the KV cache.',[256,16777216],contexts)
          pick('vramReserve','VRAM to keep free','Graphics memory the engine leaves unused, for other apps and its own working space. Raise it if loading runs out of memory.',[0,262144],[['512 MB',512],['1 GB',1024],['2 GB',2048],['4 GB',4096]],'MiB')
          if(strata)pick('ramKeep','RAM to keep free','System memory Strata leaves for the rest of your PC.',[0,4096],[['2 GB',2],['4 GB',4],['8 GB',8]],'GiB')
          else pick('ramReserve','RAM to keep free','System memory Basalt leaves for the rest of your PC. 0 keeps none and turns off its memory guard.',[0,4194304],[['2 GB',2048],['4 GB',4096],['8 GB',8192]],'MiB')
          choices('kv','KV cache',[['','Recommended','Use the value the engine or profile picks for this model.'],['int8','int8','About half the memory of fp16. Recommended for Qwen4-35B-A3B.'],['nvfp4','nvfp4','4-bit, about half of int8\'s memory.'],['k8v4','k8v4','8-bit keys and 4-bit values.'],['k8v5','k8v5','8-bit keys and 5-bit values.'],['fp16','fp16','Full precision. Uses the most memory.'],['fp8','fp8','8-bit floating point, for models that support it.']])
          const kvNote=document.createElement('small')
          kvNote.textContent=strata
            ?'Not every model accepts every type. If loading fails, choose Recommended or check the engine log.'
            :'Not every model accepts every type. If loading fails, the engine log names the types this model accepts.'
          row.append(kvNote)
          pick('spec','Draft tokens per step','How many drafted tokens the model checks at once. Off turns drafting off.',[0,16],[['Off',0],['2',2],['4',4],['8',8]])
          if(!strata)choices('drafter','Drafter',[['','Recommended','Use the config\'s own drafter.'],['mtp','MTP','The model\'s built-in multi-token prediction heads.'],['dflash2','DFlash 2','A block drafter, for packs that include one.'],['dmtp','MTP + DFlash 2','MTP drafts the first token and DFlash 2 the rest. Not with a layer split.']])
        }
        const reset=document.createElement('button')
        reset.type='button'
        reset.textContent='Reset model settings'
        explainText(reset,'Clear the settings for this model. Save connection to apply the reset.')
        reset.onclick=()=>{
          saved.delete(model.file)
          const index=Array.from(host.children).indexOf(row)
          render()
          const fresh=host.children[index] as HTMLDetailsElement
          fresh.open=true
          fresh.querySelector('summary')!.focus()
        }
        row.append(reset)
      }
    }
    if(!host.childElementCount)host.textContent='No local models. Download one in Discover or rescan your model folders.'
  }
  panel.ontoggle=render
  document.addEventListener('catalogupdated',render)
  return ()=>({llamaTuning:Object.fromEntries(profiles.llamaTuning),basaltTuning:Object.fromEntries(profiles.basaltTuning),strataTuning:Object.fromEntries(profiles.strataTuning)})
}
