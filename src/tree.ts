import type {Chat,Turn,TurnNode} from './protocol'

const ROOT='__root__'
const keyOf=(parentId:string|null)=>parentId??ROOT

function makeId(){
  return typeof crypto!=='undefined'&&crypto.randomUUID
    ?crypto.randomUUID()
    :'n-'+Math.random().toString(36).slice(2,10)+Date.now().toString(36)
}

export function ensureTree(chat:Chat){
  if(chat.nodes && chat.rootIds && chat.activeChild)return
  const nodes:Record<string,TurnNode>={}
  const rootIds:string[]=[]
  const activeChild:Record<string,string>={}
  let parentId:string|null=null
  for(const turn of chat.turns){
    const id=makeId()
    nodes[id]={id,parentId,turn}
    if(parentId===null)rootIds.push(id)
    activeChild[keyOf(parentId)]=id
    parentId=id
  }
  chat.nodes=nodes
  chat.rootIds=rootIds
  chat.activeChild=activeChild
  chat.leafId=parentId
}

export function childrenOf(chat:Chat,parentId:string|null):TurnNode[]{
  ensureTree(chat)
  const nodes=chat.nodes!
  if(parentId===null){
    return chat.rootIds!.map(id=>nodes[id]).filter(Boolean)
  }
  return Object.values(nodes).filter(n=>n.parentId===parentId)
}

// Build this once per traversal. Mutations never leave a stale shared index.
export function childIndex(chat:Chat){
  ensureTree(chat)
  const index=new Map<string|null,TurnNode[]>([[null,childrenOf(chat,null)]])
  for(const node of Object.values(chat.nodes!)){
    if(node.parentId===null)continue
    const group=index.get(node.parentId)
    if(group)group.push(node)
    else index.set(node.parentId,[node])
  }
  return index
}

export function activePath(chat:Chat,index=childIndex(chat)):TurnNode[]{
  ensureTree(chat)

  const active=chat.activeChild!
  const path:TurnNode[]=[]
  const seen=new Set<string>()
  let parentId:string|null=null
  while(true){
    const kids=index.get(parentId)??[]
    if(!kids.length)break
    const chosenId:string|undefined=active[keyOf(parentId)]
    const chosen:TurnNode=kids.find(k=>k.id===chosenId)??kids.at(-1)!
    if(seen.has(chosen.id))break
    seen.add(chosen.id)
    active[keyOf(parentId)]=chosen.id
    path.push(chosen)
    parentId=chosen.id
  }
  return path
}

export function syncTurns(chat:Chat):TurnNode[]{
  if(!chat.nodes||!chat.rootIds||!chat.activeChild)return []
  const path=activePath(chat)
  chat.turns=path.map(n=>n.turn)
  chat.leafId=path.at(-1)?.id??null
  return path
}

export function appendNode(chat:Chat,turn:Turn,parentId?:string|null):TurnNode{
  ensureTree(chat)
  const targetParent=parentId===undefined?(chat.leafId??null):parentId
  const id=makeId()
  const node:TurnNode={id,parentId:targetParent,turn,createdAt:new Date().toISOString()}
  chat.nodes![id]=node
  if(targetParent===null)chat.rootIds!.push(id)
  chat.activeChild![keyOf(targetParent)]=id
  syncTurns(chat)
  return node
}

export function selectNode(chat:Chat,nodeId:string):boolean{
  ensureTree(chat)
  const nodes=chat.nodes!
  if(!nodes[nodeId])return false
  let cur:TurnNode|undefined=nodes[nodeId]
  const seen=new Set<string>()
  while(cur && !seen.has(cur.id)){
    seen.add(cur.id)
    chat.activeChild![keyOf(cur.parentId)]=cur.id
    cur=cur.parentId?nodes[cur.parentId]:undefined
  }
  syncTurns(chat)
  return true
}

export function siblingInfo(chat:Chat,nodeId:string,index?:ReturnType<typeof childIndex>){
  ensureTree(chat)
  const node=chat.nodes![nodeId]
  if(!node)return {index:0,total:1,ids:[nodeId]}
  const kids=index?.get(node.parentId)??childrenOf(chat,node.parentId)
  const ids=kids.map(k=>k.id)
  return {index:Math.max(0,ids.indexOf(nodeId)),total:ids.length,ids}
}

export function switchSibling(chat:Chat,nodeId:string,delta:number):boolean{
  const info=siblingInfo(chat,nodeId)
  if(info.total<=1)return false
  const next=(info.index+delta+info.total)%info.total
  return selectNode(chat,info.ids[next])
}

export function deleteNode(chat:Chat,nodeId:string,includePairedAssistant=false){
  ensureTree(chat)
  const nodes=chat.nodes!
  const target=nodes[nodeId]
  if(!target)return
  const dropIds=new Set<string>([nodeId])
  let reparentFrom=nodeId
  if(includePairedAssistant && target.turn.role==='user'){
    const kids=childrenOf(chat,nodeId)
    if(kids.length===1 && kids[0].turn.role==='assistant'){
      dropIds.add(kids[0].id)
      reparentFrom=kids[0].id
    }
  }
  const newParent=target.parentId
  for(const n of Object.values(nodes)){
    if(n.parentId===reparentFrom){
      n.parentId=newParent
      if(newParent===null && !chat.rootIds!.includes(n.id))chat.rootIds!.push(n.id)
    }else if(dropIds.has(n.parentId??'') && n.parentId!==reparentFrom){
      n.parentId=newParent
      if(newParent===null && !chat.rootIds!.includes(n.id))chat.rootIds!.push(n.id)
    }
  }
  for(const id of dropIds){
    delete nodes[id]
    delete chat.activeChild![id]
  }
  chat.rootIds=chat.rootIds!.filter(id=>!dropIds.has(id))
  if(dropIds.has(chat.activeChild![keyOf(newParent)])){
    delete chat.activeChild![keyOf(newParent)]
  }
  syncTurns(chat)
}

export function pruneBranch(chat:Chat,nodeId:string){
  ensureTree(chat)
  const nodes=chat.nodes!
  const target=nodes[nodeId]
  if(!target)return
  const drop=new Set<string>()
  const index=childIndex(chat)
  const stack=[nodeId]
  while(stack.length){
    const id=stack.pop()!
    if(drop.has(id))continue
    drop.add(id)
    for(const n of index.get(id)??[])stack.push(n.id)
  }
  for(const id of drop){
    delete nodes[id]
    delete chat.activeChild![id]
  }
  chat.rootIds=chat.rootIds!.filter(id=>!drop.has(id))
  if(drop.has(chat.activeChild![keyOf(target.parentId)])){
    delete chat.activeChild![keyOf(target.parentId)]
  }
  syncTurns(chat)
}

export function branchStats(chat:Chat){
  ensureTree(chat)
  const nodes=Object.values(chat.nodes!)
  if(!nodes.length)return {nodes:0,branches:0,hasBranches:false}
  let leaves=0
  const hasChild=new Set<string>()
  for(const n of nodes)if(n.parentId)hasChild.add(n.parentId)
  for(const n of nodes)if(!hasChild.has(n.id))leaves++
  return {nodes:nodes.length,branches:leaves,hasBranches:leaves>1}
}

export function resetTreeToTurns(chat:Chat,turns:Turn[]){
  chat.turns=turns
  delete chat.nodes
  delete chat.rootIds
  delete chat.activeChild
  delete chat.leafId
  ensureTree(chat)
}
