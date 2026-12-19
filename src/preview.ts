import {invoke} from './ipc'
import {previewFrame} from './state'
import {report} from './engine'
let revision=0
export function clearPreview(){
  revision++
  previewFrame.removeAttribute('src')
}
export async function renderPreview(html:string){
  const current=++revision
  try{
    const url=await invoke<string>('stage_preview',{html})
    if(current===revision)previewFrame.src=url
  }catch(e){report(e)}
}
