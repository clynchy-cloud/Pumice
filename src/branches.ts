import {modelLabel,type Chat,type TurnNode} from './protocol'
import {activePath,childIndex,ensureTree,pruneBranch,selectNode,siblingInfo} from './tree'

type LayoutNode={
  node:TurnNode
  depth:number
  lane:number
  parent?:LayoutNode
  active:boolean
}

export function renderBranchNavigator(
  container:HTMLElement,
  chat:Chat|undefined,
  handlers:{onSelect:(nodeId:string)=>void,onPrune:(nodeId:string)=>void}
){
  container.replaceChildren()
  if(!chat||!chat.turns.length&&!Object.keys(chat.nodes??{}).length){
    const empty=document.createElement('p')
    empty.className='branch-empty'
    empty.textContent='Send a message, edit a prompt, or regenerate a reply to create branches.'
    container.append(empty)
    return
  }
  ensureTree(chat)
  const index=childIndex(chat)
  const activeIds=new Set(activePath(chat,index).map(n=>n.id))
  const placed:LayoutNode[]=[]
  const byId=new Map<string,LayoutNode>()
  let nextLane=0

  function walk(parentId:string|null,depth:number,lane:number,parentLayout?:LayoutNode){
    const kids=index.get(parentId)??[]
    kids.forEach((node,i)=>{
      if(byId.has(node.id))return
      const nodeLane=i===0?lane:++nextLane
      const item:LayoutNode={node,depth,lane:nodeLane,parent:parentLayout,active:activeIds.has(node.id)}
      placed.push(item)
      byId.set(node.id,item)
      walk(node.id,depth+1,nodeLane,item)
    })
  }
  walk(null,0,0)

  const colW=168,rowH=72,padX=14,padY=14
  const maxLane=placed.reduce((m,n)=>Math.max(m,n.lane),0)
  const maxDepth=placed.reduce((m,n)=>Math.max(m,n.depth),0)
  const width=(maxLane+1)*colW+padX*2
  const height=(maxDepth+1)*rowH+padY*2

  const stage=document.createElement('div')
  stage.className='branch-stage'
  stage.style.width=width+'px'
  stage.style.height=height+'px'

  const svg=document.createElementNS('http://www.w3.org/2000/svg','svg')
  svg.setAttribute('class','branch-edges')
  svg.setAttribute('width',String(width))
  svg.setAttribute('height',String(height))
  svg.setAttribute('viewBox',`0 0 ${width} ${height}`)

  for(const item of placed){
    if(!item.parent)continue
    const x1=padX+item.parent.lane*colW+74
    const y1=padY+item.parent.depth*rowH+48
    const x2=padX+item.lane*colW+74
    const y2=padY+item.depth*rowH+6
    const midY=(y1+y2)/2
    const path=document.createElementNS('http://www.w3.org/2000/svg','path')
    path.setAttribute('d',`M${x1} ${y1} C${x1} ${midY} ${x2} ${midY} ${x2} ${y2}`)
    path.setAttribute('class',item.active&&item.parent.active?'edge active':'edge')
    svg.append(path)
  }
  stage.append(svg)

  for(const item of placed){
    const card=document.createElement('button')
    card.type='button'
    card.className='branch-node'+(item.active?' active':'')+(item.node.turn.role==='user'?' user':' assistant')
    card.style.left=(padX+item.lane*colW)+'px'
    card.style.top=(padY+item.depth*rowH)+'px'
    const sib=siblingInfo(chat,item.node.id,index)
    const head=document.createElement('span')
    head.className='bn-head'
    const role=item.node.turn.role==='user'?'You':(modelLabel(item.node.turn.model||'Assistant'))
    head.textContent=sib.total>1?`${role} · ${sib.index+1}/${sib.total}`:role
    const snippet=document.createElement('span')
    snippet.className='bn-text'
    const preview=(item.node.turn.text||item.node.turn.files?.[0]?.name||'(empty)').replace(/\s+/g,' ').trim()
    snippet.textContent=preview.slice(0,44)+(preview.length>44?'…':'')
    card.title=preview.slice(0,220)
    card.append(head,snippet)
    card.onclick=()=>{
      selectNode(chat,item.node.id)
      handlers.onSelect(item.node.id)
    }
    if(sib.total>1){
      const prune=document.createElement('span')
      prune.className='bn-prune'
      prune.textContent='×'
      prune.title='Remove this branch'
      prune.onclick=e=>{
        e.stopPropagation()
        pruneBranch(chat,item.node.id)
        handlers.onPrune(item.node.id)
      }
      card.append(prune)
    }
    stage.append(card)
  }
  container.append(stage)
}
