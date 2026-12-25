import {invoke} from './ipc'
import {ask} from './dialogs'
import {get} from './state'

type Agent={id:string,name:string,found:boolean,connected:boolean,chat:boolean,steps:string}

export async function renderAgents(){
  const list=get('agentList'),status=get('agentStatus')
  let agents:Agent[]
  try{agents=await invoke<Agent[]>('agent_list')}
  catch(e){status.textContent=String(e);return}
  if(!agents)return
  // Hermes has its own settings; the others must be connected first, or they could answer with a cloud model.
  wirePicker(agents.filter(a=>a.chat&&a.found&&(a.id==='hermes'||a.connected)))
  list.replaceChildren(...agents.map(agent=>{
    // The same card the engine list above uses.
    const row=document.createElement('div')
    row.className='engineCard'
    const head=document.createElement('div')
    head.className='engineHead'
    const name=document.createElement('strong')
    name.textContent=agent.name
    const state=document.createElement('small')
    state.textContent=agent.connected?'Connected':agent.found?'On this PC':'Not found'
    head.append(name,state)
    const actions=document.createElement('div')
    actions.className='engineActions'
    const button=document.createElement('button')
    button.type='button'
    button.textContent=agent.connected?'Disconnect':'Connect'
    button.disabled=!agent.connected&&!agent.found
    const steps=document.createElement('small')
    steps.textContent=agent.steps
    steps.style.cssText='display:block;margin-top:9px;white-space:pre-wrap;font-family:Consolas,monospace;font-size:11px'
    steps.hidden=true
    const more=document.createElement('button')
    more.type='button'
    more.className='link'
    more.textContent='What it changes'
    more.setAttribute('aria-expanded','false')
    more.onclick=()=>{steps.hidden=!steps.hidden;more.setAttribute('aria-expanded',String(!steps.hidden))}
    actions.append(button,more)
    button.onclick=async()=>{
      const agreed=agent.connected
        ?await ask(`Disconnect ${agent.name}?`,'Disconnect','Its settings file goes back to how it was before you connected it. Changes made to that file since then are lost.')
        :await ask(`Connect ${agent.name}?`,'Connect',`This changes its settings and may run it. A backup is saved first.\n${agent.steps}`)
      if(agreed===null)return
      button.disabled=true
      status.textContent='Working…'
      try{
        if(agent.connected){
          await invoke('agent_disconnect',{id:agent.id})
          status.textContent=`${agent.name} is back to its old settings.`
        }else{
          const model=await invoke<string>('agent_connect',{id:agent.id,agreed:agent.steps})
          status.textContent=`${agent.name} now uses ${model}. Start a new session in it.`
        }
      }catch(e){status.textContent=String(e)}
      await renderAgents()
    }
    row.append(head,actions,steps)
    return row
  }))
}

let chosen:Agent|undefined
export const outsideAgent=()=>chosen

// Who answers. With another agent picked, Pumice's own tool switches are hidden: it brings its own.
function wirePicker(agents:Agent[]){
  const select=get<HTMLSelectElement>('via'),pick=get('viaPick'),status=get('agentStatus')
  pick.hidden=!agents.length
  select.replaceChildren(new Option('Pumice',''),...agents.map(a=>new Option(a.name,a.id)))
  const show=(agent?:Agent)=>{
    chosen=agent
    select.value=agent?.id??''
    localStorage.setItem('chatAgent',select.value)
    pick.classList.toggle('on',!!agent)
    get('agentToggle').hidden=get('approvalsBtn').hidden=!!agent
  }
  const choose=async(id:string)=>{
    const agent=agents.find(a=>a.id===id)
    show()
    if(agent?.id!=='hermes')return show(agent)
    select.disabled=true
    select.value=agent.id
    select.options[select.selectedIndex].text='Starting Hermes…'
    try{await invoke('hermes_start');show(agent)}
    catch(e){status.textContent=String(e);select.title=String(e)}
    select.options[agents.indexOf(agent)+1].text=agent.name
    select.disabled=false
  }
  select.onchange=()=>void choose(select.value)
  void choose(localStorage.getItem('chatAgent')??'')
}
