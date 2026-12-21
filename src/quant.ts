export function size(bytes:number){
  if(!bytes)return '—'
  const power=Math.min(4,Math.max(0,Math.floor(Math.log2(bytes)/10)))
  return (bytes/1024**power).toFixed(power?1:0)+' '+['B','KiB','MiB','GiB','TiB'][power]
}

const bits:Record<string,string>={
  1:'About 1 bit per weight. The smallest and least accurate choice. Expect mistakes.',
  2:'About 2 bits per weight. Very small, with a clear drop in quality.',
  3:'About 3 bits per weight. Small, with some loss of quality. Useful when 4-bit does not fit.',
  4:'About 4 bits per weight. The usual balance of quality, speed and size.',
  5:'About 5 bits per weight. Slightly better answers than 4-bit, and a larger file.',
  6:'About 6 bits per weight. Close to the original quality, and a large file.',
  8:'About 8 bits per weight. Almost the same quality as the original, at about twice the size of 4-bit.'
}
// Plain-English meaning of a compression label such as Q4_K_M.
export function quantHelp(label:string){
  if(/F(P)?16$/.test(label))return label+': 16 bits per weight, the original or near-original quality. Very large, and rarely worth it for chatting.'
  if(/F(P)?32$/.test(label))return label+': 32 bits per weight. The largest format, meant for converting models rather than chatting.'
  const n=label.match(/\d/)?.[0]
  if(!n||!bits[n])return 'The file name does not say how this model is compressed.'
  return label+': '+bits[n]
    +(label.includes('IQ')?' IQ files keep more quality at small sizes but can run slower on the CPU.':'')
    +(label.startsWith('UD-')?' UD means the most important parts get extra bits.':'')
}

export type Fit='gpu'|'hybrid'|'large'|'unknown'
const room='The estimate covers the whole model plus 15% (at least 1.5 GiB) for the engine and your conversation.'
export const fits:Record<Fit,[string,string]>={
  gpu:['Fits GPU','The whole model should fit in your graphics card’s memory, which is the fastest way to run it. '+room],
  hybrid:['Hybrid GPU + RAM','Too big for the graphics card alone, so part of it runs from normal memory. It works, but replies are slower. '+room+' A quarter of your RAM is left for Windows.'],
  large:['Too Large','Needs more than your graphics card and free RAM can hold together. Pick a smaller file. '+room],
  unknown:['Fit unknown','Pumice could not read your graphics card’s memory.']
}
const guess=' This is an estimate for a version at about 4 bits per weight, and real speed depends on your engine. Open the model to check each file.'
export type Speed='fast'|'good'|'slow'|'large'|'unknown'
// The label, the badge color and what it means.
export const speeds:Record<Speed,[string,string,string]>={
  fast:['Runs fast','ok','The whole model should fit in your graphics card’s memory.'+guess],
  good:['Runs well','ok','Your graphics card and normal memory can share this model, and its size or design keeps it quick enough to chat with.'+guess],
  slow:['Runs slowly','warn','Too big for your graphics card alone. Part of it runs from normal memory, so expect slow replies.'+guess],
  large:['Too large','danger','Needs more than your graphics card and free RAM can hold together.'+guess],
  unknown:['Fit unknown','unknown',fits.unknown[1]]
}
export const recommendedHelp='The best balance of quality and size for this PC. Start here if you are not sure.'

// Badges sit inside buttons, which carry the keyboard focus and the description.
export function badge(text:string,kind:string,help:string){
  const el=document.createElement('span')
  el.className='pill'
  el.dataset.kind=kind
  el.textContent=text
  el.dataset.tooltip=help
  return el
}

export type Machine={gpu:number,ram:number,bandwidth:number|null,ramBandwidth?:number|null}
// Share of the weights read for each word: "35B-A3B" reads 3 of 35. Other mixture-of-experts models get a typical share.
export function activeShare(name:string,moe:boolean){
  const m=name.match(/(\d+(?:\.\d+)?)B[-_]A(\d+(?:\.\d+)?)B/i)
  if(m)return Math.min(1,Number(m[2])/Number(m[1]))
  return moe||/\b\d+x\d+(\.\d+)?B\b|moe/i.test(name)?.12:1
}
export type Estimate={tps:number|null,offload:boolean,large:boolean}
const GIB=1024**3
// Calibrated with llama.cpp on an RTX 4070 Ti and dual-channel DDR4: the card reads weights at 82% of its rated bandwidth,
// each word adds about 0.9 ms, and DDR4-3200 delivers 42 GB/s, also 82% of its rated 51.2 GB/s.
// Basalt keeps a mixture-of-experts model's active weights on the card and drafts words ahead: it measured 185 tok/s
// on Qwen 35B-A3B NVFP4 there, 1.5 times this formula with every read on the card.
// Strata streams experts the same way and measured a median 171.5 tok/s over 985 replies on Qwen4 35B-A3B IQ3_XXS
// (15.05 GB), 0.7 times that formula.
// shortcut: Basalt and Strata are each calibrated on one model; measure a dense model on them if those get used.
export function estimate(bytes:number,active:number,pc:Machine,engine=''):Estimate|null{
  if(!bytes||!pc.gpu)return null
  const boost=engine.startsWith('Basalt')?1.5:engine==='Strata'?.7:0
  // Basalt and Strata reserve a fixed 1.5 GiB or so; llama.cpp's cache and buffers grow with the model.
  const need=bytes+(boost?1.5*GIB:Math.max(1.5*GIB,bytes*.15))
  if(need>pc.gpu+pc.ram*.75)return {tps:null,offload:true,large:true}
  const inRam=Math.min(1,Math.max(0,need-pc.gpu)/bytes),read=bytes*active
  const onCard=boost&&active<1?1:1-inRam,ram=(pc.ramBandwidth??51.2e9)*.82
  const tps=pc.bandwidth?(boost||1)/(.0009+read*onCard/(pc.bandwidth*.82)+read*(1-onCard)/ram):null
  return {tps,offload:inRam>0,large:false}
}
export function speedText(tps:number){
  const step=tps>=100?10:tps>=20?5:1
  return '~'+Math.max(1,Math.round(tps/step)*step)+' tok/s'
}
const offloadHelp='Too big for your graphics card alone, so part of the model runs from normal memory. That works, but it is slower.'
// Badges for a model's estimated speed, and a note when it spills into RAM.
export function speedBadges(e:Estimate|null){
  if(!e)return []
  if(e.large)return [badge('Too large','danger',speeds.large[2])]
  const out=[]
  if(e.tps)out.push(badge(speedText(e.tps),e.tps>=25?'ok':e.tps>=8?'warn':'danger','Estimated reply speed on this PC with llama.cpp, for this file size. Real speed depends on the engine, context length and settings, so treat it as a rough guide.'))
  if(e.offload)out.push(badge('Part in RAM','warn',offloadHelp))
  return out
}
