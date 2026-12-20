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
  unknown:['Fit unknown','Pumice could not read your graphics card’s memory. Only NVIDIA cards report it here.']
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
