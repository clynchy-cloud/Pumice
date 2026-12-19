import {get,save,state,ui} from './state'
import {invoke} from './ipc'
import {busy} from './inference'
import {engineChanging} from './engine'

type Offer={version:string,notes?:string,portable:boolean}

const preference='pumice.updates.enabled'
const checkedAt='pumice.updates.lastCheck'
const day=86_400_000

// Keep network consent local to this WebView profile, outside imported workspaces.
export function wireUpdates(){
  const toggle=get<HTMLInputElement>('checkUpdates')
  const check=get<HTMLButtonElement>('checkNow')
  const status=get('updateStatus')
  const banner=get('updateBanner')
  const install=get<HTMLButtonElement>('installUpdate')
  const progress=get<HTMLDialogElement>('updateProgress')
  let offer:Offer|null=null
  let last=0
  try{
    toggle.checked=localStorage.getItem(preference)==='yes'
    last=Number(localStorage.getItem(checkedAt))||0
  }catch{
    toggle.disabled=true
    status.textContent='Preferences unavailable. You can still check manually.'
  }

  async function lookup(){
    if(check.disabled)return
    check.disabled=toggle.disabled=true
    banner.hidden=true
    status.textContent='Checking for updates…'
    offer=null
    try{
      if(toggle.checked)localStorage.setItem(checkedAt,String(Date.now()))
      const result=await invoke<Offer|null>('check_update')
      if(!result){status.textContent='You’re up to date.';return}
      offer=result
      get('updateTitle').textContent=`Pumice ${result.version} available`
      get('updateNotes').textContent=result.notes?.trim()||'No release notes provided.'
      get('updateAction').textContent=result.portable
        ?'Portable copy · Download the new ZIP manually and keep your data folder.'
        :'Installation restarts the app and keeps your engine running.'
      install.hidden=result.portable
      banner.hidden=false
      status.textContent=`Version ${result.version} available.`
    }catch(e){status.textContent=String(e)}
    finally{check.disabled=false;toggle.disabled=false}
  }

  toggle.onchange=()=>{
    try{localStorage.setItem(preference,toggle.checked?'yes':'no')}
    catch{toggle.checked=false;status.textContent='Could not save update preferences.';return}
    if(toggle.checked)void lookup()
    else status.textContent='Automatic checks are off.'
  }
  check.onclick=()=>void lookup()
  get('dismissUpdate').onclick=()=>{banner.hidden=true;offer=null}
  progress.oncancel=e=>e.preventDefault()
  install.onclick=async()=>{
    if(!offer||offer.portable||progress.open)return
    const action=get('updateAction')
    if(busy()||engineChanging()||ui.attaching){
      action.textContent='Finish the active request or model switch first.'
      return
    }
    if(ui.wsDirty||ui.wsPendingChanges.length||ui.wsPendingCommand||state.chats.some(c=>c.temp&&(c.turns.length||c.draft||c.files.length))){
      action.textContent='Save or discard temporary chats and workspace changes before restarting.'
      return
    }
    try{
      progress.showModal()
      if(ui.writeTimer)save()
      await ui.pending
      if(ui.failed)throw Error('Resolve the workspace save error before installing.')
      await invoke('install_update',{version:offer.version})
    }catch(e){
      progress.close()
      action.textContent=String(e)+' Check again in Settings to retry.'
      install.hidden=true
    }
  }
  const elapsed=Date.now()-last
  if(toggle.checked&&(elapsed<0||elapsed>=day))void lookup()
}
