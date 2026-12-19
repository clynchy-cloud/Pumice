import {invoke} from './ipc'

export type NotifyPrefs={notifications:boolean,sound:boolean}
export type ToastKind='info'|'ok'|'warn'|'error'
let getPrefs:()=>NotifyPrefs=()=>({notifications:true,sound:true})

export function configureNotifications(reader:()=>NotifyPrefs){
  getPrefs=reader
}

export function playChime(){
  const AudioCtx=window.AudioContext||(window as unknown as {webkitAudioContext?:typeof AudioContext}).webkitAudioContext
  if(!AudioCtx)return
  try{
    const ctx=new AudioCtx()
    const now=ctx.currentTime
    const notes=[587.33,880]
    notes.forEach((freq,i)=>{
      const osc=ctx.createOscillator()
      const gain=ctx.createGain()
      osc.type='sine'
      osc.frequency.setValueAtTime(freq,now+i*0.09)
      gain.gain.setValueAtTime(0.0001,now+i*0.09)
      gain.gain.linearRampToValueAtTime(0.06,now+i*0.09+0.015)
      gain.gain.exponentialRampToValueAtTime(0.0001,now+i*0.09+0.24)
      osc.connect(gain)
      gain.connect(ctx.destination)
      osc.start(now+i*0.09)
      osc.stop(now+i*0.09+0.26)
    })
    window.setTimeout(()=>{void ctx.close().catch(()=>{})},420)
  }catch{}
}

export function toast(title:string,detail='',kind:ToastKind='info'){
  const host=document.getElementById('toasts')
  if(!host)return
  const item=document.createElement('div')
  item.className=`toast ${kind}`
  item.title='Dismiss'
  const heading=document.createElement('strong')
  heading.textContent=title
  item.append(heading)
  if(detail){
    const sub=document.createElement('span')
    sub.textContent=detail
    item.append(sub)
  }
  const dismiss=()=>item.remove()
  item.onclick=dismiss
  host.append(item)
  while(host.childElementCount>3)host.firstElementChild?.remove()
  window.setTimeout(dismiss,kind==='error'||kind==='warn'?7000:4500)
}

export function requestNotificationPermission(){
  if(typeof Notification==='undefined')return
  if(Notification.permission==='default'){
    void Notification.requestPermission().catch(()=>{})
  }
}

export function notify(opts:{
  title:string,body?:string,kind?:ToastKind,onlyUnfocused?:boolean,chime?:boolean
}){
  const prefs=getPrefs()
  const unfocused=document.hidden||!document.hasFocus()
  if(opts.chime && prefs.sound)playChime()
  if(opts.onlyUnfocused && !unfocused)return
  toast(opts.title,opts.body??'',opts.kind??'info')
  if(!prefs.notifications)return
  if(unfocused)void invoke('notify_attention').catch(()=>{})
  if(typeof Notification!=='undefined'&&Notification.permission==='granted'){
    try{new Notification(opts.title,{body:opts.body,silent:true})}catch{}
  }
}
