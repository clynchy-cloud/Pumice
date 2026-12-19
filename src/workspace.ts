const SANDBOX_CSP="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none';"
const SANDBOX_META=`<meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${SANDBOX_CSP}">`
function wrapSandboxed(code:string){
  const clean=code.replace(/<base\b[^>]*>/gi,'').replace(/<meta\b[^>]*http-equiv\s*=\s*["']?refresh["']?[^>]*>/gi,'')
  const headIdx=clean.search(/<head\b[^>]*>/i)
  const scriptIdx=clean.search(/<script\b/i)
  if(headIdx>=0 && (scriptIdx<0 || headIdx<scriptIdx))return clean.replace(/<head\b[^>]*>/i,m=>m+SANDBOX_META)
  const htmlIdx=clean.search(/<html\b[^>]*>/i)
  if(htmlIdx>=0 && (scriptIdx<0 || htmlIdx<scriptIdx))return clean.replace(/<html\b[^>]*>/i,m=>`${m}<head>${SANDBOX_META}</head>`)
  return `<!doctype html><html><head>${SANDBOX_META}<style>body{margin:16px;font-family:'Segoe UI',system-ui,sans-serif;}</style></head><body>${clean}</body></html>`
}

export type TreeEntry={name:string,path:string,dir:boolean,children?:TreeEntry[]}
export type SnapshotMeta={id:string,at:string,path:string,reason:string,existed:boolean}
export type DiffLine={type:'ctx'|'add'|'del',text:string}
export type DiffHunk={
  id:number
  oldStart:number
  oldCount:number
  newStart:number
  newCount:number
  lines:DiffLine[]
  status:'pending'|'accepted'|'rejected'
}
export type PendingChange={
  id:string
  path:string
  original:string
  proposed:string
  hunks:DiffHunk[]
  isNew:boolean
}

const EXT_LANG:Record<string,string>={
  ts:'typescript',tsx:'typescript',js:'javascript',jsx:'javascript',mjs:'javascript',
  rs:'rust',py:'python',json:'json',html:'xml',htm:'xml',svg:'xml',xml:'xml',
  css:'css',sh:'bash',bash:'bash',ps1:'powershell',c:'cpp',h:'cpp',cpp:'cpp',hpp:'cpp',
  lua:'lua',luau:'lua'
}

export function langForPath(path:string){
  const ext=path.split('.').pop()?.toLowerCase()??''
  return EXT_LANG[ext]||''
}

// Myers-style LCS line diff grouped into individually accept/rejectable hunks.
export function computeHunks(oldText:string,newText:string):DiffHunk[]{
  const a=oldText?oldText.replace(/\r\n/g,'\n').split('\n'):[]
  const b=newText?newText.replace(/\r\n/g,'\n').split('\n'):[]
  // Trim common prefix & suffix for speed on large files.
  let pre=0
  while(pre<a.length && pre<b.length && a[pre]===b[pre])pre++
  let suf=0
  while(suf<a.length-pre && suf<b.length-pre && a[a.length-1-suf]===b[b.length-1-suf])suf++
  const am=a.slice(pre,a.length-suf)
  const bm=b.slice(pre,b.length-suf)

  const ops:DiffLine[]=[]
  for(let i=0;i<pre;i++)ops.push({type:'ctx',text:a[i]})

  if(am.length*bm.length<=400_000){
    const m=am.length,n=bm.length
    const dp=new Int32Array((m+1)*(n+1))
    for(let i=m-1;i>=0;i--){
      for(let j=n-1;j>=0;j--){
        dp[i*(n+1)+j]=am[i]===bm[j]
          ?dp[(i+1)*(n+1)+(j+1)]+1
          :Math.max(dp[(i+1)*(n+1)+j],dp[i*(n+1)+(j+1)])
      }
    }
    let i=0,j=0
    while(i<m && j<n){
      if(am[i]===bm[j]){ops.push({type:'ctx',text:am[i]});i++;j++}
      else if(dp[(i+1)*(n+1)+j]>=dp[i*(n+1)+(j+1)]){ops.push({type:'del',text:am[i]});i++}
      else{ops.push({type:'add',text:bm[j]});j++}
    }
    while(i<m){ops.push({type:'del',text:am[i++]})}
    while(j<n){ops.push({type:'add',text:bm[j++]})}
  }else{
    for(const l of am)ops.push({type:'del',text:l})
    for(const l of bm)ops.push({type:'add',text:l})
  }
  for(let i=a.length-suf;i<a.length;i++)ops.push({type:'ctx',text:a[i]})

  // Group non-context runs with up to 2 context lines around them.
  const hunks:DiffHunk[]=[]
  let idx=0,oldLine=1,newLine=1
  while(idx<ops.length){
    if(ops[idx].type==='ctx'){oldLine++;newLine++;idx++;continue}
    const startIdx=Math.max(0,idx-2)
    let endIdx=idx
    while(endIdx<ops.length){
      if(ops[endIdx].type!=='ctx'){endIdx++;continue}
      let ctxRun=0
      while(endIdx+ctxRun<ops.length && ops[endIdx+ctxRun].type==='ctx')ctxRun++
      if(ctxRun<=4 && endIdx+ctxRun<ops.length){endIdx+=ctxRun;continue}
      endIdx=Math.min(ops.length,endIdx+2)
      break
    }
    const slice=ops.slice(startIdx,endIdx)
    const preCtx=idx-startIdx
    const oStart=oldLine-preCtx
    const nStart=newLine-preCtx
    let oCount=0,nCount=0
    for(const l of slice){
      if(l.type!=='add')oCount++
      if(l.type!=='del')nCount++
    }
    hunks.push({
      id:hunks.length+1,
      oldStart:oStart,oldCount:oCount,newStart:nStart,newCount:nCount,
      lines:slice,status:'pending'
    })
    for(let k=idx;k<endIdx;k++){
      if(ops[k].type!=='add')oldLine++
      if(ops[k].type!=='del')newLine++
    }
    idx=endIdx
  }
  return hunks
}

export function applyAcceptedHunks(original:string,hunks:DiffHunk[]):string{
  const src=original?original.replace(/\r\n/g,'\n').split('\n'):[]
  const out:string[]=[]
  let cursor=1 // 1-based line number in src
  for(const h of hunks){
    while(cursor<h.oldStart && cursor<=src.length){
      out.push(src[cursor-1]);cursor++
    }
    if(h.status==='accepted'){
      for(const l of h.lines){
        if(l.type!=='del')out.push(l.text)
      }
      cursor=h.oldStart+h.oldCount
    }else{
      for(const l of h.lines){
        if(l.type!=='add')out.push(l.text)
      }
      cursor=h.oldStart+h.oldCount
    }
  }
  while(cursor<=src.length){out.push(src[cursor-1]);cursor++}
  const joined=out.join('\n')
  return original.endsWith('\n')&&!joined.endsWith('\n')?joined+'\n':joined
}

// Parse AI-generated file changes from fenced code blocks like ```ts:src/app.ts or ```file:index.html or leading // file: path
export function extractFileChanges(markdown:string):{path:string,content:string}[]{
  const found:Map<string,string>=new Map()
  const fenceRe=/(?:```|~~~)([^\n]*)\n([\s\S]*?)(?:\n(?:```|~~~)|$)/g
  for(const m of markdown.matchAll(fenceRe)){
    const info=(m[1]??'').trim()
    let body=m[2]??''
    let path=''
    const infoColon=info.match(/^(?:[\w+-]+:)?([^\s"'`]+\.[a-zA-Z0-9_-]+)$/)
    const infoAttr=info.match(/(?:file|path)\s*=\s*["']?([^\s"'`]+)["']?/i)
    if(infoAttr)path=infoAttr[1]
    else if(infoColon && info.includes(':'))path=infoColon[1]
    else{
      const firstLine=body.split('\n',1)[0]??''
      const commentPath=firstLine.match(/^(?:\/\/|#|<!--|\/\*)\s*(?:file|path)\s*:\s*([^\s*<>]+)\s*(?:-->|\*\/)?$/i)
      if(commentPath){
        path=commentPath[1]
        body=body.slice(firstLine.length+1)
      }
    }
    path=path.replace(/^['"`]|['"`]$/g,'').replace(/^\.\//,'').replace(/\\/g,'/')
    if(path && !path.includes('..') && !path.startsWith('/') && !/^[a-zA-Z]:/.test(path)){
      found.set(path,body)
    }
  }
  return Array.from(found,([path,content])=>({path,content}))
}

export function isShellCode(lang:string){
  return ['bash','sh','shell','powershell','ps1','pwsh','cmd','bat'].includes(lang.trim().toLowerCase())
}

export function buildWorkspaceContext(root:string,files:{path:string,content:string}[]){
  if(!files.length)return ''
  const blocks=files.map(f=>`File: ${f.path}\n\`\`\`${langForPath(f.path)}\n${f.content}\n\`\`\``).join('\n\n')
  return `[Coding Workspace: ${root}]\n`+
    `To propose edits to workspace files, output fenced blocks tagged with the relative path like \`\`\`ts:src/app.ts or \`\`\`html:index.html.\n\n`+
    blocks
}

export function buildSandboxRunDoc(entryPath:string,entryContent:string,extraFiles:Record<string,string>={}){
  const lower=entryPath.toLowerCase()
  const consoleHarness=`<style>.pumice-console{position:fixed;bottom:0;left:0;right:0;max-height:32vh;overflow:auto;background:#0d0d10ee;color:#e5e5ea;font:12px/1.5 Consolas,monospace;border-top:1px solid #2e2e34;padding:6px 10px;margin:0;z-index:99999}.pumice-console:empty{display:none}.pumice-console .err{color:#ff8f80}</style><pre id="__bc" class="pumice-console"></pre><script>(function(){const el=document.getElementById('__bc');const push=(cls,args)=>{const d=document.createElement('div');if(cls)d.className=cls;d.textContent=args.map(a=>typeof a==='object'?JSON.stringify(a):String(a)).join(' ');el.appendChild(d)};const oLog=console.log,oErr=console.error;console.log=(...a)=>{push('',a);oLog.apply(console,a)};console.error=(...a)=>{push('err',a);oErr.apply(console,a)};window.onerror=(m)=>push('err',[m])})()</script>`
  if(lower.endsWith('.html')||lower.endsWith('.htm')){
    let html=entryContent
    // Inline relative local <link rel="stylesheet" href="..."> and <script src="..."> from workspace
    html=html.replace(/<link\b[^>]*href=["']([^"']+)["'][^>]*>/gi,(full,href:string)=>{
      const key=href.replace(/^\.\//,'')
      return extraFiles[key]!==undefined?`<style>${extraFiles[key]}</style>`:full
    })
    html=html.replace(/<script\b[^>]*src=["']([^"']+)["'][^>]*><\/script>/gi,(full,src:string)=>{
      const key=src.replace(/^\.\//,'')
      return extraFiles[key]!==undefined?`<script>${extraFiles[key]}</script>`:full
    })
    return wrapSandboxed(html+consoleHarness)
  }
  if(lower.endsWith('.css')){
    return wrapSandboxed(`<style>${entryContent}</style><div class="preview-demo"><h1>CSS Preview</h1><p>Active stylesheet: ${entryPath}</p><button>Button</button></div>`)
  }
  return wrapSandboxed(`<div id="app"></div>${consoleHarness}<script>\n${entryContent}\n</script>`)
}
