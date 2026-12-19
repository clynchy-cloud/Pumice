import {preferences} from './state'

// Keyed by element ID. Keys with a colon belong to controls built at run time.
export const settingHelp:Record<string,string>={
  // Engine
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
  'path:gguf':'The folder that holds your GGUF models, a common file format for local AI. They appear in the model picker.',
  serverUrl:'The web address of your AI server. Servers on this PC start with http://127.0.0.1, followed by a port number.',
  serverSecret:'A password some servers ask for. Leave it blank if yours does not need one. Windows stores it securely.',
  clearSecret:'Deletes the saved API key when you press Save connection.',
  fallbackContext:'How much text the model can remember at once, in tokens. Used only if the server does not report it. 4096 is a safe default.',
  saveConnection:'Saves the choices on this tab. Close and reopen Pumice to start using them.',
  detectServers:'Looks for AI servers already running on this PC. Nothing is sent over the internet.',
  detectedServer:'Fills in this server’s details for you. Press Save connection to keep them.',
  // Generation
  maxOutput:'The maximum length of a single reply (in tokens—roughly ¾ of a word each). Increase this if long answers get cut off. The limit is 32,768, and thinking counts too.',
  temperature:'Controls creativity vs. focus. Lower (0.2–0.5) gives predictable, factual answers; higher (0.8–1.2) makes replies more varied and creative.',
  topP:'Limits the AI to the most likely words whose combined odds add up to this number. 0.95 is a safe default; lower makes answers tighter.',
  topK:'Only considers the top K most likely next words at each step. Lower values reduce weird word choices; 20–40 is a good everyday range.',
  presencePenalty:'Encourages the AI to introduce new topics instead of repeating itself. Leave at 0 for normal chat; raise slightly (0.2–0.6) if replies loop.',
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
  shortcut:'Opens a new chat from any app. Click the box and press a key combination, such as Ctrl+Alt+P. Backspace turns it off.',
  checkUpdates:'Looks for a new version when Pumice starts, at most once a day. Nothing installs until you click.',
  checkNow:'Looks for a new version once, right now. Nothing installs until you click.',
  sttCommand:'The program that turns your speech into text. Leave it blank to use the one built into Windows.',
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
  restoreBackup:'Replaces your current chats and settings with this backup. Pumice saves a copy of the current ones first.'
}

export function explain(control:HTMLElement,key:string){
  const text=settingHelp[key]
  if(!text)return
  control.setAttribute('aria-description',text)
  const label=(control as HTMLInputElement).labels?.[0]
  // The first control in a label explains the whole row. Any other explains only itself.
  if(label&&!label.dataset.tooltip){
    label.dataset.tooltip=text
    if(label.contains(control))return
  }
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
  tip.hidden=true
  document.body.append(tip)

  let shown:HTMLElement|null=null,next:HTMLElement|null=null,timer=0
  function show(row:HTMLElement|null){
    clearTimeout(timer)
    timer=0
    shown=row?.isConnected&&!row.closest('[hidden]')?row:null
    tip.hidden=!shown
    if(!shown)return
    tip.textContent=shown.dataset.tooltip!
    const at=shown.getBoundingClientRect(),{width,height}=tip.getBoundingClientRect()
    const beside=preferences.getBoundingClientRect().left-width-gap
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
  const rowOf=(target:EventTarget|null)=>(target as Element).closest<HTMLElement>('[data-tooltip]')
  // Path boxes already show their full value in a native tooltip.
  preferences.addEventListener('mouseover',e=>queue((e.target as HTMLElement).matches('input[title]:not([title=""])')?null:rowOf(e.target)))
  preferences.addEventListener('mouseleave',()=>queue(null))
  preferences.addEventListener('focusin',e=>queue(rowOf(e.target)))
  preferences.addEventListener('focusout',()=>queue(null))
  tip.addEventListener('mouseenter',()=>queue(shown))
  tip.addEventListener('mouseleave',()=>queue(null))
  // Tabbing to a control can scroll it into view, so a pending tooltip waits instead of being dropped.
  const moved=()=>{
    const waiting=timer?next:null
    show(null)
    if(waiting)queue(waiting)
  }
  document.getElementById('settingsScroll')!.addEventListener('scroll',moved)
  window.addEventListener('resize',moved)
  window.addEventListener('keydown',e=>{
    if(e.key!=='Escape')return
    const open=!tip.hidden
    show(null)
    // The first Escape closes only the tooltip. Ctrl+Esc still closes Settings.
    if(open&&!e.ctrlKey){e.preventDefault();e.stopPropagation()}
  },true)
}
