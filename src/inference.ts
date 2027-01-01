import {outsideAgent} from './agents'
import {state} from './state'
import {prefillRate,kvCache} from './kvCache'
import {Channel,invoke} from './ipc'
import {gauge,lockEngine,running,report,clearReport} from './engine'
import {
  autoCompactThreshold,compactionRequest,compactionTranscript,compactSplit,
  contextLimit,estimate,imageReserve,limit,makeRequest,modelLabel,oldToolResults,noteBatches,keepNotes,toolNotesPrompt,replyBudget,stepThinkingBudget,ThinkLoopGuard,trimThoughts,trimToolResults,Trace,
  type Chat,type Compaction,type Sampling,type ToolStep,type Turn
} from './protocol'
import {AgentController,claimsFileChange,verifiedPaths,extractFallbackToolCalls,ToolCallAccumulator,type ToolCallSpec} from './agent'
import {branchStats,resetTreeToTurns} from './tree'
import {toast} from './notify'

const get=(id:string)=>document.getElementById(id)!
const speed=get('speed'),latency=get('latency'),usage=get('usage')
const answer=get('answer') as HTMLButtonElement
const stop=get('stop') as HTMLButtonElement
const pauseBtn=get('agentPause') as HTMLButtonElement
type Run={
  quick?:boolean,id:string,session:string,stopped:boolean,steered:boolean,streaming:boolean,
  done:Promise<void>,resolve:()=>void,agent?:AgentController
}
let current:Run|null=null
export const busy=()=>!!current
export const quickBusy=()=>!!current?.quick
let shownTotal:number|undefined,shownPrefix=''
function showUsage(total?:number,prefix=''){
  shownTotal=total;shownPrefix=prefix
  usage.textContent=prefix+(total?.toLocaleString('en-US')??'—')+' / '+(limit%1024===0?limit/1024+'K':limit.toLocaleString('en-US'))
  gauge(usage,(total??0)/limit)
}
export function metrics(turn?:Turn,totalOverride?:number){
  const total=totalOverride??turn?.total
  speed.textContent=(turn?.speed?turn.speed.toFixed(1):'—')+' tok/s'
  latency.textContent='TTFT '+(turn?.ttft!==undefined?(turn.ttft/1000).toFixed(2)+'s':'—')
  showUsage(total)
}
export function cancel(){
  const run=current
  if(!run)return
  run.stopped=true
  stop.disabled=true
  run.agent?.cancel()
  void invoke('tool_cancel',{runId:run.id}).catch(()=>{})
  if(run.streaming)void invoke('stop',{id:run.id}).catch(report)
}
export function togglePause(){
  const ctl=current?.agent
  if(!ctl)return
  if(ctl.paused)ctl.resume()
  else ctl.pause()
}
export async function interruptForSteer(){
  const run=current
  if(!run)return false
  run.steered=true
  run.stopped=true
  stop.disabled=true
  run.agent?.cancel()
  void invoke('tool_cancel',{runId:run.id}).catch(()=>{})
  if(run.streaming)void invoke('stop',{id:run.id}).catch(report)
  await run.done
  return true
}
stop.onclick=cancel
pauseBtn.onclick=togglePause
answer.onclick=async()=>{
  if(!current)return
  answer.disabled=true
  try{await invoke('proxy',{path:'/v1/answer_now',body:{session_id:current.session}})}
  catch(e){answer.disabled=false;report(e)}
}

export type ToolExecOutcome={
  status:ToolStep['status'],output?:string,error?:string,server?:string
}
export type AgentOptions={
  maxSteps:number
  tools:Record<string,unknown>[]
  onStepStatus?:(text:string)=>void
  runTool:(call:ToolCallSpec,runId:string)=>Promise<ToolExecOutcome>
}
export type FinishResult={prefillAt?:number,prefillRate?:number,completed:boolean,errored:boolean,steered:boolean,turn:Turn}
type Hooks={
  quick?:boolean,
  begin:(turn:Turn)=>void,paint:()=>void,progress:()=>void,finish:(result:FinishResult)=>void
}
export async function generate(
  chat:Chat,effort:string,sampling:Sampling,cap:number,hooks:Hooks,extraSystem?:string,agent?:AgentOptions
){
  const engine=running()
  if(!engine || current)return
  // Hermes runs its own tool loop, so Pumice's agent stays out of the way.
  const via=hooks.quick?undefined:outsideAgent()
  if(via)agent=undefined
  let resolveDone!:()=>void
  const donePromise=new Promise<void>(r=>{resolveDone=r})
  const controller=agent?new AgentController(()=>{
    pauseBtn.textContent=controller!.paused?'Resume':'Pause'
    agent.onStepStatus?.(controller!.paused?'Paused (click Resume)':'')
  }):undefined
  const run:Run={quick:hooks.quick,id:crypto.randomUUID(),session:chat.id,stopped:false,steered:false,streaming:false,done:donePromise,resolve:resolveDone,agent:controller}
  current=run
  const turn:Turn={role:'assistant',text:'',model:via?via.name:modelLabel(engine.model),outside:!!via}
  const trace=new Trace(turn)
  let timer=0
  let begun=false
  let errored=false
  let prefillAt:number|undefined,rate:number|undefined
  let first=0,thinkStart=0,chunks=0,count=0
  const shown=[shownTotal,shownPrefix] as const
  let done=false,finished=false,receivedUsage=false
  const baseBody=makeRequest(chat,engine.model,engine.basalt,effort,sampling,extraSystem)
  const loopMessages=[...(baseBody.messages as Record<string,unknown>[])]
  const maxSteps=agent&&agent.tools.length?Math.max(1,agent.maxSteps):1
  lockEngine(true)
  if(!hooks.quick){
    get('send').hidden=true
    stop.hidden=false
    stop.disabled=false
    pauseBtn.hidden=!(agent&&agent.tools.length)
    pauseBtn.textContent='Pause'
    answer.disabled=false
    metrics()
    usage.textContent='Counting…'
  }
  try{
    const images=imageReserve(chat)
    count=estimate(chat)+Math.ceil((extraSystem?.length??0)/3.5)
    let exact=false
    if(images&&engine.vision===false)throw Error('This model cannot accept images.')
    if(engine.count??engine.basalt){
      try{
        count=await invoke<number>('count',{body:baseBody})+images
        exact=!images
      }catch(e){
        if(!images&&engine.basalt&&!/404|405|unsupported/i.test(String(e)))throw e
        report('Prompt count unavailable. Using an estimate.')
      }
    }
    if(run.stopped)return
    if(!hooks.quick)showUsage(count,exact?'':'~')
    const maxTokens=replyBudget(count,cap)
    hooks.begin(turn)
    begun=true
    if(!hooks.quick)clearReport()
    const started=performance.now()
    const paint=()=>{
      if(document.hidden)return
      const now=performance.now()
      if(thinkStart&&!turn.text)turn.thinkingMs=now-thinkStart
      // Another agent's replies arrive in bursts between tool calls, so a tok/s figure would mislead.
      if(!receivedUsage && first && !via){
        const seconds=(now-first)/1000
        if(seconds>0.1)speed.textContent='~'+(Math.max(0,chunks-1)/seconds).toFixed(1)+' tok/s'
        showUsage(count+chunks,'~')
      }
      answer.hidden=!(engine.basalt&&turn.thought&&!turn.text&&!run.stopped)
      if(!document.hidden)hooks.paint()
    }
    if(!hooks.quick)timer=window.setInterval(paint,100)

    // Reserve one final response after the last permitted tool round.
    const request=chat.turns.at(-1)?.text??''
    const fileTools=agent?.tools.filter(t=>['fs_list','fs_read','fs_search','fs_write','edit_file'].includes((t.function as {name:string}).name))??[]
    const canWrite=fileTools.some(t=>['fs_write','edit_file'].includes((t.function as {name:string}).name))
    let recovering=false
    let rounds=agent?maxSteps+1:1
    let turnThoughtTokens=0
    for(let stepIdx=1;stepIdx<=rounds;stepIdx++){
      if(controller && !(await controller.waitIfPaused()))break
      if(run.stopped)break
      if(agent)agent.onStepStatus?.(stepIdx===rounds?'Finishing':`Tool use ${stepIdx-(recovering?1:0)} of ${maxSteps}`)
      const before=turn.text
      const offeredTools=recovering?fileTools:agent?.tools??[]
      const callAcc=new ToolCallAccumulator()
      const stepTurn:Turn={role:'assistant',text:''}
      const stepTrace=stepIdx===1?trace:new Trace(stepTurn)
      const loopGuard=new ThinkLoopGuard()
      let autoAnswered=false
      let stepThoughtLen=0,stepTextLen=0,stepThoughtSep=false
      let stepReasoningTokens:number|undefined
      done=false;finished=false
      const said=loopMessages.filter(m=>m.role==='user'||m.role==='assistant')
      const thinkCap=stepThinkingBudget(effort,stepIdx,turnThoughtTokens)
      const baseTemplateKwargs=(baseBody.chat_template_kwargs as Record<string,unknown>|undefined)
      const stepTemplateKwargs=agent&&offeredTools.length&&effort!=='Off'
        ?{...baseTemplateKwargs,preserve_reasoning:true,preserve_thinking:true}
        :baseTemplateKwargs
      const reqBody=via?(via.id==='hermes'?{hermes:true,messages:said}:{agent:via.id,cwd:state.workspaceDir,messages:said}):{
        ...baseBody,
        messages:loopMessages,
        ...(stepTemplateKwargs?{chat_template_kwargs:stepTemplateKwargs}:{}),
        ...(thinkCap?{reasoning_budget_tokens:thinkCap}:{}),
        ...(offeredTools.length?{tools:offeredTools,tool_choice:stepIdx===rounds?'none':'auto'}:{})
      }
      let stepBudget=maxTokens
      if(stepIdx>1){
        const additional=loopMessages.slice(baseBody.messages.length)
        let prompt=count+Math.ceil(JSON.stringify(additional).length/3)
        if(engine.count??engine.basalt){
          try{prompt=await invoke<number>('count',{body:reqBody})+images}catch{}
        }
        prompt-=trimThoughts(loopMessages,prompt)
        const old=oldToolResults(loopMessages,prompt)
        if(old.length){
          agent?.onStepStatus?.('Summarising older results')
          for(const {batch,sources,transcript} of noteBatches(loopMessages,old,request)){
            try{keepNotes(batch,sources,await streamSummary(run,transcript,engine.model,engine.basalt,()=>{},toolNotesPrompt))}
            catch{trimToolResults(loopMessages,prompt)}
            if(run.stopped)break
          }
          if(run.stopped)break
          agent?.onStepStatus?.(`Tool use ${stepIdx} of ${maxSteps}`)
          prompt=count+Math.ceil(JSON.stringify(loopMessages.slice(baseBody.messages.length)).length/3)
          if(engine.count??engine.basalt){
            try{prompt=await invoke<number>('count',{body:reqBody})+images}catch{}
          }
        }
        stepBudget=replyBudget(prompt,cap)
      }
      run.streaming=true
      await new Promise<void>((resolve,reject)=>{
        const channel=new Channel<string>()
        channel.onmessage=raw=>{
          if(run!==current)return
          if(raw===''){resolve();return}
          if(run.stopped)return
          if(raw==='[DONE]'){done=true;return}
          try{
            const event=JSON.parse(raw)
            if(event.error)throw Error(event.error.message??String(event.error))
            const choice=event.choices?.[0]
            if(choice?.finish_reason){
              finished=true
              if(choice.finish_reason==='length')turn.notice='Output limit reached.'
            }
            const delta=choice?.delta
            if(Array.isArray(delta?.tool_calls))callAcc.feed(delta.tool_calls)
            const reasoning=delta?.reasoning_content||delta?.reasoning||''
            const text=delta?.content||''
            const now=performance.now()
            // A first step of only tool calls still counts, so approval waits stay out of TTFT.
            if(turn.ttft===undefined&&(text||reasoning||delta?.tool_calls)){turn.ttft=now-started;if(!hooks.quick)latency.textContent='TTFT '+(turn.ttft/1000).toFixed(2)+'s'}
            if(text||reasoning){
              if(!first){prefillAt=Date.now();first=now}
              chunks++
              const hadText=!!turn.text
              stepTrace.feed(text,reasoning)
              const activeTurn=stepIdx===1?turn:stepTurn
              const newThought=(activeTurn.thought??'').slice(stepThoughtLen)
              stepThoughtLen=(activeTurn.thought??'').length
              const newText=activeTurn.text.slice(stepTextLen)
              stepTextLen=activeTurn.text.length
              if(stepIdx>1){
                if(newThought){
                  if(turn.thought&&!stepThoughtSep){turn.thought+='\n\n';stepThoughtSep=true}
                  turn.thought=(turn.thought??'')+newThought
                }
                if(newText)turn.text+=newText
              }
              if(engine.basalt&&!autoAnswered&&!activeTurn.text&&newThought&&loopGuard.feed(newThought)){
                autoAnswered=true
                void invoke('proxy',{path:'/v1/answer_now',body:{session_id:run.session}}).catch(()=>{})
              }
              if(turn.thought&&!thinkStart)thinkStart=first
              if(thinkStart&&!hadText)turn.thinkingMs=now-thinkStart
              hooks.progress()
            }
            const usageInfo=event.usage
            if(usageInfo){
              receivedUsage=true
              turn.total=usageInfo.total_tokens??(usageInfo.prompt_tokens+usageInfo.completion_tokens)
              const reasoningTokens=usageInfo.completion_tokens_details?.reasoning_tokens
              if(typeof reasoningTokens==='number'){
                stepReasoningTokens=reasoningTokens
                turn.thoughtTokens=(stepIdx===1?0:turnThoughtTokens)+reasoningTokens
              }
              if(first && now>first)turn.speed??=Math.max(0,usageInfo.completion_tokens-1)*1000/(now-first)
            }
            rate=prefillRate(event.timings)??rate
            if(rate||event.usage?.prompt_tokens)prefillAt??=Date.now()
            if(event.timings?.predicted_per_second)turn.speed=event.timings.predicted_per_second
          }catch(e){
            void invoke('stop',{id:run.id}).catch(report)
            reject(e)
          }
        }
        const send=async(tokens:number,pipe:Channel<string>)=>{
          await invoke('stream',{body:{...reqBody,max_tokens:tokens},id:run.id,channel:pipe})
        }
        send(stepBudget,channel).catch(async error=>{
          const allowed=contextLimit(error)
          if(run.stopped){resolve();return}
          if(chunks||allowed===null||allowed<1||allowed>=stepBudget)throw error
          const retry=new Channel<string>()
          retry.onmessage=channel.onmessage
          await send(allowed,retry)
        }).catch(reject)
      })
      run.streaming=false
      stepTrace.finish()
      if(stepIdx>1){
        const tailThought=(stepTurn.thought??'').slice(stepThoughtLen)
        const tailText=stepTurn.text.slice(stepTextLen)
        if(tailThought){
          if(turn.thought&&!stepThoughtSep){turn.thought+='\n\n';stepThoughtSep=true}
          turn.thought=(turn.thought??'')+tailThought
        }
        if(tailText)turn.text+=tailText
      }
      if(run.stopped)break
      if(!done && !finished)throw Error('Stream disconnected before completion.')

      const {text:stepText,thought:stepThought}=stepIdx===1?turn:stepTurn
      turnThoughtTokens+=stepReasoningTokens??Math.ceil((stepThought?.length??0)/3.5)
      let calls=callAcc.finish()
      if(!calls.length && agent && agent.tools.length){
        calls=extractFallbackToolCalls(stepText)
      }
      if(!agent)break
      if(!calls.length){
        const steps=turn.steps??[]
        const readOnly=steps.every(s=>s.status==='ok'&&['fs_read','fs_list','fs_search'].includes(s.name))
        if(readOnly&&claimsFileChange(request,stepText)){
          turn.text=before
          if(!recovering&&canWrite&&stepIdx<rounds){
            recovering=true
            rounds++
            loopMessages.push({role:'user',content:'No file was written. Carry out the original request with real workspace tool calls now. Use edit_file for existing text and fs_write for new files. If details are missing, ask for clarification. Do not claim success without tool results.'})
            hooks.paint()
            continue
          }
          turn.notice='No file changes verified. The model returned text without calling a write tool.'
        }
        break
      }
      if(stepIdx===rounds){
        turn.notice=`Reached the max of ${maxSteps} tool uses.`
        break
      }

      // Append assistant tool_calls turn and execute each tool through Milestone 9a gates.
      loopMessages.push({
        role:'assistant',
        content:stepText||null,
        // Without this the model forgets its own working after every tool call.
        ...(stepThought?{reasoning_content:stepThought}:{}),
        tool_calls:calls.map(c=>({id:c.id,type:'function',function:{name:c.name,arguments:c.rawArgs}}))
      })
      turn.steps??=[]
      for(const call of calls){
        if(controller && !(await controller.waitIfPaused()))break
        if(run.stopped)break
        const stepRecord:ToolStep={id:call.id,name:call.name,args:call.args,status:'running'}
        turn.steps.push(stepRecord)
        hooks.paint()
        const t0=performance.now()
        const offered=offeredTools.some(t=>(t.function as {name:string}).name===call.name)
        const outcome:ToolExecOutcome=offered?await agent.runTool(call,run.id)
          :{status:'denied',error:'This tool is unavailable for this request.'}
        stepRecord.durationMs=performance.now()-t0
        stepRecord.status=outcome.status
        stepRecord.output=outcome.output
        stepRecord.error=outcome.error
        if(outcome.server)stepRecord.server=outcome.server
        hooks.paint()
        hooks.progress()
        const toolPayload=outcome.status==='ok'
          ?(outcome.output??'{"ok":true}')
          :JSON.stringify({error:outcome.error||outcome.status})
        loopMessages.push({role:'tool',tool_call_id:call.id,content:toolPayload.slice(0,12000)})
      }
      if(run.stopped)break
      if(turn.text && !turn.text.endsWith('\n'))turn.text+='\n\n'
    }

    const paths=verifiedPaths(turn.steps??[])
    if(paths.length)turn.notice=[turn.notice,'Verified on disk: '+paths.join(', ')].filter(Boolean).join(' ')
    else if(!turn.notice&&turn.steps?.some(s=>s.name==='edit_file'||s.name==='fs_write'))turn.notice='No file write verified. Check the tool results above.'
    if(!run.stopped&&!turn.notice&&!turn.text&&!turn.thought&&!(turn.steps?.length))turn.notice='No text returned.'
    if(agent&&!run.stopped&&!turn.notice&&!turn.steps?.length)turn.notice='No tools ran. This reply made no changes.'
  }catch(e){
    errored=true
    const allowed=contextLimit(e)
    const message=allowed===null?String(e):allowed>0
      ?'Context limit reached. Set Max output to '+allowed.toLocaleString('en-US')+' tokens or less, or shorten the prompt.'
      :'Context full. Remove attachments, shorten the prompt, or start a new chat.'
    if(begun||hooks.quick)turn.notice=message
    else report(message)
  }finally{
    clearInterval(timer)
    trace.finish()
    agent?.onStepStatus?.('')
    if(run.steered){turn.steered=true;turn.notice='Steered'}
    else if(run.stopped)turn.notice='Stopped'
    if(begun&&!hooks.quick){
      if(!receivedUsage){
        // chat holds the prompt only; the reply streams into turn.
        turn.total=count+chunks
        if(first&&!via)turn.speed=Math.max(0,chunks-1)*1000/Math.max(1,performance.now()-first)
      }
      metrics(turn)
      if(!receivedUsage){usage.prepend('~');speed.prepend('~')}
    }
    // A prompt rejected before the reply began leaves the conversation as it was.
    if(!begun&&!hooks.quick)showUsage(...shown)
    if(!hooks.quick){
      answer.hidden=stop.hidden=pauseBtn.hidden=true
      get('send').hidden=false
    }
    current=null
    lockEngine(false)
    hooks.finish({prefillAt,prefillRate:rate,completed:begun&&!run.stopped&&!errored,errored,steered:run.steered,turn})
    run.resolve()
  }
}

async function measureChatTokens(chat:Chat,model:string,basalt:boolean){
  const fallback=chat.turns.at(-1)?.total??estimate(chat)
  if(!basalt)return fallback
  try{
    const body=makeRequest(chat,model,true,'Off',{temperature:0.7,topP:0.8,topK:20})
    return await invoke<number>('count',{body})+imageReserve(chat)
  }catch{
    return fallback
  }
}

async function streamSummary(run:Run,transcript:string,model:string,basalt:boolean,onChunk:(tokens:number)=>void,system?:string){
  const maxSummary=4096
  const body=compactionRequest(transcript,model,maxSummary,system)
  let promptTokens=Math.ceil((transcript.length+body.messages[0].content.length)/3.5)+40
  if(basalt){
    try{promptTokens=await invoke<number>('count',{body})}catch{}
  }
  const budget=Math.min(maxSummary,Math.max(512,limit-promptTokens-256))
  if(promptTokens+budget>=limit-64)throw Error('Transcript exceeds single-pass compaction budget.')
  const sink:Turn={role:'assistant',text:''}
  const trace=new Trace(sink)
  let chunks=0,done=false,finished=false
  run.streaming=true
  try{
    await new Promise<void>((resolve,reject)=>{
      const channel=new Channel<string>()
      channel.onmessage=raw=>{
        if(run!==current)return
        if(raw===''){resolve();return}
        if(run.stopped)return
        if(raw==='[DONE]'){done=true;return}
        try{
          const event=JSON.parse(raw)
          if(event.error)throw Error(event.error.message??String(event.error))
          const choice=event.choices?.[0]
          if(event.choices?.length)kvCache.invalidate()
          if(choice?.finish_reason==='length')throw Error('Summary hit the output limit. History preserved.')
          if(choice?.finish_reason)finished=true
          const delta=choice?.delta
          const text=delta?.content||''
          const reasoning=delta?.reasoning_content||delta?.reasoning||''
          if(text||reasoning){
            chunks++
            trace.feed(text,reasoning)
            onChunk(chunks)
          }
        }catch(e){
          void invoke('stop',{id:run.id}).catch(report)
          reject(e)
        }
      }
      const send=async(tokens:number,pipe:Channel<string>)=>{
        await invoke('stream',{body:{...body,max_tokens:tokens},id:run.id,channel:pipe})
      }
      send(budget,channel).catch(async error=>{
        const allowed=contextLimit(error)
        if(run.stopped){resolve();return}
        if(chunks||allowed===null||allowed<256||allowed>=budget)throw error
        const retry=new Channel<string>()
        retry.onmessage=channel.onmessage
        await send(allowed,retry)
      }).catch(reject)
    })
  }finally{
    run.streaming=false
  }
  trace.finish()
  if(run.stopped)throw Error('Compaction cancelled. History preserved.')
  if(!done&&!finished)throw Error('Compaction stream disconnected. History preserved.')
  const summary=sink.text.trim()
  if(!summary)throw Error('Model returned an empty compaction summary. History preserved.')
  return summary
}

export async function compact(
  chat:Chat,
  opts:{auto:boolean,onProgress:(status:string)=>void}
):Promise<Compaction>{
  const engine=running()
  if(!engine)throw Error('Load a model before compacting context.')
  if(current)throw Error('Wait for the current request to finish.')
  const splitAt=compactSplit(chat.turns)
  if(!splitAt)throw Error('Need at least two exchanges before compacting context.')
  let resolveDone!:()=>void
  const donePromise=new Promise<void>(r=>{resolveDone=r})
  const run:Run={id:crypto.randomUUID(),session:chat.id+':compact',stopped:false,steered:false,streaming:false,done:donePromise,resolve:resolveDone}
  current=run
  lockEngine(true)
  get('send').hidden=true
  stop.hidden=false
  stop.disabled=false
  answer.hidden=true
  try{
    const older=chat.turns.slice(0,splitAt).filter(turn=>!turn.pinned)
    const retained=chat.turns.filter((turn,i)=>i>=splitAt||turn.pinned)
    opts.onProgress(`Measuring context (${older.length} older turns)…`)
    const beforeTokens=await measureChatTokens(chat,engine.model,engine.basalt)
    if(run.stopped)throw Error('Compaction cancelled. History preserved.')

    // Summarize older turns; split in two sequential passes if older history is near the full window.
    let summary=''
    const fullTranscript=compactionTranscript(older,chat.summary)
    const estTokens=Math.ceil(fullTranscript.length/3.5)+600
    if(estTokens>limit-10240 && older.length>=4){
      const mid=Math.floor(older.length/2)
      const part1=compactionTranscript(older.slice(0,mid),chat.summary)
      opts.onProgress(`Compacting part 1/2 (${mid} turns)…`)
      const intermediate=await streamSummary(run,part1,engine.model,engine.basalt,n=>{
        opts.onProgress(`Compacting part 1/2 (~${n} tok)…`)
      })
      const part2=compactionTranscript(older.slice(mid),intermediate)
      opts.onProgress(`Compacting part 2/2 (${older.length-mid} turns)…`)
      summary=await streamSummary(run,part2,engine.model,engine.basalt,n=>{
        opts.onProgress(`Compacting part 2/2 (~${n} tok)…`)
      })
    }else{
      opts.onProgress(`Compacting ${older.length} turns…`)
      summary=await streamSummary(run,fullTranscript,engine.model,engine.basalt,n=>{
        opts.onProgress(`Compacting ${older.length} turns (~${n} tok)…`)
      })
    }

    const now=new Date().toISOString()
    let archivePath:string|undefined
    if(!chat.temp){
      opts.onProgress('Archiving original turns…')
      archivePath=await invoke<string>('archive_compaction',{
        chatId:chat.id,
        archive:{
          format:'pumice-compaction-archive-v1',
          archivedAt:now,
          auto:opts.auto,
          chatId:chat.id,
          chatTitle:chat.title??'',
          model:modelLabel(engine.model),
          beforeTokens,
          system:chat.system??null,
          priorSummary:chat.summary??null,
          archivedTurns:chat.turns,
          // Compaction drops inactive branches from the chat, so keep every message here.
          ...(branchStats(chat).hasBranches?{tree:{nodes:chat.nodes,rootIds:chat.rootIds,activeChild:chat.activeChild,leafId:chat.leafId}}:{}),
          splitAt
        }
      })
    }

    const candidate:Chat={...chat,summary,turns:retained}
    opts.onProgress('Measuring compacted context…')
    const afterTokens=await measureChatTokens(candidate,engine.model,engine.basalt)

    if(run.stopped)throw Error('Compaction cancelled. History preserved.')
    // Commit only after summary + local archive succeeded. Original system prompt stays untouched.
    const record:Compaction={
      at:now,
      archivedTurns:(chat.compaction?.archivedTurns??0)+older.length,
      beforeTokens,
      afterTokens,
      archivePath,
      model:modelLabel(engine.model)
    }
    chat.summary=summary
    chat.compaction=record
    resetTreeToTurns(chat,retained)

    if(engine.basalt){
      opts.onProgress('Trimming Basalt cache…')
      try{await invoke('proxy',{path:'/v1/trim',body:{}})}
      catch(e){
        toast('Engine cache not trimmed',/HTTP 409/.test(String(e))
          ?'The engine is busy. Your chat is compacted, and the engine trims itself if memory runs low.'
          :'Your chat is compacted, but the engine kept its old cache. '+e,'warn')
      }
    }
    metrics(chat.turns.at(-1),afterTokens)
    return record
  }finally{
    answer.hidden=stop.hidden=true
    get('send').hidden=false
    current=null
    lockEngine(false)
    run.resolve()
  }
}

export function shouldAutoCompact(chat:Chat,turn:Turn,enabled:boolean){
  if(!enabled)return false
  const total=turn.total??estimate(chat)
  return total>=autoCompactThreshold && compactSplit(chat.turns)>0
}
