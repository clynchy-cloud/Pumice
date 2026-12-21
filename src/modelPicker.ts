import {state,get,ui,save,type Model} from './state'
import {invoke,speedInputs} from './ipc'
import {modelLabel} from './protocol'
import {icon} from './art'
import {selectionChanged,report,engineState,loadModel} from './engine'
import {toast} from './notify'
import {activeShare,badge,estimate,quantHelp,size,speedBadges,type Machine} from './quant'

type Row={model:Model,item:HTMLElement,option:HTMLButtonElement,status:HTMLElement}
let pc:Machine|null=null
void speedInputs().then(m=>pc=m)
let rows:Row[]=[]
export function tunableModels(){
  return rows.map(r=>r.model).filter(m=>m.engine==='llama.cpp'&&!problem(m)&&!/^(attached|endpoint)\//.test(m.file))
}
let visible:Row[]=[]
let cursor=-1
const picker=get('picker'),filter=get<HTMLInputElement>('modelFilter'),note=get('modelNote')

// Why a listed file cannot be loaded, or nothing when it can.
function problem(model:Model){
  if(model.shards&&model.found!==undefined&&model.found<model.shards)
    return `Incomplete: ${model.found} of ${model.shards} files. Finish the download in Discover.`
  return model.storageOnly?'Saved in the Basalt folder. Move this file to your GGUF folder to load it. Discover shows where that is.':''
}
function select(file:string){
  state.selected=file
  selectionChanged(file)
  label()
  save()
}
function label(){
  const model=rows.find(r=>r.model.file===state.selected&&!problem(r.model))?.model
  get('selection').textContent=model?model.engine+' · '+modelLabel(model.name):'Select model'
}
async function choose(model:Model){
  const reason=problem(model)
  if(reason){note.textContent=reason;return}
  const now=engineState()
  if(now.busy)return
  picker.hidePopover?.()
  if(model.file===now.file){
    if(state.selected!==model.file)select(model.file)
    return
  }
  select(model.file)
  if(await loadModel(model.file))return
  // The previous model may still be running, so keep the chat connected to it.
  const file=engineState().file
  if(file&&file!==state.selected)select(file)
}
export async function loadFile(file:string){
  if(!rows.some(r=>r.model.file===file))await catalog()
  const row=rows.find(r=>r.model.file===file)
  if(row)await choose(row.model)
}

function paint(){
  const now=engineState()
  for(const {model,item,option,status} of rows){
    const current=model.file===(now.target??now.file)
    const loading=current&&(!!now.target||!now.id)
    item.classList.toggle('active',current)
    option.setAttribute('aria-selected',String(current))
    option.setAttribute('aria-disabled',String(!!problem(model)||now.busy))
    status.className=current&&!loading?'loaded':'cue'
    status.textContent=current?loading?'Loading…':now.attached?'Attached':'Loaded':problem(model)?'':now.file?'Switch':'Load'
  }
}
function point(index:number){
  visible[cursor]?.item.classList.remove('cursor')
  cursor=visible.length?(index+visible.length)%visible.length:-1
  const row=visible[cursor]
  row?.item.classList.add('cursor')
  row?.item.scrollIntoView?.({block:'nearest'})
  if(row)filter.setAttribute('aria-activedescendant',row.option.id)
  else filter.removeAttribute('aria-activedescendant')
}
function search(){
  const words=filter.value.toLowerCase().split(/\s+/).filter(Boolean)
  visible[cursor]?.item.classList.remove('cursor')
  visible=rows.filter(({model,item})=>{
    const text=[model.name,model.engine,model.file,model.quant].join(' ').toLowerCase()
    const match=words.every(word=>text.includes(word))
    item.hidden=!match
    return match
  })
  note.textContent=!rows.length?'No local models found. Use Discover to download one, or set your folders in Settings › Engine.'
    :!visible.length?'No model matches that filter.':''
  point(words.length?0:Math.max(0,visible.findIndex(r=>r.item.classList.contains('active'))))
}

export async function catalog(rescan=false){
  const models=await invoke<Model[]>('models',{rescan})
  if(ui.attachedModel&&!models.some(m=>m.file===ui.attachedModel?.file))models.unshift(ui.attachedModel)
  selectionChanged(models.some(m=>!problem(m)&&m.file===state.selected)?state.selected:'')
  rows=models.map((model,i)=>{
    const item=document.createElement('div'),option=document.createElement('button')
    item.className='modelRow'
    item.setAttribute('role','none')
    option.id='model-'+i
    option.className='modelOption'
    option.tabIndex=-1
    option.setAttribute('role','option')
    const text=document.createElement('span'),name=document.createElement('strong')
    const facts=document.createElement('span'),status=document.createElement('span')
    name.textContent=modelLabel(model.name).replace(/\.basalt$/i,'')
    name.title=model.file.startsWith('scan/')?name.textContent:modelLabel(model.file.replace(/^(attached|endpoint)\//,''))
    facts.className='pills'
    facts.append(badge(model.engine,'engine','The program that runs this model.'))
    if(model.quant)facts.append(badge(model.quant,'quant',quantHelp(model.quant)))
    if(model.size)facts.append(badge(size(model.size),'size','Total size on disk'+((model.shards??1)>1?`, across ${model.found} files.`:'.')))
    const reason=problem(model)
    // Calibrated for llama.cpp and Basalt. Strata rows carry no size, and remote engines run on other machines.
    const basalt=model.engine.startsWith('Basalt')
    if(!reason&&pc&&model.size&&(basalt||model.engine==='llama.cpp'))facts.append(...speedBadges(estimate(model.size,activeShare(model.file,false),pc,basalt)))
    if(reason)facts.append(badge(model.storageOnly?'Storage only':'Incomplete','warn',reason))
    text.append(name,facts)
    const about=reason||(model.quant?quantHelp(model.quant):'')
    if(about)option.setAttribute('aria-description',about)
    option.append(text,status)
    option.onclick=()=>void choose(model)
    item.append(option)
    if(model.local){
      const remove=document.createElement('button')
      remove.className='uninstall'
      remove.title='Delete '+modelLabel(model.name)
      remove.setAttribute('aria-label',remove.title)
      remove.innerHTML=icon('trash')
      remove.onclick=()=>{
        picker.hidePopover?.()
        void uninstall(model.file)
      }
      item.append(remove)
    }
    return {model,item,option,status}
  })
  get('catalog').replaceChildren(...rows.map(r=>r.item))
  document.dispatchEvent(new Event('catalogupdated'))
  label()
  paint()
  search()
}

export function wireModelPicker(){
  filter.oninput=search
  picker.addEventListener('keydown',e=>{
    const step=({ArrowDown:1,ArrowUp:-1} as Record<string,number>)[e.key]
    if(step){
      e.preventDefault()
      point(cursor+step)
      filter.focus()
    }else if(e.key==='Enter'&&e.target===filter){
      e.preventDefault()
      visible[cursor]?.option.click()
    }
  })
  picker.ontoggle=()=>{
    if(!picker.matches(':popover-open'))return
    filter.value=''
    filter.focus()
    void catalog().catch(report)
  }
  const rescan=get<HTMLButtonElement>('rescan')
  rescan.onclick=async()=>{
    rescan.disabled=true
    note.textContent='Looking for models…'
    try{
      await catalog(true)
      if(visible.length){
        const count=rows.length
        const extra=rows.filter(r=>r.model.file.startsWith('scan/')).length
        note.textContent='Scan complete. '+count+' model'+(count===1?'':'s')+(extra?' including '+extra+' outside your model folders':'')+'.'
      }
    }catch(e){note.textContent=String(e)}
    finally{rescan.disabled=false;filter.focus()}
  }
  document.addEventListener('enginechange',paint)
}

type File={path:string,size:number}
type Removal={file:string,path:string,size:number,files:File[],parts:File[]}
let reviewing=false

export async function uninstall(file:string){
  if(reviewing)return
  reviewing=true
  try{
    const info=await invoke<Removal>('model_delete_info',{file})
    const modal=get<HTMLDialogElement>('removeModel')
    const split=info.files.length>1
    const strata=/^(launch|install)\//.test(file)
    get('removeWarning').textContent='This permanently deletes the files listed below. This cannot be undone.'+
      (strata?' Strata profiles, settings and shared weights stay. This model will need to be installed again to run.':
       file.startsWith('scan/')?' This deletes the original files outside Pumice. Other apps using them will lose access.':'')
    get('removeName').textContent=info.file
    get('removePath').textContent=split?info.files.map(f=>f.path).join('\n'):info.path
    get('removeSize').textContent=size(info.size)+(split?` in ${info.files.length} files`:'')
    const parts=get('removeParts')
    parts.replaceChildren()
    for(const part of info.parts){
      const row=document.createElement('div')
      row.textContent='Partial download · '+size(part.size)+'\n'+part.path
      parts.append(row)
    }
    modal.returnValue='cancel'
    const accepted=await new Promise<boolean>(resolve=>{
      modal.onclose=()=>resolve(modal.returnValue==='delete')
      get('removeCancel').onclick=()=>modal.close('cancel')
      get('removeConfirm').onclick=()=>modal.close('delete')
      modal.showModal()
    })
    if(!accepted){await invoke('cancel_model_delete');return}
    const result=await invoke<{freed:number,warnings:string[]}>('delete_model',{file})
    if(state.selected===file){state.selected='';save()}
    document.dispatchEvent(new CustomEvent('modelremoved',{detail:file}))
    toast('Model deleted','Freed '+size(result.freed),'ok')
    for(const warning of result.warnings)toast('File kept',warning,'warn')
    await catalog().catch(report)
  }catch(e){toast('Model kept',String(e),'warn')}
  finally{reviewing=false}
}
