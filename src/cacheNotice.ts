import {active,get,state,ui,compactBtn} from './state'
import {running} from './engine'
import {busy} from './inference'
import {estimate,type Chat} from './protocol'
import {activeSkillInstructions} from './extensions'
import {buildStaticKnowledgeSystem,selectChatMemories} from './knowledge'
import {coldThreshold,kvCache,prefixHash} from './kvCache'

// Match the stable inputs used by submit. Never read workspace files for a prediction.
export function promptInputs(chat:Chat){
  const project=ui.projects.find(p=>p.id===chat.projectId)
  const knowledge=buildStaticKnowledgeSystem({memories:selectChatMemories(ui.memories,chat),project})
  const skills=activeSkillInstructions(ui.extensions,chat,state.agentEnabled||!!ui.activeWorkflowOverride)
  const paths=state.workspaceDir&&chat.contextFiles?.length?[state.workspaceDir,...chat.contextFiles.slice(0,12)]:[]
  const hash=prefixHash([(chat.system??state.system).trim(),knowledge,skills,chat.summary??'',...paths])
  return {project,knowledge,skills,hash}
}

export function refreshCacheNotice(){
  const banner=get('kvNotice')
  const chat=active()
  const engine=running()
  banner.hidden=true
  if(!state.coldNotice||!engine||!chat?.turns.length||chat._lazy||busy())return
  // Compaction rebuilds the tree without creation dates. Retained replies still carry old totals.
  const compacted=chat.compaction&&!chat.nodes?.[chat.leafId??'']?.createdAt
  const tokens=compacted?chat.compaction!.afterTokens:chat.turns.at(-1)?.total??estimate(chat)
  if(tokens<coldThreshold)return
  const notice=kvCache.notice({id:chat.id,engine:engine.cacheKey,model:engine.model,
    hash:promptInputs(chat).hash,tokens,streaming:busy()})
  if(!notice)return
  get('kvCost').textContent=notice.label
  const compact=get<HTMLButtonElement>('kvCompact')
  compact.disabled=compactBtn.hidden||compactBtn.disabled
  compact.title=compact.disabled?'No eligible older exchanges to compact':'Summarize older exchanges'
  compact.onclick=()=>compactBtn.click()
  get('kvNew').onclick=()=>get('new').click()
  get('kvDismiss').onclick=()=>{notice.dismiss();banner.hidden=true}
  banner.hidden=false
}
