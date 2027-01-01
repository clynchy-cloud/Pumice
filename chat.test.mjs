import {JSDOM} from 'jsdom'
import {readFileSync} from 'node:fs'
import assert from 'node:assert/strict'
import {setTimeout as wait} from 'node:timers/promises'
import {
  setContext,Trace,modelLabel,makeRequest,estimate,imageReserve,contextLimit,replyBudget,
  compactSplit,compactionTranscript,compactionRequest,buildPreviewDoc,
  isHtmlCode,formatChatMarkdown,formatChatJson,autoCompactThreshold
} from './src/protocol.ts'
import {activePath,appendNode,branchStats,deleteNode,ensureTree,pruneBranch,siblingInfo,switchSibling} from './src/tree.ts'
import {extractVars,interpolatePrompt} from './src/prompts.ts'
import {activeSkillInstructions,extensionPrompts,parseSkillMarkdown} from './src/extensions.ts'
import {buildRagUserContext,buildStaticKnowledgeSystem,MAX_RAG_TOKENS,selectChatMemories} from './src/knowledge.ts'
import {applyAcceptedHunks,buildSandboxRunDoc,computeHunks,extractFileChanges} from './src/workspace.ts'
import {trimThoughts,trimToolResults,oldToolResults,noteBatches,keepNotes,quoteDraft} from './src/protocol.ts'
if(quoteDraft('','a\nb ')!=='> a\n> b\n\n'||quoteDraft('hi ','x')!=='hi\n\n> x\n\n')throw Error('quoteDraft')
import {DEFAULT_PERMISSIONS,evaluatePermission,isLikelyMutatingMcpTool} from './src/tools.ts'
import {AgentController,buildOpenAiTools,extractFallbackToolCalls,parseMcpToolName,ToolCallAccumulator} from './src/agent.ts'

import {KvCache,prefixHash,prefillLabel,prefillRate} from './src/kvCache.ts'

{
  const cache=new KvCache()
  const a={id:'a',engine:'local:42',model:'m',hash:prefixHash(['system','skill'])}
  const view={...a,tokens:16000,streaming:false}
  assert.equal(cache.notice({...view,tokens:15999}),undefined)
  assert.equal(cache.notice({...view,streaming:true}),undefined)
  assert.equal(cache.notice(view).label,'~16K tokens')
  assert.equal(prefillRate({prompt_n:12000,prompt_ms:2000}),6000)
  assert.equal(prefillRate({prompt_n:100,prompt_ms:0}),undefined)
  assert.equal(prefillRate({predicted_per_second:32}),undefined)
  assert.equal(prefillLabel(84000,6000),'~84K tokens · est. ~14s prefill')
  assert.equal(prefillLabel(84000,Infinity),'~84K tokens')
  cache.record(a,6000,Date.now()-86_400_000)
  assert.equal(cache.notice(view),undefined)
  assert.ok(cache.notice({...view,engine:'local:43'}))
  assert.equal(cache.notice({...view,model:'other'}).label,'~16K tokens')
  assert.ok(cache.notice({...view,hash:prefixHash(['changed','skill'])}))
  assert.ok(cache.notice({...view,hash:prefixHash(['system','new skill'])}))
  assert.equal(cache.notice(view),undefined)
  cache.record({...a,id:'b'})
  cache.notice(view).dismiss()
  assert.equal(cache.notice(view),undefined)
  assert.ok(cache.notice({...view,id:'c'}))
  assert.ok(cache.notice({...view,engine:'local:44'}))
  cache.record(a)
  assert.equal(cache.notice(view),undefined)
  cache.record({...a,id:'b'})
  assert.ok(cache.notice(view))
}
setContext(8192)
assert.equal(replyBudget(7999,16384),129)
assert.equal(autoCompactThreshold,7372)
setContext()
assert.equal(autoCompactThreshold,117964)
const longChat={id:'long',turns:Array.from({length:10000},(_,i)=>({role:i%2?'assistant':'user',text:String(i)}))}
ensureTree(longChat)
const pathStart=performance.now()
assert.equal(activePath(longChat).length,10000)
console.log('10,000-turn active path (ms)',(performance.now()-pathStart).toFixed(1))


const files=[{name:'diagram.png',data:'data:image/png;base64,YQ==',image:true},{name:'example.ts',data:'let x=1',image:false}]
const example={id:'x',turns:[{role:'user',text:'Explain',files}]}
const localId='D:\\weights\\Qwen3.5-0.8B-Q4_K_M.gguf'
assert.equal(modelLabel(localId),'Qwen3.5-0.8B-Q4_K_M')
assert.equal(modelLabel('/models/example.GGUF'),'example')
assert.equal(modelLabel('org/alias'),'org/alias')
const direct=makeRequest(example,localId,false,'Off',{temperature:.7,topP:.8,topK:20})
assert.equal(direct.model,localId)
{
  const requestWith=options=>makeRequest(example,localId,false,'Off',{temperature:.7,topP:.8,topK:20,...options})
  for(const key of ['min_p','repeat_penalty','seed','stop'])assert.ok(!(key in direct))
  assert.deepEqual(requestWith({minP:0,repeatPenalty:0,seed:0.5,stop:[]}),direct)
  assert.deepEqual(requestWith({minP:1.01,repeatPenalty:2.1,seed:null,stop:[' ']}),direct)
  assert.deepEqual(requestWith({minP:.05,repeatPenalty:1.1,seed:0,stop:['a,b',' c\nd','extra']}),
    {...direct,min_p:.05,repeat_penalty:1.1,seed:0,stop:['a','b','c','d']})
}
assert.deepEqual(direct.chat_template_kwargs,{enable_thinking:false})
const request=makeRequest(example,'strata-runtime',false,'Off',{temperature:.7,topP:.8,topK:20})
assert.equal(request.reasoning_effort,'none')
assert.equal(request.chat_template_kwargs.enable_thinking,false)
assert.equal(request.messages[0].content[0].image_url.url,files[0].data)
assert.ok(request.messages[0].content[1].text.includes('let x=1'))
assert.ok(!('session_id' in request))
assert.equal(imageReserve(example),2048)
assert.equal(imageReserve({...example,turns:[...example.turns,...example.turns]}),4096)
assert.ok(estimate(example)>2048)
const large={id:'large',system:'Stable prompt',turns:[{role:'user',text:'a'.repeat(430000),files}]}
const serialize=()=>makeRequest(large,'local',true,'Off',{temperature:.7,topP:.8,topK:20})
const first=serialize()
large.turns.push({role:'assistant',text:'OK'},{role:'user',text:'More'})
assert.equal(serialize().session_id,'large')
assert.equal(JSON.stringify(serialize().messages.slice(0,first.messages.length)),JSON.stringify(first.messages))
assert.ok(estimate(large)>117964 && estimate(large)<131008)
assert.equal(replyBudget(estimate(large),32768),131008-estimate(large))
const rejection='Engine HTTP 400 Bad Request: request exceeds the context window: prompt (712 tokens) + max tokens (130975) exceeds the context (131072); requests are never truncated. Send a smaller max_tokens (at most 130352 here)'
assert.equal(contextLimit(rejection),130352)
assert.equal(contextLimit('Engine HTTP 400 Bad Request: unsupported image'),null)
assert.equal(replyBudget(97+imageReserve(example),undefined),16384)
assert.equal(replyBudget(130900,32768),108)
assert.equal(replyBudget(1000,100000),100000)
assert.equal(replyBudget(1000,1e7),130008)
assert.throws(()=>replyBudget(131008,32768),/Context full/)
assert.equal(autoCompactThreshold,117964)
// Compaction unit checks
assert.equal(compactSplit([{role:'user',text:'a'},{role:'assistant',text:'b'}]),0)
const sixTurns=[
  {role:'user',text:'u1'},{role:'assistant',text:'a1'},
  {role:'user',text:'u2'},{role:'assistant',text:'a2'},
  {role:'user',text:'u3'},{role:'assistant',text:'a3'}
]
assert.equal(compactSplit(sixTurns),2)
const pinnedTurns=sixTurns.map(t=>({...t,pinned:true}))
assert.equal(compactSplit(pinnedTurns),0)
assert.equal(compactSplit(sixTurns.map((turn,i)=>({...turn,pinned:i<2}))),0)
pinnedTurns[4].pinned=false
assert.equal(compactSplit(pinnedTurns),0)
pinnedTurns[1].pinned=false
assert.equal(compactSplit(pinnedTurns),2)
const transcript=compactionTranscript([{role:'user',text:'check',files}],'Prior facts')
assert.ok(transcript.includes('Prior facts'))
assert.ok(transcript.includes('[Image attachment: diagram.png]'))
assert.ok(transcript.includes('let x=1'))
const cReq=compactionRequest(transcript,'fixture-model',2048)
assert.ok(!('session_id' in cReq))
const instructions=cReq.messages[0].content
for(const exact of ['Verified Facts & Exact Values','Exact User Constraints','Unresolved Items',
  'numbers','limits','versions','SHA/commit hashes','IDs','URLs','CLI flags','environment variables',
  'API endpoints','file paths','verbatim error strings','Never paraphrase, round, truncate or omit',
  'Do not invent or infer facts'])assert.ok(instructions.includes(exact),exact)
assert.equal(cReq.reasoning_effort,'none')
assert.equal(cReq.chat_template_kwargs.enable_thinking,false)
const compactedReq=makeRequest(
  {id:'c1',draft:'',files:[],system:'Keep me',summary:'Summary facts',turns:[{role:'user',text:'latest'}]},
  'fixture-model',true,'High',{temperature:1,topP:.95,topK:20}
)
assert.equal(compactedReq.messages[0].role,'system')
assert.equal(compactedReq.messages[0].content,'Keep me')
assert.equal(compactedReq.messages[1].role,'user')
assert.ok(compactedReq.messages[1].content.includes('Summary facts'))
assert.equal(compactedReq.messages[3].content,'latest')
// Preview sandbox doc & HTML detection
assert.ok(isHtmlCode('html','<div>hi</div>'))
assert.ok(isHtmlCode('svg','<svg></svg>'))
assert.ok(isHtmlCode('','<!doctype html><html></html>'))
assert.ok(!isHtmlCode('js','const x=1'))
const previewDoc=buildPreviewDoc('<!doctype html><html><head><base href="file:///C:/"><meta http-equiv="refresh" content="0;url=http://evil"></head><body><h1>Hi</h1><script>1</script></body></html>')
assert.ok(previewDoc.includes("connect-src 'none'"))
assert.ok(previewDoc.includes("base-uri 'none'"))
assert.ok(!previewDoc.includes('<base'))
assert.ok(!previewDoc.includes('http-equiv="refresh"'))
const threeDoc=buildPreviewDoc('<script type="importmap">{"imports":{"three":"https://unpkg.com/three@0.160.0/build/three.module.js"}}</script><script type="module">import {OrbitControls} from "https://cdn.jsdelivr.net/npm/three@0.160/examples/jsm/controls/OrbitControls.js"</script>')
assert.ok(threeDoc.indexOf('"three":"/lib/three.js"')<threeDoc.indexOf('<script type="importmap">{"imports":{"three":"/lib/three.js"}}'))
assert.ok(threeDoc.includes('from "/lib/addons/controls/OrbitControls.js"'))
assert.ok(!threeDoc.includes('unpkg.com')&&!threeDoc.includes('jsdelivr'))
assert.ok(buildSandboxRunDoc('index.html','<p>x</p>',{}).includes('"three/addons/":"/lib/addons/"'))
// Export formatting
const md=formatChatMarkdown({id:'c9',draft:'',files:[],system:'Sys',summary:'Older',compaction:{at:'2026-12-19T00:00:00Z',archivedTurns:4,beforeTokens:120000,afterTokens:12000,model:'fixture-model'},turns:[{role:'user',text:'Hi'},{role:'assistant',text:'Hello',model:'fixture-model',thought:'hmm',thinkingMs:1200,thoughtTokens:10,ttft:400,speed:110.5,total:500}]},'Fallback','2026-12-19T01:00:00Z')
assert.ok(md.includes('# Fallback'))
assert.ok(md.includes('Models: fixture-model'))
assert.ok(md.includes('## System Prompt'))
assert.ok(md.includes('## Compacted Context'))
assert.ok(md.includes('Reasoning (1.2s'))
const jsExport=JSON.parse(formatChatJson({id:'c9',draft:'',files:[],turns:[{role:'assistant',text:'Hi',model:'fixture-model'}]},'Title','2026-12-19T01:00:00Z'))
assert.equal(jsExport.format,'pumice-chat-v1')
assert.equal(jsExport.appVersion,JSON.parse(readFileSync('package.json','utf8')).version)
assert.deepEqual(jsExport.models,['fixture-model'])
assert.equal(jsExport.chat.title,'Title')

// Milestone 5 pure unit checks: tree branching, prompt vars, skills/plugins
const treeChat={id:'t1',draft:'',files:[],turns:[{role:'user',text:'Q1'},{role:'assistant',text:'A1'}]}
ensureTree(treeChat)
const p0=activePath(treeChat)
assert.equal(p0.length,2)
const a2=appendNode(treeChat,{role:'assistant',text:'A2'},p0[0].id)
assert.equal(siblingInfo(treeChat,a2.id).total,2)
assert.equal(treeChat.turns[1].text,'A2')
assert.equal(branchStats(treeChat).branches,2)
switchSibling(treeChat,a2.id,-1)
assert.equal(treeChat.turns[1].text,'A1')
pruneBranch(treeChat,a2.id)
assert.equal(branchStats(treeChat).branches,1)
deleteNode(treeChat,p0[0].id,true)
assert.equal(treeChat.turns.length,0)

const vars=extractVars('Fix {{bug}} in {{lang:Rust}} ({{lang}})')
assert.deepEqual(vars,[{name:'bug',defaultValue:''},{name:'lang',defaultValue:'Rust'}])
assert.equal(interpolatePrompt('Fix {{bug}} in {{lang:Rust}}',{bug:'leak'}),'Fix leak in Rust')
assert.equal(interpolatePrompt('Fix {{bug}} in {{lang:Rust}}',{bug:'leak',lang:'TS'}),'Fix leak in TS')

const parsedSkill=parseSkillMarkdown('audit.md','---\nname: sec-audit\ndescription: Security\n---\nCheck inputs.')
assert.equal(parsedSkill.name,'sec-audit')
assert.equal(parsedSkill.instructions,'Check inputs.')
const extList=[
  {id:'sec-audit',kind:'skill',name:'sec-audit',instructions:'Check inputs.',enabled:true},
  {id:'sql',kind:'plugin',name:'SQL',instructions:'Use params.',prompts:[{name:'Explain',body:'Explain {{q}}'}],enabled:true},
  {id:'off',kind:'skill',name:'Off',instructions:'Ignored',enabled:false}
]
const skillPrompt=activeSkillInstructions(extList)
assert.ok(skillPrompt.includes('Check inputs.'))
assert.ok(skillPrompt.includes('Use params.'))
assert.ok(!skillPrompt.includes('Ignored'))
// With tools off, a skill that tells the model to call a tool is left out.
const toolSkills=[...extList,{id:'chk',kind:'skill',name:'check',instructions:'Save with fs_write, then run_command.',enabled:true}]
assert.ok(activeSkillInstructions(toolSkills).includes('fs_write'))
assert.ok(!activeSkillInstructions(toolSkills,undefined,false).includes('fs_write'))
assert.ok(activeSkillInstructions(toolSkills,undefined,false).includes('Check inputs.'))
assert.equal(extensionPrompts(extList).length,1)

// Milestone 7 pure unit checks: selectable memory + RAG context
const memFixtures=[
  {id:'m1',title:'GPU',content:'Sample GPU',enabled:true},
  {id:'m2',title:'OS',content:'Windows 10 x64',enabled:true},
  {id:'m3',title:'Disabled',content:'Nope',enabled:false}
]
assert.equal(selectChatMemories(memFixtures,{id:'c',draft:'',files:[],turns:[]}).length,2)
assert.equal(selectChatMemories(memFixtures,{id:'c',draft:'',files:[],turns:[],memoryMode:'none'}).length,0)
assert.deepEqual(selectChatMemories(memFixtures,{id:'c',draft:'',files:[],turns:[],memoryMode:'custom',memoryIds:['m2']}).map(m=>m.id),['m2'])
const ragStatic=buildStaticKnowledgeSystem({
  memories:[memFixtures[0]],
  project:{id:'p1',name:'Basalt',instructions:'Keep RAM low.',docs:[]}
})
assert.ok(ragStatic.includes('Sample GPU'))
assert.ok(ragStatic.includes('Keep RAM low.'))
const ragUser=buildRagUserContext([{index:1,id:'c1',docName:'spec.pdf',source:'spec.pdf',location:'p.2',snippet:'Context is 131072.',score:0.88}])
assert.ok(ragUser.includes('[1] spec.pdf (p.2)'))
// Hard 4,096 token cap on retrieved RAG context
const hugeRag=buildRagUserContext(Array.from({length:30},(_,i)=>({index:i+1,id:'h'+i,docName:'big.md',source:'big.md',location:'L1',snippet:'X'.repeat(1200),score:0.9})))
assert.ok(hugeRag.length<=Math.floor(MAX_RAG_TOKENS*3.5)+8)

// Milestone 8 pure unit checks: line diff hunks, accept/reject individual hunks, AI change extraction, sandbox bundle
const hunks=computeHunks('a\nb\nc\nd\ne\nf\ng\nh\ni','a\nB\nc\nd\ne\nf\ng\nH\ni')
assert.equal(hunks.length,2)
hunks[0].status='accepted'
hunks[1].status='rejected'
assert.equal(applyAcceptedHunks('a\nb\nc\nd\ne\nf\ng\nh\ni',hunks),'a\nB\nc\nd\ne\nf\ng\nh\ni')
const changes=extractFileChanges('Here is the edit:\n```ts:src/app.ts\nexport const x = 2\n```\nAnd styles:\n```css\n/* file: style.css */\nbody{color:red}\n```')
assert.equal(changes.length,2)
assert.equal(changes[0].path,'src/app.ts')
assert.equal(changes[1].path,'style.css')
const sdoc=buildSandboxRunDoc('index.html','<link rel="stylesheet" href="app.css"><script src="app.js"></script>',{'app.css':'body{margin:0}','app.js':'console.log("ok")'})
assert.ok(sdoc.includes("connect-src 'none'"))
assert.ok(sdoc.includes('body{margin:0}'))
assert.ok(sdoc.includes('console.log("ok")'))

// Milestone 9a pure unit checks: permissions & destructive approval policy
assert.equal(evaluatePermission(DEFAULT_PERMISSIONS,'web_search'),'blocked')
assert.equal(evaluatePermission(DEFAULT_PERMISSIONS,'fs_read'),'run')
assert.equal(evaluatePermission(DEFAULT_PERMISSIONS,'fs_write'),'approve')
assert.equal(evaluatePermission({...DEFAULT_PERMISSIONS,fs_delete:'allow'},'fs_delete'),'approve') // destructive confirms outside Full access
assert.equal(evaluatePermission({...DEFAULT_PERMISSIONS,approvalMode:'full',run_command:'allow'},'run_command'),'run')
assert.equal(evaluatePermission({...DEFAULT_PERMISSIONS,approvalMode:'full'},'fs_write'),'approve')
assert.equal(evaluatePermission({...DEFAULT_PERMISSIONS,approvalMode:'full',readOnly:true,fs_write:'allow'},'fs_write'),'blocked')
assert.equal(evaluatePermission({...DEFAULT_PERMISSIONS,python_exec:'allow'},'python_exec'),'approve')
assert.ok(isLikelyMutatingMcpTool('delete_file'))
assert.ok(!isLikelyMutatingMcpTool('list_items'))
{
  const long='x'.repeat(2000),msgs=Array.from({length:6},()=>({role:'tool',content:long}))
  assert.equal(trimToolResults(msgs,10),false)
  const thoughts=Array.from({length:6},()=>({role:'assistant',tool_calls:[{}],reasoning_content:'x'.repeat(50)}))
  assert.equal(trimThoughts(thoughts,10),0)
  assert.equal(trimThoughts(thoughts,10**9),20)
  assert.deepEqual(thoughts.map(m=>!!m.reasoning_content),[false,false,true,true,true,true])
  assert.equal(oldToolResults(msgs,10**9).length,2)
  const six=Array.from({length:9},(_,i)=>({role:'tool',tool_call_id:'c'+i,content:long}))
  const [first,second]=noteBatches([{role:'assistant',tool_calls:[{id:'c0',function:{name:'open_page',arguments:'{"url":"https://a.test"}'}}]},...six],oldToolResults(six,10**9),'find x')
  assert.ok(first.batch.length===4&&second.batch.length===1&&first.transcript.includes('https://a.test'))
  keepNotes(first.batch,first.sources,'price 5 '.repeat(100))
  assert.equal(oldToolResults(six,10**9).length,1)
  keepNotes(second.batch,second.sources,'n'.repeat(200000))
  assert.equal(oldToolResults(six,10**9).length,2)
  assert.equal(trimToolResults(msgs,10**9),true)
  assert.ok(msgs[0].content.length<700&&msgs[1].content.length<700)
  assert.ok(msgs.slice(2).every(m=>m.content===long))
}

// Milestone 9b pure unit checks: ToolCallAccumulator, OpenAI schemas, fallback parser, AgentController pause/resume
const acc=new ToolCallAccumulator()
acc.feed([{index:0,id:'call_1',function:{name:'fs_re',arguments:'{"pa'}}])
acc.feed([{index:0,function:{name:'ad',arguments:'th":"a.ts"}'}}])
const finishedCalls=acc.finish()
assert.equal(finishedCalls.length,1)
assert.equal(finishedCalls[0].name,'fs_read')
assert.deepEqual(finishedCalls[0].args,{path:'a.ts'})
const fbCalls=extractFallbackToolCalls('Checking...\n```tool\n{"tool":"fs_list","args":{"path":""}}\n```')
assert.equal(fbCalls.length,1)
assert.equal(fbCalls[0].name,'fs_list')
assert.deepEqual(parseMcpToolName('mcp__srv1__echo'),{serverId:'srv1',toolName:'echo'})
assert.equal(evaluatePermission(DEFAULT_PERMISSIONS,'web_fetch'),'blocked')
{
  const locked={...DEFAULT_PERMISSIONS,readOnly:true}
  const server={id:'s',enabled:true,permissions:{mcp_read:'allow',mcp_write:'disabled'}}
  for(const key of ['fs_delete','fs_write','edit_file','run_command','python_exec','mcp_write']){
    assert.equal(evaluatePermission({...locked,[key]:'allow'},key,false),'blocked')
  }
  assert.equal(evaluatePermission({...locked,mcp_read:'disabled'},'mcp_read',false,server),'approve')
  assert.equal(evaluatePermission(DEFAULT_PERMISSIONS,'mcp_write',true,server),'blocked')
  const advertised=buildOpenAiTools({...locked,mcp_read:'disabled'},[
    {serverId:'s',server,name:'list',annotations:{readOnlyHint:true}},
    {serverId:'s',server,name:'get_unknown'},
    {serverId:'s',server,name:'delete',annotations:{readOnlyHint:true}},
    {serverId:'other',name:'read',annotations:{readOnlyHint:true}}
  ])
  assert.deepEqual(advertised.map(t=>t.function.name),['fs_list','fs_read','fs_search','mcp__s__list'])
}
for(const approvalMode of ['ask','auto','full']){
  const perms={...DEFAULT_PERMISSIONS,approvalMode,web_search:'allow',fs_list:'ask'}
  assert.equal(evaluatePermission(perms,'fs_read'),approvalMode==='ask'?'approve':'run')
  assert.equal(evaluatePermission(perms,'web_search'),approvalMode==='full'?'run':'approve')
  assert.equal(evaluatePermission(perms,'web_fetch'),'blocked')
  for(const key of ['fs_list','fs_write','fs_delete','python_exec','mcp_read','mcp_write']){
    assert.equal(evaluatePermission(perms,key),'approve')
  }
  assert.equal(evaluatePermission({...perms,readOnly:true},'fs_write'),'blocked')
}
const oaiTools=buildOpenAiTools(DEFAULT_PERMISSIONS,[{serverId:'s1',name:'ping'}])
for(const name of ['edit_file','run_command']){
  assert.equal(DEFAULT_PERMISSIONS[name],'ask')
  assert.equal(evaluatePermission({...DEFAULT_PERMISSIONS,approvalMode:'full',[name]:'allow'},name),'run')
  assert.ok(oaiTools.some(t=>t.function.name===name))
  assert.ok(!buildOpenAiTools({...DEFAULT_PERMISSIONS,[name]:'disabled'},[]).some(t=>t.function.name===name))
}
assert.ok(oaiTools.some(t=>t.function.name==='fs_read'))
assert.ok(!oaiTools.some(t=>t.function.name==='web_search'))
assert.ok(oaiTools.some(t=>t.function.name==='mcp__s1__ping'))
const ctl=new AgentController()
ctl.pause()
let resumed=false
const waitP=ctl.waitIfPaused().then(ok=>{resumed=ok})
await wait(5)
assert.equal(resumed,false)
ctl.resume()
await waitP
assert.equal(resumed,true)
const source='<think>trace</think>Final <think>literal</think>'
for(let split=1;split<source.length;split++){
  const turn={text:''}
  const trace=new Trace(turn)
  trace.feed(source.slice(0,split))
  trace.feed(source.slice(split))
  trace.finish()
  assert.equal(turn.thought,'trace')
  assert.equal(turn.text,'Final <think>literal</think>')
}

const {window:w}=new JSDOM(readFileSync('dist/index.html','utf8'),{
  url:'http://tauri.localhost/',runScripts:'outside-only',pretendToBeVisual:true
})
const el=q=>w.document.querySelector(q)
const click=q=>el(q).click()
const input=(q,value)=>{el(q).value=value;el(q).dispatchEvent(new w.Event('input'))}
let saved,channel,copied,answered,stopped,failures=0,promptTokens=97
let shown=0
const calls=[],quits=[],proxies=[],archives=[],exports=[],attentions=[]
let installedExts=[],urlFetches=0
const downloadedPlugin={name:'Review helper',version:'1.4',description:'<img src=x onerror=alert(1)>',instructions:'REVIEW_HELPER'}
const pluginContent=JSON.stringify(downloadedPlugin)
let memStore=[],kbStore=[]
const wsFiles={'src/app.ts':'export const v = 1\n','index.html':'<div id="x">Hi</div><script>console.log(1)</script>'}
const wsSnaps=[],wsCmdRuns=[]
let toolPerms={...DEFAULT_PERMISSIONS},mcpStore={servers:[]},wfStore={workflows:[]}
const toolExecLog=[],toolCancels=[]
const nativeCalls=[]
let backupOnline=true,failCompaction=false
// Emulate the modal API when the DOM test environment lacks it.
w.HTMLDialogElement.prototype.showModal??=function(){this.open=true}
w.HTMLDialogElement.prototype.close??=function(value){if(value!==undefined)this.returnValue=value;this.open=false;this.onclose?.()}
w.structuredClone=structuredClone
w.navigator.clipboard={writeText:async s=>{copied=s}}
const selected='local.basalt'
w.__TAURI_INTERNALS__={
 transformCallback:()=>1,
 invoke:async(cmd,args)=>{
  if(cmd==='stage_preview'){w.previewTest=args.html;return 'http://preview.localhost/page/1'}
  if(cmd==='connection_info')return {kind:'managed'}
  if(cmd==='workspace')return {revision:1,selected:'previous.json',active:'old',chats:[{draft:'old draft',id:'old'}],effort:'High',system:'Original',direct:{temperature:.7,topP:.8,topK:20},thinking:{temperature:1,topP:.95,topK:20}}
  if(cmd==='models')return [{file:selected,engine:'Basalt-Ada',name:'test'}]
  if(cmd==='show_window'){shown++;return}
  if(cmd==='quit'){quits.push(args.keep);throw Error('Test window remains open')}
  if(cmd==='inspect')return {attached:true,file:selected,id:'active',ram:1000,vram:500}
  if(cmd==='save'){saved=args.state;return}
  if(cmd==='count')return promptTokens
  if(cmd==='stream'){
    calls.push(args.body);channel=args.channel
    if(failCompaction&&!args.body.session_id){throw Error('Simulated compaction error')}
    if(failures>0){failures--;throw rejection.replace('130352 here','512 here')}
    return
  }
  if(cmd==='proxy'){answered=args;proxies.push(args);return {status:'ok'}}
  if(cmd==='stop'){stopped=true;channel.onmessage('');return}
  if(cmd==='archive_compaction'){archives.push(args);return 'fixture-data\\archives\\compaction-test.json'}
  if(cmd==='export_chat'){
    if(!backupOnline)throw Error('Backup drive unavailable. Active chats stay safe on A:.')
    exports.push(args);return `fixture-backups\\exports\\test.${args.ext}`
  }
  if(cmd==='backup_available')return backupOnline
  if(cmd==='notify_attention'){attentions.push(true);return}
  if(cmd==='list_extensions')return installedExts
  if(cmd==='preview_url_extension'){
    urlFetches++
    if(!args.url.startsWith('https://github.com/'))throw Error('Unsupported URL')
    return {...downloadedPlugin,kind:'plugin',id:'p1',filename:'review.json',content:pluginContent,bytes:pluginContent.length,promptCount:0,url:'https://raw.githubusercontent.com/org/repo/main/review.json'}
  }
  if(cmd==='install_extension'){
    const isJson=args.filename.endsWith('.json')
    const rec=isJson
      ?{id:'p1',kind:'plugin',enabled:true,...JSON.parse(args.content)}
      :{id:'s1',kind:'skill',name:'custom-skill',description:'Desc',instructions:args.content.split('---').at(-1).trim(),prompts:[],enabled:true}
    installedExts=installedExts.filter(e=>e.id!==rec.id).concat(rec)
    return rec
  }
  if(cmd==='toggle_extension'){
    const e=installedExts.find(x=>x.id===args.id);e.enabled=args.enabled;return e
  }
  if(cmd==='remove_extension'){
    installedExts=installedExts.filter(x=>x.id!==args.id);return
  }
  if(cmd==='memory_list')return memStore
  if(cmd==='memory_save'){memStore=args.items;return}
  if(cmd==='kb_list')return kbStore
  if(cmd==='kb_embedding_settings')return args?.settings?{...args.settings,auth:Boolean(args.secret)}:{enabled:false,url:'http://localhost:11434/v1',model:'a',auth:false}
  if(cmd==='kb_embedding_test')return 384
  if(cmd==='kb_reindex')return {...kbStore.find(p=>p.id===args.kbId),dense:{model:'b',url:'http://localhost:11434/v1',dim:384}}
  if(cmd==='kb_create'){
    const p={id:'kb-1',name:args.name,instructions:args.instructions,docs:[]}
    kbStore=[p,...kbStore];return p
  }
  if(cmd==='kb_ingest_path'){
    const p=kbStore.find(x=>x.id===args.kbId)
    p.docs.push({id:'d1',name:'guide.pdf',source:args.path,kind:'pdf',chunks:2})
    p.totalChunks=2;p.indexBytes=4096
    return {project:p,indexedDocs:1,unchangedDocs:0,totalChunks:2,indexBytes:4096,elapsedMs:4}
  }
  if(cmd==='kb_search'){
    return {hits:[{index:1,id:'d1:0',docName:'guide.pdf',source:'fixture-docs\\guide.pdf',location:'p.1 · L1-L8',snippet:'Basalt uses 131072 context.',score:0.91}],latencyMs:2,chunkCount:2,indexBytes:4096}
  }
  if(cmd==='ws_tree'){
    return {root:args.root,entries:[{name:'src',path:'src',dir:true,children:[{name:'app.ts',path:'src/app.ts',dir:false}]},{name:'index.html',path:'index.html',dir:false}]}
  }
  if(cmd==='ws_read'){
    if(!(args.path in wsFiles))throw Error('Not found')
    return {path:args.path,content:wsFiles[args.path]}
  }
  if(cmd==='ws_write'){
    const snapId='snap-'+(wsSnaps.length+1)
    wsSnaps.unshift({id:snapId,at:'2026-12-19T00:00:00Z',path:args.path,reason:args.reason,existed:true,previous:wsFiles[args.path]})
    wsFiles[args.path]=args.content
    return {path:args.path,snapshotId:snapId,at:'2026-12-19T00:00:00Z'}
  }
  if(cmd==='ws_snapshots')return wsSnaps
  if(cmd==='ws_rollback'){
    const s=wsSnaps.find(x=>x.id===args.id)
    wsFiles[s.path]=s.previous
    return {path:s.path,restored:true,content:s.previous}
  }
  if(cmd==='ws_run_command'){
    wsCmdRuns.push(args.command)
    return {code:0,timedOut:false,stdout:'TERM_OK\n',stderr:''}
  }
  if(cmd==='tool_permissions_get')return toolPerms
  if(cmd==='tool_permissions_save'){toolPerms=args.permissions;return toolPerms}
  if(cmd==='mcp_config_get')return mcpStore
  if(cmd==='mcp_config_save'){
    mcpStore={servers:args.config.servers.map((s,i)=>({...s,id:s.id||('mcp-'+(i+1))}))}
    return mcpStore
  }
  if(cmd==='mcp_list_tools')return {tools:[{name:'write_note',description:'Write note'}]}
  if(cmd==='mcp_call_tool'){
    if(!args.approved)throw Error('Approval required')
    toolExecLog.push({kind:'mcp',serverId:args.serverId,toolName:args.toolName,arguments:args.arguments})
    return {content:[{type:'text',text:'MCP_OK'}]}
  }
  if(cmd==='edit_file'||cmd==='run_command'){
    nativeCalls.push({cmd,...args})
    if(cmd==='edit_file'&&args.args.path in wsFiles){
      const {path,old_text,new_text}=args.args
      wsFiles[path]=wsFiles[path].replace(old_text,new_text)
      return {path,replacements:1,verified:true}
    }
    return {ok:true}
  }
  if(cmd==='tool_execute'){
    if(args.tool==='fs_write'&&!args.approved)throw Error('Approval required')
    if(args.tool==='fs_write'&&args.args.path==='fixture/second.txt'){
      wsFiles[args.args.path]=args.args.content
      return {path:args.args.path,verified:true}
    }
    toolExecLog.push({kind:'builtin',tool:args.tool,args:args.args,approved:args.approved,runId:args.runId})
    return {ok:true,tool:args.tool}
  }
  if(cmd==='tool_cancel'){toolCancels.push(args.runId);return true}
  if(cmd==='workflows_get')return wfStore
  if(cmd==='workflows_save'){
    wfStore={workflows:args.data.workflows.map((w,i)=>({...w,id:w.id||('wf-'+(i+1))}))}
    return wfStore
  }
  throw Error(cmd)
 }
}
try{
  w.eval(readFileSync('dist'+el('script[type=module]').getAttribute('src'),'utf8'))
  await wait(25)
  assert.equal(el('#draft').value,'old draft')
  assert.equal(el('#phase').textContent,'Attached')
  assert.match(el('#selection').textContent,/Basalt-Ada/)
  const fromTray=action=>w.dispatchEvent(new w.Event('pumice-'+action))
  fromTray('quit-keep')
  await wait(10)
  assert.deepEqual(quits,[true])
  // A failed quit brings the window back with the reason and a way to retry.
  assert.equal(shown,1)
  assert.ok(el('#quit').open)
  assert.match(el('#quitStatus').textContent,/Test window remains open/)
  click('#quitCancel')
  assert.equal(el('#quit').open,false)
  fromTray('quit-unload')
  await wait(10)
  assert.deepEqual(quits,[true,false])
  click('#quitUnload')
  await wait(10)
  assert.deepEqual(quits,[true,false,false])
  click('#quitCancel')
  click('#send')
  await wait(10)
  assert.equal(calls.length,1,el('#error').textContent||el('#engineError').textContent)
  assert.equal(calls[0].max_tokens,16384)
  const delta=d=>channel.onmessage(JSON.stringify({choices:[{delta:d}]}))
  delta({reasoning_content:'private test'})
  await wait(150)
  assert.equal(el('#answer').hidden,false)
  click('#answer')
  assert.equal(answered.body.session_id,'old')
  assert.equal(answered.path,'/v1/answer_now')
  const reply='**Hello** <img src=x>\n\n~~~js\nconst x=7\n~~~'
  // Code has its box, colors and Copy button while it is still being written.
  delta({content:reply.slice(0,-8)})
  await wait(150)
  const [intro,box]=el('.assistant .body').children
  assert.equal(intro.querySelector('strong').textContent,'Hello')
  assert.equal(box.querySelector('.codebar').firstChild.textContent,'js')
  assert.equal(box.querySelector('code').textContent,'const')
  assert.ok(box.querySelector('.hljs-keyword'))
  const copyLive=box.querySelector('.codebar button')
  delta({content:reply.slice(-8)})
  await wait(150)
  // Finished blocks and the growing box are updated in place.
  assert.deepEqual([...el('.assistant .body').children],[intro,box])
  assert.equal(box.querySelector('.codebar button'),copyLive)
  assert.equal(box.querySelector('code').textContent,'const x=7\n')
  assert.equal(el('.assistant img'),null)
  channel.onmessage(JSON.stringify({usage:{total_tokens:109,completion_tokens:10,completion_tokens_details:{reasoning_tokens:4}}}))
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(25)
  assert.equal(el('.assistant .body strong').textContent,'Hello')
  assert.equal(el('.assistant img'),null)
  assert.ok(el('.hljs-keyword'))
  click('.assistant .actions button')
  assert.equal(copied,reply)
  click('.codebar button')
  assert.equal(copied,'const x=7\n')
  assert.equal(saved.chats[0].turns[1].thought,'private test')
  input('#system','Changed')
  input('#draft','Next')
  click('#send')
  await wait(20)
  assert.equal(calls.length,2)
  assert.equal(calls[1].messages[0].content,'Original')
  assert.equal(calls[1].messages[2].reasoning_content,'private test')
  assert.equal(calls[1].session_id,calls[0].session_id)
  delta({content:'<think>testing</think>partial'})
  click('#stop')
  await wait(25)
  assert.ok(stopped)
  assert.equal(saved.chats[0].turns.at(-1).text,'partial')
  assert.equal(saved.chats[0].turns.at(-1).notice,'Stopped')

  // In-chat inline Edit creates a sibling branch + regenerates; Swipe switches versions; Branch Navigator renders SVG tree
  click('.user .actions button:nth-child(2)')
  await wait(10)
  assert.ok(el('.inline-edit textarea'),'Inline edit textarea missing')
  el('.inline-edit textarea').value='Edited branch prompt'
  click('.inline-edit .ie-save')
  await wait(25)
  assert.equal(calls.length,3)
  delta({content:'Branch B reply'})
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(25)
  assert.equal(el('.user .swipe-count').textContent,'2 / 2')
  // Regenerate assistant creates swipable regenerated answer (1/2 -> 2/2)
  click('.assistant .actions button:nth-child(2)')
  await wait(25)
  assert.equal(calls.length,4)
  delta({content:'Regenerated B2'})
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(25)
  assert.equal(el('.assistant .swipe-count').textContent,'2 / 2')
  assert.equal(saved.chats[0].turns[1].text,'Regenerated B2')
  click('.assistant .swipe-prev')
  await wait(10)
  assert.equal(saved.chats[0].turns[1].text,'Branch B reply')
  // Visual branch navigator
  click('#branchBtn')
  await wait(10)
  assert.equal(el('#branches').hidden,false)
  assert.ok(el('#branchGraph svg.branch-edges'))
  assert.ok(w.document.querySelectorAll('.branch-node').length>=4)
  click('#branchClose')
  assert.equal(el('#branches').hidden,true)

  // Mid-generation steering: type while streaming, click Steer, interrupts & redirects
  input('#draft','Start long answer')
  click('#send')
  await wait(20)
  assert.equal(calls.length,5)
  delta({content:'Initial partial '})
  assert.equal(el('#draft').readOnly,false)
  input('#draft','Focus only on Rust')
  assert.equal(el('#steer').hidden,false)
  click('#steer')
  await wait(35)
  assert.equal(calls.length,6)
  assert.ok(calls[5].messages.some(m=>m.content==='Focus only on Rust'))
  delta({content:'Rust-focused redirected answer'})
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(25)
  assert.equal(saved.chats[0].turns.at(-1).text,'Rust-focused redirected answer')
  assert.equal(saved.chats[0].turns.at(-2).steered,true)

  // Search within conversation
  click('#findBtn')
  assert.equal(el('#findBar').hidden,false)
  input('#findInput','Rust')
  assert.ok(w.document.querySelectorAll('mark.find-hit').length>=2)
  click('#findClose')
  assert.equal(w.document.querySelectorAll('mark.find-hit').length,0)

  // Start a clean chat for attachment + retry + HTML preview + compaction tests
  click('#new')
  await wait(15)
  const pasted=new w.Event('paste',{cancelable:true})
  Object.defineProperty(pasted,'clipboardData',{value:{files:[new w.File(['abc'],'example.png',{type:'image/png'})]}})
  el('#draft').dispatchEvent(pasted)
  await wait(30)
  assert.ok(el('#attachments img').src.startsWith('data:image/png;base64,'))
  click('#attachments button')
  assert.equal(el('#attachments img'),null)
  click('#settings')
  assert.equal(el('#preferences').hidden,false)
  click('#options')
  assert.equal(el('#preferences').hidden,true)
  input('#maxOutput','32768')
  el('#maxOutput').dispatchEvent(new w.Event('change'))
  el('#draft').dispatchEvent(pasted)
  await wait(35)
  promptTokens=128000
  failures=1
  const beforeRetryCalls=calls.length
  click('#send')
  await wait(35)
  assert.equal(calls[beforeRetryCalls].max_tokens,960)
  assert.equal(calls[beforeRetryCalls+1].max_tokens,512)
  assert.deepEqual(calls[beforeRetryCalls].messages,calls[beforeRetryCalls+1].messages)
  delta({content:'After retry'})
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(25)
  assert.equal(saved.chats[0].turns.at(-1).text,'After retry')
  assert.equal(saved.maxOutput,32768)
  failures=2
  input('#draft','Try again')
  click('#send')
  await wait(35)
  assert.equal(calls.length,beforeRetryCalls+4)
  assert.match(saved.chats[0].turns.at(-1).notice,/512 tokens or less/)

  // HTML preview drawer & isolation
  failures=0
  promptTokens=150
  input('#draft','Make a card')
  click('#send')
  await wait(25)
  const htmlBlock='<img src=x onerror=alert(1)><script>bad()</script>\n~~~html\n<div id="demo">Hello UI</div><script>window.x=1</script>\n~~~'
  delta({content:htmlBlock})
  channel.onmessage(JSON.stringify({usage:{total_tokens:220,completion_tokens:20}}))
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(25)
  assert.equal(w.document.querySelector('.assistant [onerror], .assistant script'),null)
  const previewBtn=el('.preview-btn')
  assert.ok(previewBtn,'Preview button missing on HTML block')
  assert.equal(el('#preview').hidden,true)
  previewBtn.click()
  assert.equal(el('#preview').hidden,false)
  assert.equal(el('#previewFrame').getAttribute('sandbox'),'allow-scripts')
  assert.ok(!el('#previewFrame').getAttribute('sandbox').includes('allow-same-origin'))
  assert.ok(w.previewTest.includes("connect-src 'none'"))
  assert.ok(w.previewTest.includes('Hello UI'))
  // Opening Settings closes HTML preview & clears srcdoc
  click('#options')
  assert.equal(el('#preferences').hidden,false)
  assert.equal(el('#preview').hidden,true)
  assert.equal(el('#previewFrame').hasAttribute('src'),false)
  click('#options')
  assert.equal(el('#preferences').hidden,true)

  // Manual compaction failure preserves history untouched
  assert.equal(el('#compact').hidden,false)
  const preTurns=saved.chats[0].turns.length
  failCompaction=true
  click('#compact')
  await wait(30)
  assert.equal(saved.chats[0].turns.length,preTurns)
  assert.equal(archives.length,0)
  failCompaction=false
  click('#compact')
  await wait(25)
  channel.onmessage(JSON.stringify({choices:[{delta:{content:'Incomplete'},finish_reason:'length'}]}))
  await wait(30)
  assert.equal(archives.length,0)
  assert.equal(saved.chats[0].turns.length,preTurns)
  click('.user .turn-pin')
  await wait(15)
  const originalTurns=saved.chats[0].turns
  assert.equal(originalTurns[0].pinned,true)
  assert.equal(el('.user .turn-pin').textContent,'Unpin')

  // Manual compaction succeeds: archives older turns, keeps recent verbatim, preserves system prompt, calls POST /v1/trim
  promptTokens=14000
  click('#compact')
  await wait(25)
  const compactCall=calls.at(-1)
  assert.ok(!('session_id' in compactCall))
  promptTokens=1200
  channel.onmessage(JSON.stringify({choices:[{delta:{content:'- Kept decisions and paths'}}]}))
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(35)
  assert.equal(archives.length,1)
  assert.equal(saved.chats[0].summary,'- Kept decisions and paths')
  assert.equal(saved.chats[0].system,'Changed')
  assert.equal(JSON.stringify(archives[0].archive.archivedTurns),JSON.stringify(originalTurns))
  assert.deepEqual(saved.chats[0].turns,[originalTurns[0],...originalTurns.slice(2)])
  assert.ok(!compactCall.messages[1].content.includes('example.png'))
  assert.ok(compactCall.messages[1].content.includes('After retry'))
  assert.ok(proxies.some(p=>p.path==='/v1/trim'))
  assert.ok(el('details.compaction summary').textContent.includes('16,048 → 3,248 tokens'))

  click('.summary-banner button')
  assert.equal(el('#pmFields textarea').value,'- Kept decisions and paths')
  input('#pmFields textarea','discard this')
  click('#pmCancel')
  await wait(15)
  click('.summary-banner button')
  assert.equal(el('#pmFields textarea').value,'- Kept decisions and paths')
  const revised='- Kept decisions and paths\n- Exact limit 131072, SHA abc1234'
  input('#pmFields textarea',revised)
  el('#promptModal').close('ok')
  await wait(25)
  assert.equal(saved.chats[0].summary,revised)
  assert.equal(el('details.compaction > div').textContent,revised)

  // Exports (.md and .json) and graceful offline backup drive handling
  click('#options')
  await wait(15)
  assert.match(el('#result').textContent,/ready/)
  click('#exportMd')
  await wait(15)
  click('#exportJson')
  await wait(15)
  assert.equal(exports.length,2)
  assert.equal(exports[0].ext,'md')
  assert.equal(exports[1].ext,'json')
  assert.ok(exports[0].content.includes('Kept decisions and paths'))
  backupOnline=false
  click('#exportMd')
  await wait(15)
  assert.match(el('#result').textContent,/Backup drive unavailable/)
  backupOnline=true

  // Settings toggles persist
  el('#autoCompact').checked=false
  el('#autoCompact').dispatchEvent(new w.Event('change'))
  el('#sound').checked=false
  el('#sound').dispatchEvent(new w.Event('change'))
  await wait(10)
  assert.equal(saved.autoCompact,false)
  assert.equal(saved.sound,false)

  // Auto-compaction triggers at >= 90% when enabled
  el('#autoCompact').checked=true
  el('#autoCompact').dispatchEvent(new w.Event('change'))
  promptTokens=50000
  input('#draft','Turn before auto-compact')
  click('#send')
  await wait(25)
  delta({content:'Big reply'})
  channel.onmessage(JSON.stringify({usage:{total_tokens:120000,completion_tokens:100}}))
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(40)
  // Auto-compaction should now be streaming summary
  assert.ok(!('session_id' in calls.at(-1)))
  promptTokens=8000
  channel.onmessage(JSON.stringify({choices:[{delta:{content:'- Auto-compacted summary'}}]}))
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(35)
  assert.equal(archives.length,2)
  assert.equal(archives[1].archive.priorSummary,revised)
  assert.ok(calls.at(-1).messages[1].content.includes(revised))
  assert.deepEqual(saved.chats[0].turns[0],originalTurns[0])
  click('.user .turn-pin')
  await wait(15)
  assert.equal(saved.chats[0].turns[0].pinned,false)
  assert.equal(saved.chats[0].summary,'- Auto-compacted summary')
  assert.ok(el('#toasts').textContent.includes('Context compacted automatically'))

  // Folders, tags & drag-and-drop chat organization
  click('#newFolder')
  el('#action input').value='Work'
  el('#action').returnValue='ok'
  el('#action').close('ok')
  await wait(15)
  assert.equal(saved.folders.length,1)
  assert.equal(saved.folders[0].name,'Work')
  // Simulate drag-drop of first chat into Work folder
  const chatRow=el('.chatrow')
  const folderHead=el('.folder-head')
  const chatId=chatRow.dataset.chatId
  const dragStart=new w.Event('dragstart')
  chatRow.dispatchEvent(dragStart)
  const dropEv=new w.Event('drop',{cancelable:true})
  folderHead.dispatchEvent(dropEv)
  await wait(15)
  assert.equal(saved.chats.find(c=>c.id===chatId).folderId,saved.folders[0].id)

  // Prompt library with variable interpolation
  click('#promptsBtn')
  el('#prompts').dispatchEvent(new w.Event('toggle'))
  await wait(10)
  const usePromptBtn=el('.prompt-item .pi-use')
  assert.ok(usePromptBtn,'Starter prompt missing')
  usePromptBtn.click()
  await wait(10)
  assert.ok(el('#promptModal').open)
  const modalInputs=w.document.querySelectorAll('#pmFields input,#pmFields textarea')
  modalInputs[0].value='Rust'
  modalInputs[1].value='fn main() {}'
  el('#promptModal').returnValue='ok'
  el('#promptModal').close('ok')
  await wait(15)
  assert.ok(el('#draft').value.includes('Rust'))
  assert.ok(el('#draft').value.includes('fn main() {}'))

  // Skills & plugins install + system prompt injection
  click('#extensionsBtn')
  assert.equal(el('#extensions').hidden,false)
  click('#extCreate')
  await wait(10)
  const extInputs=w.document.querySelectorAll('#pmFields input,#pmFields textarea')
  extInputs[0].value='strict-skill'
  extInputs[1].value='Always be concise'
  extInputs[2].value='SKILL_RULE_XYZ'
  el('#promptModal').returnValue='ok'
  el('#promptModal').close('ok')
  await wait(25)
  assert.equal(installedExts.length,1)
  assert.ok(el('#extList').textContent.includes('custom-skill'))
  // The installed skill is counted in what each message carries.
  assert.match(el('#extList .ext-budget').textContent,/Sent with every message[\d,]+ \/ [\d,]+ tokens.*Skills[\d,]+ tokens/)
  input('#extUrl','http://localhost/invalid.md')
  click('#extUrlInstall')
  await wait(10)
  assert.match(el('#extUrlStatus').textContent,/Unsupported URL/)
  assert.equal(el('#extReview').open,false)
  input('#extUrl','https://github.com/org/repo/blob/main/review.json')
  click('#extUrlInstall')
  await wait(10)
  assert.equal(el('#extReview').open,true)
  assert.equal(el('#extReviewFile').textContent,'review.json')
  assert.match(el('#extReviewMeta').textContent,/Review helper.*1.4/)
  assert.equal(el('#extReviewBody').textContent,pluginContent)
  assert.equal(el('#extReview img'),null)
  assert.equal(installedExts.length,1)
  click('#extReviewCancel')
  await wait(10)
  assert.equal(installedExts.length,1)
  click('#extUrlInstall')
  await wait(10)
  click('#extReviewConfirm')
  await wait(15)
  assert.equal(urlFetches,3,'Confirm installs the reviewed content without fetching again')
  assert.equal(installedExts.length,2)
  assert.equal(installedExts[1].instructions,downloadedPlugin.instructions)
  assert.equal(el('#extUrl').value,'')
  input('#extUrl','https://github.com/org/repo/blob/main/review.json')
  click('#extUrlInstall')
  await wait(10)
  assert.match(el('#extReviewWarning').textContent,/Replaces/)
  click('#extReviewCancel')
  await wait(10)
  click('#extClose')

  // Temporary chat: never persisted in saved.chats until Keep is clicked
  const countBeforeTemp=saved.chats.length
  click('#newTemp')
  await wait(10)
  assert.equal(el('#tempBadge').hidden,false)
  input('#draft','Secret ephemeral message')
  click('#send')
  await wait(25)
  assert.ok(calls.at(-1).messages[0].content.includes('SKILL_RULE_XYZ'))
  // Skills may name tools, so Agent off must say tools are unavailable even with no workspace.
  assert.match(calls.at(-1).messages[0].content,/No tools are available/)
  delta({content:'Ephemeral reply'})
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(25)
  assert.equal(saved.chats.length,countBeforeTemp)
  assert.ok(!saved.chats.some(c=>c.turns?.some(t=>t.text==='Secret ephemeral message')))
  // Promote temp chat via Keep button
  click('#keepTemp')
  await wait(15)
  assert.equal(el('#tempBadge').hidden,true)
  assert.equal(saved.chats.length,countBeforeTemp+1)

  // Milestone 7: Persistent user memory, Project KB, RAG injection & clickable source citations
  click('#knowledgeBtn')
  assert.equal(el('#knowledge').hidden,false)
  click('#addMemory')
  await wait(10)
  const memInputs=w.document.querySelectorAll('#pmFields input,#pmFields textarea')
  memInputs[0].value='Rig'
  memInputs[1].value='Sample GPU'
  el('#promptModal').returnValue='ok'
  el('#promptModal').close('ok')
  await wait(15)
  assert.equal(memStore.length,1)
  click('#tabKb')
  click('#kbNew')
  await wait(10)
  const kbInputs=w.document.querySelectorAll('#pmFields input,#pmFields textarea')
  kbInputs[0].value='Local Docs'
  kbInputs[1].value='Always cite local sources.'
  el('#promptModal').returnValue='ok'
  el('#promptModal').close('ok')
  await wait(15)
  assert.equal(kbStore.length,1)
  el('#kbBindChat').checked=true
  el('#kbBindChat').dispatchEvent(new w.Event('change'))
  click('#kbPathBtn')
  el('#action input').value='fixture-docs\\guide.pdf'
  el('#action').returnValue='ok'
  el('#action').close('ok')
  await wait(15)
  assert.equal(kbStore[0].docs.length,1)
  assert.equal(el('#embeddingEnabled').checked,false)
  assert.equal(el('#kbReindex').disabled,true)
  el('#embeddingPanel').open=true
  click('#embeddingEnabled')
  input('#embeddingModel','b')
  input('#embeddingKey','ephemeral-test-key')
  click('#embeddingTest')
  await wait(10)
  assert.match(el('#embeddingFeedback').textContent,/384 dimensions/)
  click('#embeddingSave')
  await wait(10)
  assert.equal(el('#embeddingKey').value,'')
  assert.equal(el('#embeddingMode').textContent,'On')
  assert.match(el('#embeddingStatus').textContent,/Re-index/)
  assert.equal(el('#kbReindex').disabled,false)
  click('#kbReindex')
  await wait(10)
  assert.match(el('#embeddingStatus').textContent,/Hybrid search.*384/)
  input('#embeddingModel','c')
  assert.equal(el('#kbReindex').disabled,true)
  click('#embeddingEnabled')
  click('#embeddingSave')
  await wait(10)
  assert.equal(el('#embeddingMode').textContent,'Off')
  click('#kbClose')
  // Send a RAG query -> static memory + instructions in system; dynamic [1] chunk appended ONLY to user message (preserving KV cache!)
  input('#draft','What context size does Basalt use?')
  click('#send')
  await wait(25)
  const ragCall=calls.at(-1)
  assert.ok(ragCall.messages[0].content.includes('Sample GPU'))
  assert.ok(ragCall.messages[0].content.includes('Always cite local sources.'))
  assert.ok(!ragCall.messages[0].content.includes('[1] guide.pdf'),'Dynamic RAG must NOT mutate system prompt')
  assert.ok(ragCall.messages.at(-1).content.includes('[1] guide.pdf'),'RAG context must append to user message')
  assert.ok(el('#kbStatus').textContent.includes('2 chunks'))
  assert.ok(el('#kbStatus').textContent.includes('2 ms'))
  delta({content:'Basalt uses 131,072 context [1].'})
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(25)
  const citeRef=el('.cite-ref')
  assert.ok(citeRef,'Inline clickable [1] citation missing')
  assert.ok(el('.cite-chip'),'Source citation chip missing')
  citeRef.click()
  assert.ok(el('#citeModal').open)
  assert.ok(el('#citeBody').textContent.includes('131072'))
  click('#citeClose')

  // Milestone 8: Coding workspace, multi-file context, AI diff accept/reject, snapshot rollback, approval-gated terminal, sandbox run
  click('#workspaceBtn')
  assert.equal(el('#workspace').hidden,false)
  input('#wsDirInput','fixture-repo')
  click('#wsOpenDir')
  await wait(20)
  assert.equal(el('#chooseWorkspace').hidden,true)
  click('#wsTree button')
  click('#wsSelectAll')
  assert.equal(el('#wsCtxBadge').textContent,'2 in context')
  click('#wsTree button')
  assert.equal(w.document.querySelectorAll('#wsTree input:checked').length,2)
  click('#wsClearSelection')
  assert.equal(w.document.querySelectorAll('#wsTree input:checked').length,0)
  assert.equal(el('#wsCtxBadge').hidden,true)
  // Select src/app.ts in tree & check into multi-file context
  const treeChecks=w.document.querySelectorAll('#wsTree input[type=checkbox]')
  treeChecks[0].checked=true
  treeChecks[0].dispatchEvent(new w.Event('change'))
  assert.equal(el('#wsCtxBadge').hidden,false)
  // Send message with workspace file in context -> model returns ```ts:src/app.ts diff
  input('#draft','Bump v to 2')
  click('#send')
  await wait(25)
  assert.ok(calls.at(-1).messages[0].content.includes('File: src/app.ts'))
  assert.equal(el('#agentToggle').textContent,'Agent off')
  assert.equal(calls.at(-1).tools,undefined)
  assert.match(calls.at(-1).messages[0].content,/No tools are available/)
  delta({content:'Updated:\n```ts:src/app.ts\nexport const v = 2\n```'})
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(35)
  click('#wsTabDiffs')
  await wait(15)
  assert.ok(el('.hunk-box'),'Diff hunk missing')
  click('.hunk-head button') // Accept hunk
  click('.diff-head button.apply')
  await wait(20)
  assert.equal(wsFiles['src/app.ts'],'export const v = 2\n')
  assert.equal(wsSnaps.length,1)
  // Rollback via Snapshots tab
  click('#wsTabSnaps')
  await wait(20)
  click('.snap-card button')
  await wait(20)
  assert.equal(wsFiles['src/app.ts'],'export const v = 1\n')
  // Terminal requires explicit approval before running
  click('#wsTabTerm')
  input('#wsCmdInput','Write-Output hi')
  click('#wsQueueCmd')
  assert.equal(el('#wsApproval').hidden,false)
  assert.equal(wsCmdRuns.length,0)
  click('#wsApproveCmd')
  await wait(20)
  assert.deepEqual(wsCmdRuns,['Write-Output hi'])
  assert.ok(el('#wsTermOut').textContent.includes('TERM_OK'))
  // Sandboxed HTML execution from workspace editor
  const treeButtons=Array.from(w.document.querySelectorAll('#wsTree button'))
  treeButtons.find(b=>b.textContent==='index.html').click()
  await wait(20)
  assert.equal(el('#wsRunWeb').hidden,false)
  click('#wsRunWeb')
  await wait(15)
  assert.equal(el('#preview').hidden,false)
  assert.ok(w.previewTest.includes("connect-src 'none'"))

  // Milestone 9a: Tools, MCP, Permissions & Explicit Approval Modal
  click('#toolsBtn')
  assert.equal(el('#tools').hidden,false)
  // Web search defaults to disabled -> blocked before execution
  click('#toolsTabRun')
  el('#toolRunSelect').value='web_search'
  el('#toolRunSelect').dispatchEvent(new w.Event('change'))
  click('#toolRunExec')
  await wait(15)
  assert.equal(toolExecLog.length,0)
  assert.ok(el('#toolRunOut').textContent.includes('disabled'))
  // Toggle web_search permission to allow -> persists to toolPerms
  click('#toolsTabPerms')
  const webSel=w.document.querySelector('select[data-perm-key="web_search"]')
  webSel.value='allow'
  webSel.dispatchEvent(new w.Event('change'))
  await wait(15)
  assert.equal(toolPerms.web_search,'allow')
  // Destructive fs_write opens explicit approval modal showing exact args
  click('#toolsTabRun')
  el('#toolRunSelect').value='fs_write'
  el('#toolRunSelect').dispatchEvent(new w.Event('change'))
  el('#toolRunArgs').value='{"path":"demo.txt","content":"SECRET_ARGS"}'
  click('#toolRunExec')
  await wait(15)
  assert.ok(el('#toolApprovalModal').open,'Approval modal did not open for destructive fs_write')
  assert.ok(el('#taArgs').textContent.includes('SECRET_ARGS'))
  assert.equal(toolExecLog.length,0)
  click('#taApprove')
  await wait(20)
  assert.equal(toolExecLog.length,1)
  assert.equal(toolExecLog[0].tool,'fs_write')
  assert.equal(toolExecLog[0].approved,true)
  const keys=Array.from(w.document.querySelectorAll('select[data-perm-key]'),s=>s.dataset.permKey)
  for(const [key,prev] of [['edit_file','fs_write'],['run_command','python_exec']]){
    assert.equal(keys[keys.indexOf(prev)+1],key)
    el('#toolRunSelect').value=key
    el('#toolRunSelect').dispatchEvent(new w.Event('change'))
    const args=JSON.parse(el('#toolRunArgs').value)
    click('#toolRunExec')
    await wait(10)
    assert.ok(el('#toolApprovalModal').open)
    assert.equal(el('#taBadge').textContent,'DESTRUCTIVE')
    assert.deepEqual(JSON.parse(el('#taArgs').textContent),args)
    click('#taApprove')
    await wait(15)
    assert.equal(nativeCalls.at(-1).cmd,key)
    assert.equal(nativeCalls.at(-1).approved,true)
    assert.ok(nativeCalls.at(-1).workspaceRoot)
  }
  // Add MCP server, discover tools, call mutating MCP tool via approval modal
  click('#toolsTabMcp')
  click('#mcpAdd')
  await wait(10)
  const mcpInputs=w.document.querySelectorAll('#pmFields input,#pmFields textarea')
  mcpInputs[0].value='Local MCP'
  mcpInputs[1].value='python'
  mcpInputs[2].value='mock.py'
  el('#promptModal').returnValue='ok'
  el('#promptModal').close('ok')
  await wait(15)
  assert.equal(mcpStore.servers.length,1)
  click('.mcp-acts button') // Discover tools
  await wait(10)
  assert.ok(el('#toolApprovalModal').open)
  click('#taApprove')
  await wait(20)
  click('.mcp-tools button') // write_note
  await wait(10)
  el('#pmFields textarea').value='{"note":"hello"}'
  el('#promptModal').returnValue='ok'
  el('#promptModal').close('ok')
  await wait(15)
  assert.ok(el('#toolApprovalModal').open,'Approval modal did not open for mutating MCP call')
  assert.ok(el('#taArgs').textContent.includes('hello'))
  click('#taApprove')
  await wait(20)
  assert.equal(toolExecLog.length,2)
  assert.equal(toolExecLog[1].toolName,'write_note')

  // Milestone 9b: Persistent agent workflow, multi-step tool loop, live timeline, pause/resume & destructive approval inside loop
  click('#toolsTabWf')
  click('#wfAdd')
  await wait(10)
  const wfInputs=w.document.querySelectorAll('#pmFields input,#pmFields textarea')
  wfInputs[0].value='Inspect & Update'
  wfInputs[1].value='Read then write'
  wfInputs[2].value='4'
  wfInputs[3].value='fs_read, fs_write'
  wfInputs[4].value='Inspect {{file}} and update it'
  el('#promptModal').returnValue='ok'
  el('#promptModal').close('ok')
  await wait(15)
  assert.equal(wfStore.workflows.length,1)
  // Run workflow -> fill {{file}} variable -> triggers multi-step agent loop
  const beforeAgentCalls=calls.length
  click('.wf-head button.run')
  await wait(10)
  w.document.querySelector('#pmFields input').value='src/app.ts'
  el('#promptModal').returnValue='ok'
  el('#promptModal').close('ok')
  await wait(30)
  assert.equal(calls.length,beforeAgentCalls+1)
  assert.ok(Array.isArray(calls.at(-1).tools) && calls.at(-1).tools.length===2)
  assert.equal(calls.at(-1).reasoning_budget_tokens,4096)
  assert.equal(calls.at(-1).chat_template_kwargs?.preserve_reasoning,true)
  assert.equal(el('#agentPause').hidden,false)
  // Step 1: model streams read-only fs_read tool call (auto-allowed) + pause before step 2
  delta({reasoning_content:'My working so far.'})
  channel.onmessage(JSON.stringify({choices:[{delta:{tool_calls:[{index:0,id:'tc_1',function:{name:'fs_read',arguments:'{"path":"src/app.ts"}'}}]},finish_reason:'tool_calls'}]}))
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(35)
  // Step 2: model streams destructive fs_write tool call -> MUST open approval modal!
  assert.equal(calls.length,beforeAgentCalls+2)
  assert.equal(calls.at(-1).reasoning_budget_tokens,1536)
  assert.equal(calls.at(-1).messages.at(-1).role,'tool')
  assert.equal(calls.at(-1).messages.at(-2).reasoning_content,'My working so far.')
  // Test Pause/Resume right before step 2 tool runs
  click('#agentPause')
  assert.equal(el('#agentPause').textContent,'Resume')
  channel.onmessage(JSON.stringify({choices:[{delta:{tool_calls:[{index:0,id:'tc_2',function:{name:'fs_write',arguments:'{"path":"src/app.ts","content":"v=3"}'}}]},finish_reason:'tool_calls'}]}))
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(30)
  assert.equal(el('#toolApprovalModal').open,false,'Should stay paused before running next tool')
  click('#agentPause') // Resume
  await wait(25)
  assert.ok(el('#toolApprovalModal').open,'Destructive fs_write in agent loop must require approval modal')
  assert.ok(el('#taArgs').textContent.includes('v=3'))
  click('#taApprove')
  await wait(35)
  // Step 3: model returns inline <think> followed by final text answer — must NOT leak <think> into text!
  assert.equal(calls.length,beforeAgentCalls+3)
  delta({content:'<think>step 3 working</think>Updated src/app.ts to v=3.'})
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(30)
  assert.equal(w.document.querySelectorAll('.assistant:last-of-type .step-card').length,2)
  assert.ok(el('.assistant:last-of-type .timeline').textContent.includes('fs_read'))
  assert.ok(el('.assistant:last-of-type .timeline').textContent.includes('fs_write'))
  const finalAgentTurn=saved.chats.find(c=>c.id===saved.active).turns.at(-1)
  assert.ok(finalAgentTurn.text.includes('Updated src/app.ts'))
  assert.ok(!finalAgentTurn.text.includes('<think>'),'Inline think tags on step > 1 must not leak into answer text')
  assert.ok(finalAgentTurn.thought.includes('step 3 working'))

  click('#wsTree button[title="src/app.ts"]')
  await wait(15)
  const original=el('#wsEditor').value
  assert.ok(original)
  click('#agentToggle')
  assert.equal(el('#agentToggle').getAttribute('aria-pressed'),'true')
  el('#agentMaxSteps').value='1'
  el('#agentMaxSteps').dispatchEvent(new w.Event('change'))
  input('#draft','Update the open file')
  click('#send')
  await wait(30)
  const editArgs={path:'src/app.ts',old_text:original,new_text:'ipswich'}
  delta({tool_calls:[{index:0,id:'test-edit',function:{name:'edit_file',arguments:JSON.stringify(editArgs)}}]})
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(20)
  assert.ok(el('#toolApprovalModal').open)
  click('#taApprove')
  await wait(35)
  assert.equal(wsFiles['src/app.ts'],'ipswich')
  assert.equal(el('#wsEditor').value,'ipswich')
  assert.equal(calls.at(-1).tool_choice,'none')
  delta({content:'Edited.'})
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(25)
  input('#draft','Check the file')
  click('#send')
  await wait(30)
  delta({content:'Done.'})
  channel.onmessage('[DONE]')
  channel.onmessage('')
  await wait(25)
  assert.match(el('.assistant:last-of-type').textContent,/No tools ran/)

  input('#draft','Change the text file and make a new file in the folder')
  click('#send')
  await wait(30)
  const initialCount=calls.length
  const finishStep=async()=>{
    channel.onmessage('[DONE]')
    channel.onmessage('')
    await wait(35)
  }
  delta({content:'Done! Both files saved.'})
  await finishStep()
  assert.equal(calls.length,initialCount+1)
  assert.ok(!calls.at(-1).tools.some(t=>t.function.name==='run_command'))
  assert.ok(!el('.assistant:last-of-type').textContent.includes('Both files saved.'))
  delta({tool_calls:[
    {index:0,id:'change',function:{name:'edit_file',arguments:JSON.stringify({...editArgs,old_text:'ipswich',new_text:'changed'})}},
    {index:1,id:'create',function:{name:'fs_write',arguments:JSON.stringify({path:'fixture/second.txt',content:'new'})}}
  ]})
  await finishStep()
  assert.equal(el('#taTitle').textContent,'Run edit_file')
  click('#taApprove')
  await wait(25)
  assert.equal(el('#taTitle').textContent,'Run fs_write')
  click('#taApprove')
  await wait(35)
  delta({content:'Completed.'})
  await finishStep()
  assert.equal(wsFiles['src/app.ts'],'changed')
  assert.equal(wsFiles['fixture/second.txt'],'new')
  assert.match(el('.assistant:last-of-type').textContent,/Verified on disk: src\/app.ts, fixture\/second.txt/)
  input('#draft','Edit the text file again')
  click('#send')
  await wait(30)
  for(let i=0;i<2;i++){
    delta({content:'Done! Both files saved.'})
    await finishStep()
  }
  assert.match(el('.assistant:last-of-type').textContent,/No file changes verified/)
  assert.ok(!el('.assistant:last-of-type').textContent.includes('Both files saved.'))

  console.log('Passed: Milestones 1-5, 7, 8, 9a, 9b (all prior features + multi-step agent loop, live tool timeline, pause/resume/cancel, persistent workflows, destructive approvals in loop)')
}finally{w.close()}
{
  const {wholePcTools,BUILTIN_SCHEMAS}=await import('./src/agent.ts')
  const text=JSON.stringify(wholePcTools(BUILTIN_SCHEMAS.filter(s=>s.name.startsWith('fs_')).map(f=>({type:'function',function:f}))))
  if(/workspace|Relative/i.test(text))throw Error('Whole PC tool descriptions still mention the workspace: '+text)
}

{
  const {makeRequest,stepThinkingBudget,ThinkLoopGuard}=await import('./src/protocol.ts')
  const steps=[{id:'c1',name:'fs_read',args:{path:'a'},status:'ok',output:'x'.repeat(9000)},{id:'c2',name:'fs_read',args:{path:'b'},status:'error',error:'gone'}]
  const sent=makeRequest({id:'t',turns:[{role:'user',text:'q'},{role:'assistant',text:'done',steps}]},'m',false,'High',{temperature:1,topP:1,topK:1}).messages
  if(sent.map(m=>m.role).join()!=='user,assistant,tool,tool,assistant'||sent[1].tool_calls.length!==2||sent[2].content.length>2100||!sent[3].content.includes('gone'))throw Error('Earlier tool calls were not replayed: '+JSON.stringify(sent).slice(0,500))

  // Presence penalty 0 must be omitted so model/engine defaults are not clobbered; non-zero passes through.
  const reqZero=makeRequest({id:'p0',turns:[{role:'user',text:'hi'}]},'Qwen4',true,'High',{temperature:1,topP:.95,topK:20,presencePenalty:0})
  assert.ok(!('presence_penalty' in reqZero))
  const reqCustom=makeRequest({id:'p1',turns:[{role:'user',text:'hi'}]},'Qwen4',true,'High',{temperature:1,topP:.95,topK:20,presencePenalty:1.2})
  assert.equal(reqCustom.presence_penalty,1.2)

  // Mid-thought steering includes an excerpt of what was being thought and drops stale reasoning_content.
  const steeredThought=makeRequest({id:'st1',turns:[
    {role:'user',text:'budget ram'},
    {role:'assistant',text:'',thought:'The i5-4690 uses DDR3, not DDR4, so checking cheap DDR3 kits.',steered:true},
    {role:'user',text:'no bro'}
  ]},'Qwen4',true,'High',{temperature:1,topP:.95,topK:20}).messages
  assert.ok(steeredThought[1].content.includes('nothing was shown to the user yet'))
  assert.ok(steeredThought[1].content.includes('i5-4690 uses DDR3'))
  assert.ok(!('reasoning_content' in steeredThought[1]))

  // Mid-answer steering marks the partial text as interrupted.
  const steeredText=makeRequest({id:'st2',turns:[
    {role:'user',text:'budget ram'},
    {role:'assistant',text:'You should buy DDR4',steered:true},
    {role:'user',text:'no bro'}
  ]},'Qwen4',true,'High',{temperature:1,topP:.95,topK:20}).messages
  assert.ok(steeredText[1].content.includes('You should buy DDR4'))
  assert.ok(steeredText[1].content.includes('[Response interrupted by user steering.]'))

  // Step thinking budgets cap first and follow-up tool steps and shrink across the turn.
  assert.equal(stepThinkingBudget('Off',1,0),undefined)
  assert.equal(stepThinkingBudget('XHigh',1,0),undefined)
  assert.equal(stepThinkingBudget('Low',1,0),1024)
  assert.equal(stepThinkingBudget('Low',2,400),512)
  assert.equal(stepThinkingBudget('High',1,0),4096)
  assert.equal(stepThinkingBudget('High',2,1000),1536)
  assert.equal(stepThinkingBudget('High',5,6000),256)

  // ThinkLoopGuard catches repeated arithmetic/outline micro-loops without false-positiving on short text.
  const guard=new ThinkLoopGuard(120)
  assert.equal(guard.feed('First check: i5-4690 uses DDR3 memory on LGA1150.\n'),false)
  assert.equal(guard.feed('Let me compute $6.81 x 32 = $217.92 total for the kit.\n'),false)
  assert.equal(guard.feed('Wait let me check $6.81 x 32 = $217.92 total for the kit.\n'),false)
  assert.equal(guard.feed('Let me compute $6.81 x 32 = $217.92 total for the kit.\n'),false)
  assert.equal(guard.feed('Let me compute $6.81 x 32 = $217.92 total for the kit.\n'),true)
  assert.equal(guard.fired,true)
}
