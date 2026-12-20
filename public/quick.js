'use strict'
const port=new BroadcastChannel(window.__pumiceQuick)
const input=document.querySelector('textarea')
const messages=document.querySelector('main')
const notice=document.querySelector('#notice')
const send=document.querySelector('#send')
const clear=document.querySelector('#clear')
let active=false,pending=false,reply
const post=(action,text)=>port.postMessage({action,text})
function append(role,text){
  const row=document.createElement('article')
  row.className=role
  row.textContent=text
  messages.append(row)
  messages.scrollTop=messages.scrollHeight
  return row
}
function controls(){
  clear.disabled=active||pending
  send.disabled=pending||(!active&&!input.value.trim())
  send.textContent=active?'Stop':'Send'
}
port.onmessage=({data})=>{
  if(data.history){
    messages.replaceChildren()
    reply=undefined
    for(const turn of data.history)reply=append(turn.role,turn.text)
    if(reply?.className!=='assistant')reply=undefined
    input.value=data.draft
    notice.textContent=''
  }
  if('model' in data){
    active=data.active
    document.querySelector('#model').textContent=data.model||'No model loaded'
  }
  if(data.accepted){
    pending=false
    input.value=''
    append('user',data.accepted)
    reply=append('assistant','')
    notice.textContent='Generating...'
  }
  if('reply' in data){
    reply??=append('assistant','')
    const follow=messages.scrollHeight-messages.scrollTop-messages.clientHeight<48
    reply.textContent=data.reply
    notice.textContent=data.notice||(data.thinking?'Thinking...':'')
    if(follow)messages.scrollTop=messages.scrollHeight
  }
  if(data.error){pending=false;notice.textContent=data.error}
  controls()
}
input.oninput=()=>{post('draft',input.value);controls()}
input.onkeydown=e=>{
  if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){
    e.preventDefault()
    if(!active)send.click()
  }
}
send.onclick=()=>{
  if(active)post('stop')
  else{pending=true;controls();post('send',input.value)}
  input.focus()
}
clear.onclick=()=>{post('clear');input.focus()}
window.addEventListener('focus',()=>input.focus())
post('ready')
