import MarkdownIt from 'markdown-it'
import hljs from 'highlight.js/lib/core'
import javascript from 'highlight.js/lib/languages/javascript'
import typescript from 'highlight.js/lib/languages/typescript'
import python from 'highlight.js/lib/languages/python'
import rust from 'highlight.js/lib/languages/rust'
import lua from 'highlight.js/lib/languages/lua'
import json from 'highlight.js/lib/languages/json'
import xml from 'highlight.js/lib/languages/xml'
import css from 'highlight.js/lib/languages/css'
import bash from 'highlight.js/lib/languages/bash'
import cpp from 'highlight.js/lib/languages/cpp'
import powershell from 'highlight.js/lib/languages/powershell'
import 'highlight.js/styles/github-dark.css'
import {modelLabel,isHtmlCode,type Attachment,type Chat,type Citation,type Turn} from './protocol'
import {isShellCode} from './workspace'
import {report} from './engine'
import {icon} from './art'

for(const [name,grammar] of Object.entries({javascript,typescript,python,rust,lua,json,xml,css,bash,cpp,powershell})){
  hljs.registerLanguage(name,grammar)
}
hljs.registerAliases('luau',{languageName:'lua'})
export function highlightCode(code:string,language:string){
  if(code.length<120000 && language && hljs.getLanguage(language)){
    return hljs.highlight(code,{language,ignoreIllegals:true}).value
  }
  return ''
}
const markdown=new MarkdownIt({
  html:false,linkify:true,
  highlight(code,language){
    if(code.length<80000 && language && hljs.getLanguage(language)){
      return hljs.highlight(code,{language,ignoreIllegals:true}).value
    }
    return ''
  }
}).disable(['image'])
// Web addresses only, and "engine.rs" is a file name, not a site.
markdown.linkify.set({fuzzyLink:false,fuzzyEmail:false})
markdown.validateLink=url=>/^https?:\/\//i.test(url)
// Link text can lie, so hovering shows where it really goes.
markdown.renderer.rules.link_open=(tokens,i,options,_env,self)=>{
  tokens[i].attrSet('title',tokens[i].attrGet('href')??'')
  return self.renderToken(tokens,i,options)
}

export function button(label:string,action:()=>void,glyph=''){
  const el=document.createElement('button')
  if(glyph)el.innerHTML=icon(glyph)
  el.append(label)
  el.onclick=action
  return el
}
function copy(value:()=>string,glyph=''){
  const el=button('Copy',async()=>{
    try{
      await navigator.clipboard.writeText(value())
      el.lastChild!.textContent='Copied'
      setTimeout(()=>el.lastChild!.textContent='Copy',1300)
    }catch(e){report(e)}
  },glyph)
  return el
}
const languageOf=(code:Element)=>(code.className.match(/language-([\w-]+)/)?.[1])||''
// The header of a code box: its language, then its buttons.
function codeBar(code:Element){
  const bar=document.createElement('div')
  bar.className='codebar'
  const tools=document.createElement('div')
  tools.className='codeactions'
  tools.append(copy(()=>code.textContent??''))
  bar.append(languageOf(code)||'code',tools)
  code.parentElement!.prepend(bar)
  return tools
}
// Draws a reply that is still being written. Only blocks whose source changed are touched,
// so selections, scroll positions and buttons in the rest survive the next repaint.
function renderLive(body:HTMLElement,drawn:string[],text:string){
  const tokens=markdown.parse(text,{}),lines=text.split('\n')
  let start=0,index=0
  tokens.forEach((token,i)=>{
    if(token.level||token.nesting>0)return
    const block=tokens.slice(start,i+1),at=index++
    start=i+1
    const source=block[0].type+lines.slice(...block[0].map!).join('\n')
    if(drawn[at]===source)return
    const old=body.children[at],selection=window.getSelection()
    // Wait while the reader is selecting text in this block.
    if(old&&selection&&!selection.isCollapsed&&old.contains(selection.anchorNode))return
    drawn[at]=source
    const box=document.createElement('template')
    box.innerHTML=markdown.renderer.render(block,markdown.options,{})
    const next=box.content.firstElementChild!
    if(old?.matches('pre')&&next.matches('pre')){
      const code=old.querySelector('code')!,fresh=next.querySelector('code')!
      code.className=fresh.className
      code.innerHTML=fresh.innerHTML
      old.querySelector('.codebar')!.firstChild!.textContent=languageOf(code)||'code'
      return
    }
    // The template holds the block itself, so this also finds a block that is a code box.
    for(const code of box.content.querySelectorAll('pre code'))codeBar(code)
    if(old)old.replaceWith(next)
    else body.append(next)
  })
  while(body.children.length>index)body.lastElementChild!.remove()
  drawn.length=index
}
export function files(node:HTMLElement,items:Attachment[],remove?:(index:number)=>void){
  node.replaceChildren()
  items.forEach((item,index)=>{
    const chip=document.createElement('span')
    chip.title=item.name
    if(item.image){
      const img=document.createElement('img')
      img.loading='lazy'
      img.decoding='async'
      img.src=item.data
      img.alt=item.name
      chip.append(img)
    }
    const name=document.createElement('span')
    name.textContent=item.name
    chip.append(name)
    if(remove){
      const drop=button('×',()=>remove(index))
      drop.title='Remove '+item.name
      chip.append(drop)
    }
    node.append(chip)
  })
}
export function compactionView(chat:Chat,onEdit:()=>void){
  if(!chat.summary)return null
  const box=document.createElement('details')
  box.className='compaction'
  const summary=document.createElement('summary')
  const info=chat.compaction
  if(info){
    const pct=info.beforeTokens>0?Math.max(0,Math.round((1-info.afterTokens/info.beforeTokens)*100)):0
    summary.textContent=`Compacted context · ${info.archivedTurns} turns archived · ${info.beforeTokens.toLocaleString('en-US')} → ${info.afterTokens.toLocaleString('en-US')} tokens${pct?` (${pct}% saved)`:''}`
    if(info.archivePath)summary.title='Archive: '+info.archivePath
  }else{
    summary.textContent='Compacted context'
  }
  const content=document.createElement('div')
  content.textContent=chat.summary
  box.append(summary,content)
  const banner=document.createElement('div')
  banner.className='summary-banner'
  const edit=button('Edit summary',onEdit,'pen')
  banner.append(box,edit)
  return banner
}

// Views are rebuilt when a reply finishes. Remember which thoughts the user opened.
const opened=new WeakSet<Turn>()
const openSteps=new Set<string>()
export type SwipeControl={index:number,total:number,onSwitch:(delta:number)=>void}
export type TurnCallbacks={
  workspaceAction?:()=>HTMLButtonElement|null
  onPreview?:(code:string)=>void
  onCite?:(c:Citation)=>void
  onRunCommand?:(cmd:string)=>void
  onRunPython?:(code:string)=>void
  onProposeCode?:(code:string,lang:string)=>void
}
export function turnView(
  turn:Turn,
  onPreview?:((code:string)=>void)|TurnCallbacks,
  swipe?:SwipeControl,
  onCite?:(c:Citation)=>void
){
  const cb:TurnCallbacks=typeof onPreview==='function'?{onPreview,onCite}:{...(onPreview??{}),...(onCite?{onCite}:{})}
  const node=document.createElement('article')
  node.className=turn.role+(turn.steered?' steered':'')
  const head=document.createElement('div')
  head.className='turnhead'
  const name=document.createElement('strong')
  name.textContent=turn.role==='user'?(turn.steered?'You · Steered':'You'):modelLabel(turn.model||'Assistant')
  const meta=document.createElement('span')
  head.append(name,meta)
  const attachments=document.createElement('div')
  attachments.className='chips'
  files(attachments,turn.files??[])
  const trace=document.createElement('div')
  trace.className='thought'
  const toggle=button('',()=>{
    if(opened.has(turn))opened.delete(turn)
    else opened.add(turn)
    expand()
  },'right')
  const label=document.createElement('span')
  const badge=document.createElement('span')
  badge.className='badge'
  toggle.append(label,badge)
  const peek=document.createElement('div')
  peek.className='peek'
  peek.setAttribute('aria-hidden','true')
  const fold=document.createElement('div')
  fold.className='fold'
  const clip=document.createElement('div')
  const thought=document.createElement('div')
  thought.className='reasoning'
  const thoughtText=document.createElement('div')
  thought.append(copy(()=>turn.thought??''),thoughtText)
  clip.append(thought)
  // Tool calls fold away with the thinking.
  const timeline=document.createElement('div')
  timeline.className='timeline'
  clip.append(timeline)
  fold.append(clip)
  trace.append(toggle,peek,fold)
  function expand(){
    const open=opened.has(turn)
    thoughtText.textContent=open?turn.thought??'':''
    trace.classList.toggle('open',open)
    toggle.setAttribute('aria-expanded',String(open))
  }
  expand()
  const body=document.createElement('div')
  body.className='body'
  const sources=document.createElement('div')
  sources.className='citations'
  const note=document.createElement('small')
  const actions=document.createElement('div')
  actions.className='actions'
  node.append(head,attachments,trace,body,sources,note,actions)
  if(swipe && swipe.total>1){
    let downX=0,downY=0,tracking=false
    node.addEventListener('pointerdown',e=>{
      if(e.button!==0||(e.target as HTMLElement).closest('a,button,pre,code,textarea,input'))return
      downX=e.clientX;downY=e.clientY;tracking=true
    })
    node.addEventListener('pointerup',e=>{
      if(!tracking)return
      tracking=false
      const dx=e.clientX-downX,dy=e.clientY-downY
      if(Math.abs(dx)>64 && Math.abs(dx)>Math.abs(dy)*2 && !window.getSelection()?.toString()){
        swipe.onSwitch(dx<0?1:-1)
      }
    })
    node.addEventListener('pointercancel',()=>{tracking=false})
  }
  const drawn:string[]=[]
  function update(live=false){
    meta.textContent=[
      turn.speed?turn.speed.toFixed(1)+' tok/s':'',
      turn.ttft!==undefined?'TTFT '+(turn.ttft/1000).toFixed(2)+'s':''
    ].filter(Boolean).join(' · ')
    const calls=turn.steps?.length??0
    const failed=turn.steps?.filter(s=>s.status!=='ok'&&s.status!=='running').length??0
    const used=calls?calls+(calls>1?' tools':' tool')+(failed?', '+failed+' failed':''):''
    trace.hidden=!turn.thought&&!calls
    thought.hidden=peek.hidden=!turn.thought
    // The button to pick a folder sits on the failed call, so show it.
    if(turn.steps?.some(s=>s.error?.includes('Select a workspace directory first.'))&&!opened.has(turn)){opened.add(turn);expand()}
    if(!turn.thought&&calls){
      trace.classList.remove('streaming')
      label.textContent='Used '+used
      badge.textContent=''
    }
    badge.hidden=!turn.thought||!!turn.outside
    if(turn.thought){
      const tokens=turn.thoughtTokens??('~'+Math.ceil(turn.thought.length/3.5))
      const seconds=((turn.thinkingMs??0)/1000).toFixed(1)
      const thinking=live&&!turn.text
      trace.classList.toggle('streaming',thinking)
      label.textContent=(thinking?'Thinking… ':'Thought for ')+seconds+'s'+(used?' · '+used:'')
      badge.textContent=tokens+' tok'
      peek.textContent=turn.thought.slice(0,400)
      if(opened.has(turn)){
        const follow=thought.scrollHeight-thought.clientHeight-thought.scrollTop<45
        if(thoughtText.textContent!==turn.thought)thoughtText.textContent=turn.thought
        if(follow)thought.scrollTop=thought.scrollHeight
      }
    }
    note.textContent=turn.notice??''
    // The list is rebuilt on every paint: keep following the newest call unless the user scrolled up.
    const scrolled=timeline.scrollTop
    const atEnd=timeline.scrollHeight-timeline.clientHeight-scrolled<30
    timeline.replaceChildren()
    timeline.hidden=!(turn.steps?.length)
    if(turn.steps?.length){
      turn.steps.forEach((step,idx)=>{
        const card=document.createElement('div')
        card.className=`step-card ${step.status}`
        const more=document.createElement('details')
        more.open=openSteps.has(step.id)
        more.ontoggle=()=>{if(more.open)openSteps.add(step.id);else openSteps.delete(step.id)}
        // One line per call: the status is the edge's colour, the rest opens on click.
        const top=document.createElement('summary')
        top.className='step-head'
        top.title=step.status
        const titleEl=document.createElement('strong')
        titleEl.textContent=`#${idx+1} ${step.server?`${step.server}/${step.name}`:step.name}`
        const hint=document.createElement('span')
        hint.className='step-hint'
        hint.textContent=String(Object.values(step.args??{}).find(x=>typeof x==='string')??'').slice(0,160)
        const dur=document.createElement('span')
        dur.className='step-dur'
        dur.textContent=step.durationMs!==undefined
          ?(step.durationMs>=1000?(step.durationMs/1000).toFixed(2)+'s':Math.round(step.durationMs)+'ms')
          :(step.status==='running'?'…':'')
        top.append(titleEl,hint,dur)
        const argsLabel=document.createElement('small')
        argsLabel.textContent='Arguments'
        const aPre=document.createElement('pre')
        aPre.textContent=JSON.stringify(step.args??{},null,2)
        more.append(top,argsLabel,aPre)
        if(step.output){
          const outLabel=document.createElement('small')
          outLabel.textContent=`Output (${step.output.length.toLocaleString('en-US')} chars)`
          const oPre=document.createElement('pre')
          oPre.textContent=step.output
          more.append(outLabel,oPre)
        }
        card.append(more)
        if(step.error){
          const err=document.createElement('div')
          err.className='step-err'
          err.textContent=step.error
          card.append(err)
          if(!step.server&&(step.name.startsWith('fs_')||step.name==='edit_file'||step.name==='run_command')&&step.error.includes('Select a workspace directory first.')){
            const choose=cb.workspaceAction?.()
            if(choose)card.append(choose)
          }
        }
        timeline.append(card)
      })
      timeline.scrollTop=atEnd?timeline.scrollHeight:scrolled
    }
    if(live&&turn.text){
      if(!drawn.length){
        body.className='body'
        body.replaceChildren()
      }
      renderLive(body,drawn,turn.text)
    }else if(live || turn.role==='user'){
      body.className='body plain'
      const text=turn.text||(!turn.thought&&live?'Waiting for first token…':'')
      if(body.textContent!==text)body.textContent=text
    }else{
      body.className='body'
      body.innerHTML=markdown.render(turn.text)
      for(const code of body.querySelectorAll('pre code')){
        const raw=code.textContent??''
        const lang=languageOf(code)
        const tools=codeBar(code)
        if(cb.onPreview && isHtmlCode(lang,raw)){
          const previewBtn=button('Preview',()=>cb.onPreview!(raw))
          previewBtn.className='preview-btn'
          tools.append(previewBtn)
        }
        if(cb.onRunCommand && isShellCode(lang)){
          const runBtn=button('Run',()=>cb.onRunCommand!(raw.trim()))
          runBtn.className='run-btn'
          runBtn.title='Queue command in workspace terminal for approval'
          tools.append(runBtn)
        }
        if(cb.onRunPython && ['python','py'].includes(lang.toLowerCase())){
          const pyBtn=button('Run Py',()=>cb.onRunPython!(raw))
          pyBtn.className='py-btn'
          pyBtn.title='Run in local Python (requires approval)'
          tools.append(pyBtn)
        }
        if(cb.onProposeCode && !isShellCode(lang)){
          const diffBtn=button('Diff',()=>cb.onProposeCode!(raw,lang))
          diffBtn.className='diff-btn'
          diffBtn.title='Compare against active workspace file'
          tools.append(diffBtn)
        }
      }
      if(turn.citations?.length && cb.onCite){
        const byIndex=new Map(turn.citations.map(c=>[c.index,c]))
        const walker=document.createTreeWalker(body,NodeFilter.SHOW_TEXT,{
          acceptNode(n){
            const p=n.parentElement
            if(!p||p.closest('pre,code,button'))return NodeFilter.FILTER_REJECT
            return n.nodeValue&&/\[\d+\]/.test(n.nodeValue)?NodeFilter.FILTER_ACCEPT:NodeFilter.FILTER_SKIP
          }
        })
        const nodes:Text[]=[]
        while(walker.nextNode())nodes.push(walker.currentNode as Text)
        for(const textNode of nodes){
          const raw=textNode.nodeValue??''
          const frag=document.createDocumentFragment()
          let cursor=0
          for(const m of raw.matchAll(/\[(\d+)\]/g)){
            const idx=Number(m[1])
            const cite=byIndex.get(idx)
            if(!cite||m.index===undefined)continue
            if(m.index>cursor)frag.append(document.createTextNode(raw.slice(cursor,m.index)))
            const ref=button(`[${idx}]`,()=>cb.onCite!(cite))
            ref.className='cite-ref'
            ref.title=`${cite.docName} · ${cite.location}`
            frag.append(ref)
            cursor=m.index+m[0].length
          }
          if(cursor>0){
            if(cursor<raw.length)frag.append(document.createTextNode(raw.slice(cursor)))
            textNode.parentNode?.replaceChild(frag,textNode)
          }
        }
      }
    }
    sources.replaceChildren()
    sources.hidden=!(!live && turn.citations?.length)
    if(!live && turn.citations?.length){
      for(const c of turn.citations){
        const chip=button(`[${c.index}] ${c.docName} · ${c.location}`,()=>cb.onCite?.(c))
        chip.className='cite-chip'
        chip.title=`${c.source} (${c.location}) · score ${c.score}`
        sources.append(chip)
      }
    }
    actions.replaceChildren()
    if(!live && swipe && swipe.total>1){
      const pager=document.createElement('span')
      pager.className='swipe-nav'
      const prev=button('‹',()=>swipe.onSwitch(-1))
      prev.title='Previous version'
      prev.className='swipe-prev'
      const count=document.createElement('span')
      count.className='swipe-count'
      count.textContent=`${swipe.index+1} / ${swipe.total}`
      const next=button('›',()=>swipe.onSwitch(1))
      next.title='Next version'
      next.className='swipe-next'
      pager.append(prev,count,next)
      actions.append(pager)
    }
    if(!live && turn.text)actions.append(copy(()=>turn.text,'copy'))
  }
  return {node,actions,update}
}

export async function attachment(file:File):Promise<Attachment>{
  if(/^image\/(png|jpeg|webp|gif)$/i.test(file.type)){
    if(file.size>8*1024*1024)throw Error('Image exceeds 8 MiB.')
    const data=await new Promise<string>((resolve,reject)=>{
      const reader=new FileReader()
      reader.onload=()=>resolve(String(reader.result))
      reader.onerror=()=>reject(reader.error)
      reader.readAsDataURL(file)
    })
    return {name:file.name,data,image:true}
  }
  if(file.size>1024*1024)throw Error('Text file exceeds 1 MiB.')
  const data=new TextDecoder('utf-8',{fatal:true}).decode(await file.arrayBuffer())
  if(data.includes('\0'))throw Error('Only UTF-8 text, code, and supported images can be attached.')
  return {name:file.name,data,image:false}
}