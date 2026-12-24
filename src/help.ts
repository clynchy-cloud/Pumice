import {preferences} from './state'

// Keyed by element ID. Keys with a colon, or with no matching ID, belong to controls built at run time.
export const settingHelp:Record<string,string>={
  // Engine
  engineSummary:'An engine is the program that runs AI models on your PC. Pumice can install one for you, or use one you already have.',
  engineRefresh:'Asks GitHub again for the newest version of each engine.',
  engineGpu:'The graphics card Pumice found. It decides which engine and build are recommended.',
  welcomeGpu:'The graphics card Pumice found. It decides which engine and build are recommended. Without one, models still run on the processor.',
  welcomeManual:'Closes this window and opens the engine settings, where you can enter paths or connect to a server such as Ollama.',
  'engine:llama.cpp':'The most widely used engine. It runs GGUF models, which is the format Discover downloads. CUDA is its fastest build on NVIDIA cards, Vulkan is a small build for almost any card, and ROCm can be faster on newer AMD Radeon cards.',
  'engine:basalt':'A fast engine made only for RTX 50-series cards. It needs some NVIDIA and Python parts, which Pumice lists after installing it.',
  'engine:basalt-ada':'A version of Basalt made for RTX 40-series cards. It needs some NVIDIA and Python parts, which Pumice lists after installing it.',
  'engine:basalt-ampere':'A version of Basalt made for RTX 30-series and RTX A-series cards. Choose model packs without hardware FP8 (hc_fp8 or mxfp8 in their details), because those need an RTX 40- or 50-series card. Pumice lists any NVIDIA and Python parts it still needs after installing it.',
  'engine:strata':'Best for models that are far bigger than your graphics memory. It has its own app, where you choose and download models.',
  backend:'The program that runs the AI model. Keep “Local binaries” to let Pumice start it for you, or pick a server that is already running.',
  'backend:managed':'Pumice starts and stops the AI engine on this PC for you. The best choice if you are not sure.',
  'backend:basalt':'Connects to a Basalt server that is already running.',
  'backend:strata':'Connects to a Strata server that is already running.',
  'backend:llama':'Connects to llama-server, the server program that comes with llama.cpp.',
  'backend:studio':'Connects to LM Studio. Turn on its local server first.',
  'backend:ollama':'Connects to Ollama, a popular app for running models locally. Start Ollama first.',
  'backend:compatible':'Connects to any other server that uses the same request format as OpenAI. Pick this if yours is not listed.',
  advancedPaths:'Where your AI engines and model files are stored. Fill in only the engines you use.',
  'path:basalt':'The Basalt program file (.exe) that Pumice runs. Only needed for Basalt models.',
  'path:models':'The folder that holds your .basalt model files. Models found here appear in the model picker.',
  'path:strata':'The file that starts Strata. Only needed for Strata models.',
  'path:strataData':'The main folder Strata works from and keeps its data in. Only needed for Strata models.',
  'path:profiles':'The folder of Strata profiles, which are saved launch settings for each model. They appear in the model picker.',
  'path:llamaBinary':'The llama-server program file from llama.cpp. Pumice runs it to load GGUF models.',
  'path:gguf':'The folder that holds your GGUF models, a common file format for local AI. They appear in the model picker. Leave it blank to use the models\\gguf folder in Pumice’s data folder.',
  serverUrl:'The web address of your AI server. Servers on this PC start with http://127.0.0.1, followed by a port number.',
  serverSecret:'A password some servers ask for. Leave it blank if yours does not need one. Windows stores it securely.',
  clearSecret:'Deletes the saved API key when you press Save connection.',
  fallbackContext:'How much text the model can remember at once, in tokens. Used only if the server does not report it. 4096 is a safe default.',
  saveConnection:'Saves the choices on this tab. Close and reopen Pumice to start using them.',
  detectServers:'Looks for AI servers already running on this PC. Nothing is sent over the internet.',
  detectedServer:'Fills in this server’s details for you. Press Save connection to keep them.',
  // Generation
  maxOutput:'The maximum length of a single reply (in tokens—roughly ¾ of a word each). Increase this if long answers get cut off. A reply can never be longer than the space left in the model’s context, and thinking counts too.',
  temperature:'Controls creativity vs. focus. Lower (0.2–0.5) gives predictable, factual answers; higher (0.8–1.2) makes replies more varied and creative.',
  topP:'Limits the AI to the most likely words whose combined odds add up to this number. 0.95 is a safe default; lower makes answers tighter.',
  topK:'Only considers the top K most likely next words at each step. Lower values reduce weird word choices; 20–40 is a good everyday range.',
  presencePenalty:'Defaults to 0 with reasoning on or off. Increase it to discourage repetition. Enter 1.5 if your model recommends it.',
  advancedSamplingTitle:'Optional controls for the current reasoning mode. Pumice skips unsupported settings.',
  minP:'Drops choices below a fraction of the most likely token. Try 0.05. Blank or 0 uses the engine default.',
  repeatPenalty:'Discourages repeated tokens. Use 1 for neutral or try 1.1. Blank uses the engine default.',
  seed:'Use a positive whole number to repeat a sampling sequence on supported engines. Blank lets the engine choose.',
  stopSequences:'Stops generation at the first match. Only the first four nonempty entries are used. Separate them with commas or new lines.',
  resetGeneration:'Resets Max output and sampling for both reasoning modes, including stop sequences. Keeps your system prompt.',
  readOnlyLock:'Blocks file writes, deletes, Python and mutating MCP calls. Keeps your saved choices. Only use trusted MCP servers.',
  serverPolicy:'Same as above follows the setting for all added tools. Ask first always asks. Read-only lock takes priority.',
  preset:'Quick starter profiles that fill in the system prompt for new chats. Your sampling settings stay the same.',
  'preset:Custom':'Your own system prompt. Pumice selects this when you edit the box below.',
  'preset:Default':'No extra instructions. The AI answers in its normal style.',
  'preset:Concise':'Asks for short, direct answers that keep the important details.',
  'preset:Developer':'Asks the AI to act as a coding assistant that explains its choices and gives tested examples when it can.',
  system:'Behind-the-scenes instructions the AI follows for the whole chat—like setting a role, tone, or rules. Changes apply to new chats.',
  // Look
  theme:'Changes the background colors across Pumice. Picking a theme also switches to its matching accent color.',
  accents:'The highlight color for buttons and selected items. Click one to try it.',
  accentPick:'Choose any highlight color you like, instead of the ready-made ones above.',
  accentHex:'The highlight color as a six-digit code, such as #ffa472. Handy for matching a color exactly.',
  fontFamily:'The typeface used across Pumice. Pick one from the list or type the name of any font installed on this PC.',
  chatSize:'How large chat text appears. Lower fits more on screen; higher is easier to read. The default is 15px.',
  chatWidth:'How wide the conversation can get. Lower gives shorter lines; higher uses more of a big screen. The default is 840px.',
  // Context
  autoCompact:'When a chat has nearly filled the AI’s memory, older messages are summarized to make room. Leave this on for long chats.',
  coldNotice:'Warns you when the AI may need to re-read a long chat, which makes the next reply slow to start.',
  notifications:'Shows a Windows notification for things like a finished reply while you are using another window.',
  sound:'Plays a short sound when a reply finishes. Turning it on plays a sample.',
  // System
  shortcut:'Opens a floating conversation from any app. It stays separate until you quit Pumice. Click here and press a shortcut, such as Ctrl+Alt+C. Backspace turns it off.',
  closeBehavior:'What the X button does while a model is using your graphics memory (VRAM). Asking changes nothing until you choose. Hiding to the tray keeps the VRAM in use. Unloading frees it. With no model loaded, Pumice just closes.',
  'closeBehavior:ask':'Shows a choice each time you close Pumice with a model loaded. The model keeps its VRAM until you pick.',
  'closeBehavior:tray':'Hides Pumice by the clock and keeps the model in VRAM, so it is ready when you come back. Games and other apps have less VRAM meanwhile.',
  'closeBehavior:unload_quit':'Saves your chat, frees the VRAM and closes Pumice. The model has to load again next time.',
  checkUpdates:'Looks for a new version when Pumice starts, at most once a day. Nothing installs until you click.',
  checkNow:'Looks for a new version once, right now. Nothing installs until you click.',
  sttCommand:'The program that turns your speech into text. Leave it blank to use the downloaded voice model, or Windows speech recognition if you have not downloaded it.',
  ttsCommand:'The program that reads replies aloud. Leave it blank to use a Windows voice.',
  // Backups
  'path:backup':'Where backups and exported chats are saved. A folder on another drive protects you if this one fails.',
  saveFolder:'Saves the backup folder above. Close and reopen Pumice to start using it.',
  backupHours:'How often Pumice saves a backup by itself while it is open. It skips a backup if nothing has changed. Daily suits most people.',
  backupKeep:'How many automatic backups to keep before the oldest is deleted. Higher goes back further but uses more space. Manual backups are never removed.',
  backup:'Saves a copy of your chats and settings right now.',
  exportMd:'Saves the open chat as a readable text file in your backup folder. Good for notes or sharing.',
  exportJson:'Saves the open chat as a data file in your backup folder. Good for use in other programs.',
  restoreOpen:'Shows your saved backups so you can go back to an earlier one. Nothing changes until you pick one.',
  restoreClose:'Goes back to the backup settings without restoring anything.',
  restoreBackup:'Replaces your current chats and settings with this backup. Pumice saves a copy of the current ones first.',
  // Main window
  launch:'Loads the model shown on the left into memory so you can chat.',
  unload:'Unloads the model and gives its graphics memory back, for example before a game. Loading it again takes a moment.',
  effort:'How long the AI thinks before it answers. Off replies straight away. Low thinks briefly, Medium a bit longer, High longer still and XHigh as long as it needs. Longer thinking helps with hard problems but takes more time and tokens. Some engines and models treat every level the same.',
  chooseWorkspace:'Choose the folder that file tools can access. Pumice remembers it. Existing tool permissions still apply.',
  wsOpenDir:'Choose a folder, or open the path you typed. Press Enter to open a typed path.',
  wsWholePc:'Let the AI’s file tools reach every drive, not just this folder, and check this PC itself. Your tool permissions still apply. Off again when you restart Pumice.',
  approvalsBtn:'Choose when Pumice asks before using tools. Applies to all chats and manual tool runs.',
  approvalSettings:'Choose which tools can run, set server permissions or turn on the read-only lock.',
  agentToggle:'Turn Agent on before asking for file edits or tool use. Choosing a workspace or an approval mode alone does not enable tools. Look for a tool card to confirm each action.',
  compact:'Summarizes older messages to free up the AI’s memory in a long chat. Pinned messages are kept as they are.',
  speed:'Tokens per second: how fast the AI writes. A token is about ¾ of a word, so 10 or more feels comfortable to read.',
  latency:'Time to first token: how long you waited before the reply started. Long chats take longer, because the AI reads them first.',
  usage:'How much of the AI’s memory this chat uses, out of the most it can hold. When it fills up, compact the chat or start a new one.',
  ram:'Normal memory in use on this PC, by every app. Models that do not fit on the graphics card use some of it.',
  mtp:'How often the engine’s guesses about the next words were right. Higher means faster replies.',
  'message:speak':'Reads this reply aloud. Choose the voice in Settings › System.',
  'message:pin':'Keeps this message word for word when older messages are summarized.',
  'message:unpin':'This message is pinned. Unpin it to let it be summarized with older messages.',
  'message:branch':'Goes back to this message and opens the branch map. Your next message starts a new path, and the old one is kept.',
  // Discover
  hubSuggested:'Chat models published by Unsloth that should run well on this PC. The estimate uses your graphics card and RAM at about 4 bits per weight.',
  hubMoe:'Mixture-of-experts models use only part of the model for each word. They stay fairly quick even when some of the model sits in normal memory.',
  hubMemory:'Models with a built-in lookup table of word sequences, also called Engram. Some engines keep that table in normal memory or on disk to save VRAM. Check that your engine supports the model.',
  hubFits:'Shows only files that should fit entirely on your graphics card.',
  hubHardware:'Memory on this PC. Each file is checked at its full size plus 15% (at least 1.5 GiB) for the engine and your conversation.',
  hubChoose:'Picks the folder where GGUF models are kept. It takes effect now, and the model picker looks there too.',
  hubCopy:'Copies the direct download link, or one link per file when the model is split.',
  hubLink:'Opens this model’s page in your browser.',
  hubAuxSummary:'Helper files that cannot chat by themselves. Vision projectors let some models see images, and MTP files can speed up some engines.',
  rescan:'Finds new or moved models. Local results are remembered across restarts. Checks Downloads, LM Studio, local caches and common model folders on connected drives.',
  // Tools & MCP
  toolsTabPerms:'Choose what the AI may do on this PC, and when it must ask you first.',
  allowAll:'Sets every tool to Always allow. Pumice asks you to confirm first.',
  toolsTabMcp:'MCP servers are small programs that give the AI extra tools, such as access to another app.',
  toolsTabWf:'Saved prompts that can use tools over several steps. Handy for tasks you repeat.',
  toolsTabRun:'Try a single tool yourself, without the AI.',
  agentMaxSteps:'How many times in a row the AI may use tools before it has to answer. 6 suits simple tasks; more intense ones usually need more.',
  destructive:'This tool can change or delete things. It pauses and shows you exactly what it will do before it runs, unless you choose Full access.',
  approval:'Nothing runs until you approve it. Check the details below first.',
  permMode:'Always allow: runs when your approval mode permits. File changes, Python and MCP still ask first unless the approval mode is Full access. Ask first: shows you the request and waits. Disabled: the AI cannot use it.',
  'perm:fs_list':'Sees the names of files and folders inside your open workspace folder. It does not open them.',
  'perm:fs_read':'Reads text files inside your open workspace folder. It cannot read anything outside that folder.',
  'perm:fs_search':'Looks for words inside the files of your open workspace folder.',
  'perm:fs_write':'Creates a file or replaces one in your workspace folder. Pumice saves a snapshot first, so you can go back.',
  'perm:edit_file':'Replace exact text in an existing workspace file. Review the changes before approving. Pumice saves a snapshot first.',
  'perm:fs_delete':'Deletes a file from your workspace folder. Pumice saves a snapshot first, so you can restore it.',
  'perm:python_exec':'Runs Python code on this PC. The code can reach your files and the internet just like you can, so read it before you approve.',
  'perm:run_command':'Commands start in the workspace with your user permissions. They can access other files and the internet. Review each argument before approving.',
  'perm:web_search':'Searches the web with DuckDuckGo. Your search words leave this PC. Off until you turn it on.',
  'perm:web_fetch':'Downloads a public web page and reads its text. The site can see the visit. Off until you turn it on.',
  'perm:mcp_read':'Uses tools from your MCP servers that only look things up. Each call asks you first.',
  'perm:mcp_write':'Uses tools from your MCP servers that can change things, such as sending or deleting. Each call asks you first.',
  mcpAdd:'Adds a local MCP server, a small program that gives the AI extra tools. Only add programs you trust.',
  'mcp:enable':'Turns this server on or off without removing it.',
  'mcp:discover':'Starts the server and lists the tools it offers. Pumice remembers the list until you change the server’s command.',
  'mcp:remove':'Removes this server from Pumice. The program itself stays on your PC.',
  'mcp:call':'Runs this tool yourself. You can fill in its inputs first.',
  'mcp:name':'Any name that helps you recognize this server.',
  'mcp:command':'The program that starts the server, such as python or npx. Its setup guide will say.',
  'mcp:args':'Extra words the program needs to start, one per line. Copy them from the server’s setup guide.',
  wfAdd:'Saves a prompt you can run again later, with its own tools and step limit.',
  'wf:run':'Sends this workflow to the AI in the open chat. It asks for any blanks first.',
  'wf:edit':'Changes the name, prompt, tools or step limit.',
  'wf:delete':'Deletes this workflow right away. It cannot be undone.',
  'wf:name':'A short name for your list of workflows.',
  'wf:description':'A reminder for yourself. The AI does not see it.',
  'wf:maxSteps':'How many times in a row this workflow may use tools before it has to answer.',
  'wf:tools':'Limits the workflow to these tools. Leave it blank to allow every tool you have enabled.',
  'wf:prompt':'The message sent to the AI. Anything in {{double braces}} becomes a box to fill in when you run it.',
  toolRunSelect:'The tool to try. Its permission setting still applies.',
  toolRunExec:'Runs the selected tool with the inputs below. It may ask you to approve it first.',
  toolRunArgs:'The inputs for the tool, written as JSON. An example is filled in when you pick a tool.',
  toolRunScope:'The permission this tool has now. Change it in the Perms tab.',
  toolInsertDraft:'Copies the result into your message box so you can ask the AI about it.'
}

export function explain(control:HTMLElement,key:string){
  if(settingHelp[key])explainText(control,settingHelp[key])
}
export function explainText(control:HTMLElement,text:string){
  control.setAttribute('aria-description',text)
  // A native title would open a second tooltip. Icon buttons still need it as their name.
  if(control.title&&!control.matches('input')){
    if(!control.textContent?.trim()&&!control.hasAttribute('aria-label'))control.setAttribute('aria-label',control.title)
    control.removeAttribute('title')
  }
  const label=(control as HTMLInputElement).labels?.[0]
  // The first control in a label explains the whole row. Any other explains only itself.
  if(label&&!label.dataset.tooltip){
    label.dataset.tooltip=text
    if(label.contains(control))return
  }
  // Plain text needs a tab stop so the keyboard can reach its explanation.
  if(control.matches('span,strong')&&!control.closest('button,label,summary'))control.tabIndex=0
  control.dataset.tooltip=text
}

const delay=200,gap=8
export function wireHelp(){
  for(const key of Object.keys(settingHelp)){
    const control=document.getElementById(key)
    if(control)explain(control,key)
  }
  const tip=document.createElement('div')
  tip.id='settingTip'
  tip.setAttribute('role','tooltip')
  // A manual popover sits in the top layer, above dialogs and other popovers.
  tip.setAttribute('popover','manual')
  tip.hidden=true
  document.body.append(tip)

  let shown:HTMLElement|null=null,next:HTMLElement|null=null,timer=0
  function show(row:HTMLElement|null){
    clearTimeout(timer)
    timer=0
    shown=row?.isConnected&&!row.closest('[hidden]')?row:null
    tip.hidePopover?.()
    tip.hidden=!shown
    if(!shown)return
    tip.textContent=shown.dataset.tooltip!
    // An open dialog makes everything outside it inert, so the tooltip moves in with its row.
    const host=shown.closest('dialog,[popover]')??document.body
    if(tip.parentElement!==host)host.append(tip)
    tip.showPopover?.()
    const at=shown.getBoundingClientRect(),{width,height}=tip.getBoundingClientRect()
    const drawer=shown.closest('#preferences,#tools')
    const beside=drawer?drawer.getBoundingClientRect().left-width-gap:-1
    const above=at.top-height-gap
    const left=beside>=gap?beside:at.left
    const top=beside>=gap?at.top:above>=gap?above:at.bottom+gap
    tip.style.left=Math.max(gap,Math.min(left,innerWidth-width-gap))+'px'
    tip.style.top=Math.max(gap,Math.min(top,innerHeight-height-gap))+'px'
  }
  // One delay covers showing, switching and hiding, so the pointer has time to reach the box.
  function queue(row:HTMLElement|null){
    clearTimeout(timer)
    timer=0
    next=row
    if(next!==shown)timer=window.setTimeout(()=>show(next),delay)
  }
  const rowOf=(target:EventTarget|null)=>target instanceof Element?target.closest<HTMLElement>('[data-tooltip]'):null
  document.addEventListener('mouseover',e=>{
    if(tip.contains(e.target as Node))return queue(shown)
    // Path boxes already show their full value in a native tooltip.
    queue((e.target as HTMLElement).matches('input[title]:not([title=""])')?null:rowOf(e.target))
  })
  document.documentElement.addEventListener('mouseleave',()=>queue(null))
  document.addEventListener('focusin',e=>queue(rowOf(e.target)))
  document.addEventListener('focusout',()=>queue(null))
  // A click has done its job, and often removes or covers the row.
  document.addEventListener('click',()=>show(null),true)
  // The box can cover the composer; a press on it goes to whatever lies underneath.
  tip.addEventListener('pointerdown',e=>{
    show(null)
    const under=document.elementFromPoint(e.clientX,e.clientY)
    if(!(under instanceof HTMLElement))return
    e.preventDefault()
    under.focus()
    under.click()
  })
  tip.addEventListener('toggle',e=>{if((e as ToggleEvent).newState==='closed')tip.hidden=true})
  // Tabbing to a control can scroll it into view, so a pending tooltip waits instead of being dropped.
  const moved=(e:Event)=>{
    const row=shown??(timer?next:null)
    if(!row||e.target instanceof Node&&!e.target.contains(row))return
    const waiting=timer?next:null
    show(null)
    if(waiting)queue(waiting)
  }
  document.addEventListener('scroll',moved,true)
  window.addEventListener('resize',moved)
  window.addEventListener('keydown',e=>{
    if(e.key!=='Escape')return
    const open=!tip.hidden
    show(null)
    // The first Escape closes only the tooltip. Ctrl+Esc still closes Settings.
    if(open&&!e.ctrlKey){e.preventDefault();e.stopPropagation()}
  },true)
}
