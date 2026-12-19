import {get,ui} from './state'
import {invoke} from './ipc'
import type {KnowledgeProject} from './protocol'

type Settings={enabled:boolean,url:string,model:string,auth:boolean}
const input=(id:string)=>get<HTMLInputElement>(id)
let saved:Settings|undefined
let dirty=false
let busy=false

export function renderEmbeddings(project?:KnowledgeProject){
  const enabled=saved?.enabled
  get('embeddingMode').textContent=enabled?'On':'Off'
  get<HTMLButtonElement>('kbReindex').disabled=!enabled||dirty||busy||!project?.totalChunks
  const tag=project?.dense
  const current=tag&&tag.url===saved?.url&&tag.model===saved?.model
  get('embeddingStatus').textContent=!enabled?'':!project?.totalChunks
    ?'New documents will use dense embeddings.'
    :current?`Hybrid search · ${tag.model} · ${tag.dim} dimensions`:'CPU search · Re-index project to enable hybrid search.'
}

export async function loadEmbeddings(){
  if(saved||busy)return
  await run(async()=>apply(await invoke<Settings>('kb_embedding_settings')))
}

function apply(settings:Settings){
  saved=settings
  dirty=false
  input('embeddingEnabled').checked=settings.enabled
  input('embeddingUrl').value=settings.url
  input('embeddingModel').value=settings.model
  input('embeddingKey').value=''
  input('embeddingKey').placeholder=settings.auth?'Key saved · leave blank to keep':'Stored in Windows Credential Manager'
  input('embeddingClear').checked=false
}

const current=()=>ui.projects.find(p=>p.id===ui.selectedKbId)
async function run(task:()=>Promise<void>){
  if(busy)return
  const fields=get<HTMLFieldSetElement>('embeddingFields')
  busy=true
  fields.disabled=true
  try{await task()}
  catch(e){get('embeddingFeedback').textContent=String(e)}
  finally{
    busy=false
    fields.disabled=!saved
    renderEmbeddings(current())
  }
}

export function wireEmbeddings(refresh:()=>void){
  const feedback=get('embeddingFeedback')
  const args=()=>({
    settings:{enabled:input('embeddingEnabled').checked,url:input('embeddingUrl').value.trim(),model:input('embeddingModel').value.trim()},
    secret:input('embeddingKey').value,clear:input('embeddingClear').checked
  })
  get('embeddingFields').addEventListener('input',event=>{
    if(event.target===input('embeddingUrl')){
      input('embeddingKey').value=''
      input('embeddingClear').checked=false
    }
    dirty=true
    feedback.textContent='Save to apply changes.'
    input('embeddingKey').placeholder=saved?.auth&&input('embeddingUrl').value.trim()===saved.url?'Key saved · leave blank to keep':'Optional API key'
    renderEmbeddings(current())
  },true)
  get('embeddingTest').onclick=()=>run(async()=>{
    feedback.textContent='Testing endpoint…'
    const dim=await invoke<number>('kb_embedding_test',args())
    feedback.textContent=`Connected · ${dim} dimensions.${dirty?' Save to apply changes.':''}`
    if(!dirty&&saved?.enabled&&current()?.dense&&current()?.dense?.dim!==dim){
      feedback.textContent+=' Dimension changed. Re-index project.'
    }
  })
  get('embeddingSave').onclick=()=>run(async()=>{
    apply(await invoke<Settings>('kb_embedding_settings',args()))
    feedback.textContent=saved?.enabled?'Settings saved.':'CPU hashing enabled. No embedding requests will be sent.'
    get('kbHits').replaceChildren()
    refresh()
  })
  get('kbReindex').onclick=()=>run(async()=>{
    const project=current()
    if(!project||dirty||!saved?.enabled)return
    feedback.textContent=`Re-indexing ${project.name}…`
    const updated=await invoke<KnowledgeProject>('kb_reindex',{kbId:project.id})
    const i=ui.projects.findIndex(p=>p.id===project.id)
    if(i>=0)ui.projects[i]=updated
    feedback.textContent=`Re-indexed ${updated.name} · ${updated.totalChunks} chunks.`
    get('kbHits').replaceChildren()
    refresh()
  })
}
