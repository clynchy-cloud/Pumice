import {invoke as call, type InvokeArgs} from '@tauri-apps/api/core'
export {Channel} from '@tauri-apps/api/core'

// The native bootstrap grants this per-launch token only to the top-level app.
export function invoke<T=unknown>(command:string,args?:InvokeArgs){
  const key=(window as Window & {__pumiceWindow?:string}).__pumiceWindow
  return call<T>(command,args,{headers:{'x-pumice-window':key??''}})
}
