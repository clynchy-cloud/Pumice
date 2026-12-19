export type Appearance={theme:string,accent:string,font:string,size:number,width:number}
type Palette={label:string,page:string,rail:string,surface:string,hover:string,accent:string}
export const themes:Record<string,Palette>={
  ember:{label:'V2 · Ember Pro',page:'#0c0c0e',rail:'#08080a',surface:'#17171b',hover:'#212127',accent:'#ffa472'},
  graphite:{label:'Graphite',page:'#121316',rail:'#0d0e10',surface:'#1c1e22',hover:'#272a30',accent:'#9db8ff'},
  black:{label:'True black',page:'#000000',rail:'#000000',surface:'#111113',hover:'#1c1c20',accent:'#f4c06a'},
  pine:{label:'Pine',page:'#0b0f0d',rail:'#070a09',surface:'#151c19',hover:'#1f2924',accent:'#7ed9a7'},
  plum:{label:'Plum',page:'#100d13',rail:'#0b080d',surface:'#1b1621',hover:'#272030',accent:'#d3a4ff'}
}
export const accents=['#ffa472','#f4c06a','#7ed9a7','#7cc4ff','#9db8ff','#d3a4ff','#ff8fa3']
export const defaultAppearance:Appearance={theme:'ember',accent:'#ffa472',font:'Segoe UI',size:15,width:840}
export const isHex=(value:unknown):value is string=>typeof value==='string'&&/^#[0-9a-f]{6}$/i.test(value)
const within=(value:unknown,min:number,max:number,fallback:number)=>
  typeof value==='number'&&Number.isFinite(value)?Math.min(max,Math.max(min,value)):fallback

// Saved or restored settings may be missing fields or hold bad values.
export function cleanAppearance(value:Partial<Appearance>|undefined):Appearance{
  const d=defaultAppearance
  return {
    theme:value?.theme&&Object.keys(themes).includes(value.theme)?value.theme:d.theme,
    accent:isHex(value?.accent)?value.accent.toLowerCase():d.accent,
    font:typeof value?.font==='string'&&value.font.trim()?value.font.trim().slice(0,80):d.font,
    size:within(value?.size,12,22,d.size),
    width:within(value?.width,600,1400,d.width)
  }
}
// Text on accent buttons turns white once the accent is too dark for dark text.
export function onAccent(hex:string){
  const [r,g,b]=[1,3,5].map(i=>{
    const c=parseInt(hex.slice(i,i+2),16)/255
    return c<=0.04045?c/12.92:((c+0.055)/1.055)**2.4
  })
  return 0.2126*r+0.7152*g+0.0722*b>0.18?'#20170e':'#ffffff'
}
const bundledFonts:Record<string,string>={
  'Inter':"'Inter Variable', 'Inter', 'Segoe UI', sans-serif",
  'Space Grotesk':"'Space Grotesk Variable', 'Space Grotesk', 'Segoe UI', sans-serif",
  'Outfit':"'Outfit Variable', 'Outfit', 'Segoe UI', sans-serif",
  'Bricolage Grotesque':"'Bricolage Grotesque Variable', 'Bricolage Grotesque', 'Segoe UI', sans-serif",
  'Newsreader':"'Newsreader Variable', 'Newsreader', Georgia, serif",
  'JetBrains Mono':"'JetBrains Mono Variable', 'JetBrains Mono', Consolas, monospace"
}
export function applyAppearance(a:Appearance){
  const {page,rail,surface,hover}=themes[a.theme]
  const font=bundledFonts[a.font]??`"${a.font.replace(/["\\]/g,'')}",'Segoe UI',sans-serif`
  const vars={
    page,rail,surface,hover,accent:a.accent,'on-accent':onAccent(a.accent),
    font,
    'chat-size':a.size+'px',measure:a.width+'px'
  }
  for(const [name,value] of Object.entries(vars))document.documentElement.style.setProperty('--'+name,value)
}
