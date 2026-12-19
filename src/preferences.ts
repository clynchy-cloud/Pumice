import {get,preferences} from './state'
import {explain} from './help'

const key='pumice.settingsTab'
const tabs=Array.from(preferences.querySelectorAll<HTMLButtonElement>('[role=tab]'))
export function showTab(id:string,remember=true){
  const current=tabs.find(tab=>tab.id===id)??tabs[0]
  for(const tab of tabs){
    const selected=tab===current
    tab.setAttribute('aria-selected',String(selected))
    tab.tabIndex=selected?0:-1
    get(tab.getAttribute('aria-controls')!).hidden=!selected
  }
  closeRestore()
  get('settingsScroll').scrollTop=0
  if(remember)try{localStorage.setItem(key,current.id)}catch{}
}

export function closeRestore(){
  get('restoreView').hidden=true
  get('backupHome').hidden=false
}

export function savedFile(el:HTMLElement,label:string,path:string){
  el.title=path
  el.textContent=label+' '+path.split(/[\\/]/).pop()
}

export function wirePreferences(){
  let last=''
  try{last=localStorage.getItem(key)??''}catch{}
  showTab(last,false)
  tabs.forEach((tab,i)=>{
    tab.onclick=()=>showTab(tab.id)
    tab.onkeydown=e=>{
      const n=tabs.length
      const choices:Record<string,number>={ArrowRight:i+1,ArrowLeft:i-1,ArrowDown:i+3,ArrowUp:i-3,Home:0,End:n-1}
      if(!Object.hasOwn(choices,e.key))return
      e.preventDefault()
      const next=tabs[(choices[e.key]+n)%n]
      next.click()
      next.focus()
    }
  })
  get('restoreClose').onclick=()=>{closeRestore();get('restoreOpen').focus()}
  for(const select of preferences.querySelectorAll('select')){
    // Keep native form values and change handlers, with inline options instead of OS menus.
    const menu=select.closest('details')
    const group=document.createElement('div')
    group.className='choiceGrid'
    group.setAttribute('role','group')
    group.setAttribute('aria-label',select.getAttribute('aria-label')!)
    for(const option of select.options){
      const button=document.createElement('button')
      button.type='button'
      button.textContent=option.label
      explain(button,select.id+':'+option.value)
      button.onclick=()=>{
        if(menu){
          menu.open=false
          menu.querySelector('summary')!.focus()
        }
        if(select.value===option.value)return
        select.value=option.value
        select.dispatchEvent(new Event('change',{bubbles:true}))
      }
      group.append(button)
    }
    select.hidden=true
    select.after(group)
    explain(group,select.id)
    if(menu)explain(menu.querySelector('summary')!,select.id)
    const sync=()=>{
      if(menu)menu.querySelector('summary')!.textContent=select.selectedOptions[0]?.label??'Choose backend'
      Array.from(group.children).forEach((b,i)=>b.setAttribute('aria-pressed',String(i===select.selectedIndex)))
    }
    select.addEventListener('change',sync)
    select.addEventListener('sync',sync)
    sync()
  }
}
