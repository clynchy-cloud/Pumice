import {invoke,Channel} from './ipc.ts'

// Offers the voice model. Resolves once dictation can go ahead, with or without it.
let declined=false,installing=false
export async function offerVoiceModel(ask:()=>Promise<boolean>,onProgress:(percent:number)=>void){
  if(installing)return false
  if(declined||await invoke<boolean>('voice_ready'))return true
  if(!await ask()){declined=true;return true}
  installing=true
  try{
    const channel=new Channel<number>()
    channel.onmessage=onProgress
    await invoke('voice_install',{channel})
  }finally{installing=false}
  return false
}

const rate=16000
const maxRecordingMs=120_000

// 16-bit mono WAV, the format both Windows speech and whisper.cpp accept.
export function encodeWav(samples:Float32Array,sampleRate=rate){
  const view=new DataView(new ArrayBuffer(44+samples.length*2))
  const text=(at:number,value:string)=>{for(let i=0;i<value.length;i++)view.setUint8(at+i,value.charCodeAt(i))}
  text(0,'RIFF');view.setUint32(4,36+samples.length*2,true);text(8,'WAVEfmt ')
  view.setUint32(16,16,true);view.setUint16(20,1,true);view.setUint16(22,1,true)
  view.setUint32(24,sampleRate,true);view.setUint32(28,sampleRate*2,true)
  view.setUint16(32,2,true);view.setUint16(34,16,true)
  text(36,'data');view.setUint32(40,samples.length*2,true)
  samples.forEach((s,i)=>view.setInt16(44+i*2,Math.max(-1,Math.min(1,s))*32767,true))
  return new Uint8Array(view.buffer)
}

let recorder:MediaRecorder|null=null
let starting=false
export type DictationState='recording'|'working'|''
// The first call records and the second stops and transcribes. Audio stays on this PC.
export async function dictate(command:string,onState:(state:DictationState)=>void):Promise<string>{
  if(recorder){
    if(recorder.state==='recording')recorder.stop()
    return ''
  }
  if(starting)return ''
  if(!navigator.mediaDevices||typeof MediaRecorder==='undefined')throw Error('Voice input is unavailable in this window.')
  starting=true
  let stream:MediaStream|undefined
  const release=()=>stream?.getTracks().forEach(t=>t.stop())
  try{
    stream=await navigator.mediaDevices.getUserMedia({audio:true}).catch(e=>{
      throw Error(e?.name==='NotFoundError'?'No microphone found.':'Microphone access was refused. Allow it in Windows privacy settings.')
    })
    const chunks:Blob[]=[]
    const active=recorder=new MediaRecorder(stream)
    active.ondataavailable=e=>chunks.push(e.data)
    const stopped=new Promise<void>((resolve,reject)=>{
      active.onstop=()=>resolve()
      active.onerror=()=>reject(Error('Recording failed.'))
    })
    active.start()
    onState('recording')
    const timer=setTimeout(()=>{if(active.state==='recording')active.stop()},maxRecordingMs)
    await stopped.finally(()=>clearTimeout(timer))
    release()
    onState('working')
    // Decoding in a 16 kHz context also resamples.
    const audio=await new OfflineAudioContext(1,1,rate).decodeAudioData(await new Blob(chunks).arrayBuffer())
    const text=await invoke<string>('transcribe',{wav:Array.from(encodeWav(audio.getChannelData(0))),command})
    if(!text.trim())throw Error('No speech recognized.')
    return text.trim()
  }finally{
    release()
    recorder=null
    starting=false
    onState('')
  }
}

let stopSpeaking:(()=>void)|null=null
export function silence(){stopSpeaking?.()}
async function localVoice(){
  if(typeof speechSynthesis==='undefined')return undefined
  // Online voices are skipped so text never leaves this PC.
  const find=()=>{
    const local=speechSynthesis.getVoices().filter(v=>v.localService)
    return local.find(v=>v.default)??local.find(v=>v.lang===navigator.language)??local[0]
  }
  // Voices load lazily on first use.
  return find()??await new Promise<SpeechSynthesisVoice|undefined>(resolve=>{
    const done=()=>{clearTimeout(timer);resolve(find())}
    const timer=setTimeout(done,1500)
    speechSynthesis.addEventListener('voiceschanged',done,{once:true})
  })
}
// Resolves when playback ends or silence() is called.
export async function speak(text:string,command:string){
  silence()
  let cancelled=false
  let finish!:()=>void
  const finished=new Promise<void>(resolve=>{finish=resolve})
  const stop=stopSpeaking=()=>{cancelled=true;finish()}
  let context:AudioContext|undefined
  try{
    if(command.trim()){
      const bytes=await Promise.race([invoke<ArrayBuffer>('speak',{text,command}),finished])
      if(cancelled||!bytes||!bytes.byteLength)return
      context=new AudioContext()
      const source=context.createBufferSource()
      source.buffer=await context.decodeAudioData(bytes)
      source.connect(context.destination)
      source.onended=()=>finish()
      if(!cancelled)source.start()
      await finished
    }else{
      const voice=await localVoice()
      if(!voice)throw Error('No Windows voice is available. Install one in Windows Settings or set a local command.')
      if(cancelled)return
      const line=new SpeechSynthesisUtterance(text)
      line.voice=voice
      let failure=''
      line.onend=()=>finish()
      line.onerror=e=>{
        if(!['canceled','interrupted'].includes(e.error))failure=e.error
        finish()
      }
      speechSynthesis.speak(line)
      await finished
      if(cancelled)speechSynthesis.cancel()
      if(failure)throw Error('Speech playback failed: '+failure)
    }
  }finally{
    void context?.close()
    if(stopSpeaking===stop)stopSpeaking=null
  }
}
