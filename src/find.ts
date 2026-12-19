export class ThreadFinder {
  private bar:HTMLElement
  private input:HTMLInputElement
  private count:HTMLElement
  private container:HTMLElement
  private hits:HTMLElement[]=[]
  private index=-1

  constructor(bar:HTMLElement,container:HTMLElement){
    this.bar=bar
    this.container=container
    this.input=bar.querySelector('input')!
    this.count=bar.querySelector('#findCount')!
    this.input.oninput=()=>this.refresh()
    this.input.onkeydown=e=>{
      if(e.key==='Enter'){
        e.preventDefault()
        this.step(e.shiftKey?-1:1)
      }else if(e.key==='Escape'){
        e.preventDefault()
        this.close()
      }
    }
    bar.querySelector<HTMLButtonElement>('#findPrev')!.onclick=()=>this.step(-1)
    bar.querySelector<HTMLButtonElement>('#findNext')!.onclick=()=>this.step(1)
    bar.querySelector<HTMLButtonElement>('#findClose')!.onclick=()=>this.close()
  }

  get open(){return !this.bar.hidden}

  show(){
    this.bar.hidden=false
    this.input.focus()
    this.input.select()
    if(this.input.value)this.refresh()
  }

  close(){
    if(this.bar.hidden)return
    this.bar.hidden=true
    this.clear()
  }

  clear(){
    for(const mark of this.hits){
      const parent=mark.parentNode
      if(!parent)continue
      parent.replaceChild(document.createTextNode(mark.textContent??''),mark)
      parent.normalize()
    }
    this.hits=[]
    this.index=-1
    this.count.textContent='0 / 0'
  }

  refresh(){
    this.clear()
    const query=this.input.value.trim().toLowerCase()
    if(!query)return
    const walker=document.createTreeWalker(this.container,NodeFilter.SHOW_TEXT,{
      acceptNode(node){
        const parent=node.parentElement
        if(!parent||parent.closest('.actions,.codebar,button'))return NodeFilter.FILTER_REJECT
        return node.nodeValue&&node.nodeValue.toLowerCase().includes(query)
          ?NodeFilter.FILTER_ACCEPT
          :NodeFilter.FILTER_SKIP
      }
    })
    const textNodes:Text[]=[]
    while(walker.nextNode())textNodes.push(walker.currentNode as Text)
    for(const node of textNodes){
      const raw=node.nodeValue??''
      const lower=raw.toLowerCase()
      const frag=document.createDocumentFragment()
      let cursor=0
      let at=lower.indexOf(query,cursor)
      while(at>=0){
        if(at>cursor)frag.append(document.createTextNode(raw.slice(cursor,at)))
        const mark=document.createElement('mark')
        mark.className='find-hit'
        mark.textContent=raw.slice(at,at+query.length)
        frag.append(mark)
        this.hits.push(mark)
        cursor=at+query.length
        at=lower.indexOf(query,cursor)
      }
      if(cursor<raw.length)frag.append(document.createTextNode(raw.slice(cursor)))
      node.parentNode?.replaceChild(frag,node)
    }
    if(this.hits.length){
      this.index=0
      this.highlightCurrent()
    }else{
      this.count.textContent='0 / 0'
    }
  }

  step(delta:number){
    if(!this.hits.length)return
    this.index=(this.index+delta+this.hits.length)%this.hits.length
    this.highlightCurrent()
  }

  private highlightCurrent(){
    this.hits.forEach((h,i)=>h.classList.toggle('current',i===this.index))
    const active=this.hits[this.index]
    const details=active?.closest('details')
    if(details)details.open=true
    const thought=active?.closest('.thought')
    if(thought)thought.classList.add('open')
    active?.scrollIntoView?.({block:'center',behavior:'smooth'})
    this.count.textContent=`${this.index+1} / ${this.hits.length}`
  }
}
