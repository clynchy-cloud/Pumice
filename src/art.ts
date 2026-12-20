const icons: Record<string,string> = {
 shield:'M12 2 3 6v6c0 5 4 8 9 10 5-2 9-5 9-10V6z M12 7v6m0 3v.5',
 hand:'M6 13V6a1.6 1.6 0 0 1 3.2 0v5-7a1.6 1.6 0 0 1 3.2 0v7-6a1.6 1.6 0 0 1 3.2 0v7-4a1.6 1.6 0 0 1 3.2 0v7a7 7 0 0 1-13 4l-3-6q-.8-3 3.2 0z',
 panel:'M3 4h18v16H3z M9 4v16',
 plus:'M12 5v14M5 12h14',
 search:'M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l6 6',
 gear:'M10 3h4l1 2 2 1 2-.3 2 3.5-1.5 2v2L21 15l-2 3.4-2-.4-2 1-1 2h-4l-1-2-2-1-2 .4L3 15l1.5-2v-2L3 9l2-3.4 2 .4 2-1zM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
 layers:'M2 8l10-5 10 5-10 5z M2 12l10 5 10-5 M2 16l10 5 10-5',
 down:'M6 9l6 6 6-6',
 sliders:'M3 7h4m4 0h10M3 17h10m4 0h4M11 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0M17 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0',
 clip:'M21 11L11 21a6 6 0 0 1-8-8L14 2a4 4 0 0 1 6 6L9 19a2 2 0 0 1-3-3l10-10',
 brain:'M12 4C9 1 6 3 6 6Q1 7 4 12Q1 16 6 18Q7 23 12 20Q17 23 18 18Q23 16 20 12Q23 7 18 6Q18 1 12 4V20M6 6q0 3 2 3m10-3q0 3-2 3M6 18q0-3 2-3m10 3q0-3-2-3',
 up:'M12 20V4m-7 7 7-7 7 7',
 code:'M7 7l-5 5 5 5m10-10 5 5-5 5m-3-14-4 18',
 pen:'M4 16L17 3l4 4L8 20l-5 1zM14 6l4 4',
 bulb:'M9 17c0-4-4-3-4-8a7 7 0 0 1 14 0c0 5-4 4-4 8zM10 21h4',
 lines:'M4 5h16M4 10h16M4 15h10M4 20h7',
 pulse:'M2 12h5l3-8 4 16 3-8h5',
 close:'M5 5l14 14M5 19 19 5',
 download:'M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5',
 refresh:'M20 11a8 8 0 1 0 2 5.3M20 4v7h-7',
 copy:'M8 8h12v12H8z M4 16V4h12',
 trash:'M4 7h16M9 7V4h6v3M7 7l1 13h8l1-13',
 right:'M9 6l6 6-6 6',
 mic:'M12 3a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3zM5 11a7 7 0 0 0 14 0M12 18v3',
 speaker:'M4 9v6h4l5 4V5L8 9zM16.5 9a4 4 0 0 1 0 6M19 6.5a8 8 0 0 1 0 11',
 mini:'M3 5h18v14H3zM12 12h6v4h-6z',
 branch:'M6 3v12m0 0a3 3 0 1 0 3 3m-3-3a3 3 0 0 1 3-3h6a3 3 0 0 0 3-3V6m0 0a3 3 0 1 0-3-3',
 folder:'M3 6h6l2 2h10v11H3z',
 book:'M4 5a2 2 0 0 1 2-2h12v17H6a2 2 0 0 0-2 2zm0 14h14',
 puzzle:'M9 3h6v3a2 2 0 1 1 0 4h3v6h-3a2 2 0 1 1-4 0H6v-3a2 2 0 1 1 0-4V6h3z',
 ghost:'M6 20V10a6 6 0 1 1 12 0v10l-2-2-2 2-2-2-2 2-2-2zm4-10h.01M14 10h.01',
 database:'M4 6c0 1.7 3.6 3 8 3s8-1.3 8-3-3.6-3-8-3-8 1.3-8 3zm0 0v6c0 1.7 3.6 3 8 3s8-1.3 8-3V6m-16 6v6c0 1.7 3.6 3 8 3s8-1.3 8-3v-6',
 wrench:'M14.7 6.3a4 4 0 0 0-5.4 5.4l-5.6 5.6a2 2 0 1 0 2.8 2.8l5.6-5.6a4 4 0 0 0 5.4-5.4l-2.3 2.3-2.8-2.8z'
}
export const icon=(name:string)=>`<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${icons[name]}"/></svg>`
for(const el of document.querySelectorAll<HTMLElement>('[data-icon]')){
 el.innerHTML = icon(el.dataset.icon!)
 if(el.title) el.setAttribute('aria-label', el.title)
}

// Render the contour lines once. The background stays static while idle.
const {sin,exp} = Math
let paths = ''
for(let i=0;i<34;i++){
 const t=i/33
 let d=''
 for(let x=0;x<=600;x+=2){
   const peak=(center:number,width:number)=>exp(-(((x-center)/width)**2))
   const y=98+29*t-(1-t**1.6)*(74*peak(268+75*t,53+25*t)+42*peak(385+51*t,47)+23*peak(152-16*t,39))
     +(1-t)*(4*sin(x/13+t*9)+2*sin(x/6+t*13)+1.1*sin(x/3+t*18))+9*sin(x/63+t*5)
   d+=(x?'L':'M')+x+' '+y.toFixed(1)
 }
 paths+=`<path d="${d}" opacity="${0.88-t*0.58}"/>`
}
document.querySelector('#terrain')!.innerHTML=`<svg viewBox="0 0 600 145" fill="none" stroke="currentColor" stroke-width="1.1">${paths}</svg>`