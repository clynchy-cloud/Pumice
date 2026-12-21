import type {Machine} from './quant'
import {invoke as call, type InvokeArgs} from '@tauri-apps/api/core'
export {Channel} from '@tauri-apps/api/core'

// The native bootstrap grants this per-launch token only to the top-level app.
export function invoke<T=unknown>(command:string,args?:InvokeArgs){
  const key=(window as Window & {__pumiceWindow?:string}).__pumiceWindow
  return call<T>(command,args,{headers:{'x-pumice-window':key??''}})
}

let machine:Promise<Machine|null>|undefined
// Read once per session: the numbers only change when the hardware does.
export function speedInputs(){
  return machine??=invoke<Machine>('speed_inputs').catch(()=>null)
}
