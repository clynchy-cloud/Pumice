// Turns a key press into an accelerator such as Ctrl+Alt+P.
// '' clears the shortcut. null means the press is incomplete or belongs to normal navigation.
export function shortcutFromEvent(e:Pick<KeyboardEvent,'code'|'key'|'ctrlKey'|'altKey'|'shiftKey'|'metaKey'>){
  if(e.key==='Escape')return null
  if(!e.ctrlKey&&!e.altKey&&!e.metaKey)return e.key==='Backspace'||e.key==='Delete'?'':null
  if(!e.code||/^(Control|Alt|Shift|Meta)/.test(e.code))return null
  const mods=[e.ctrlKey&&'Ctrl',e.altKey&&'Alt',e.shiftKey&&'Shift',e.metaKey&&'Super'].filter(Boolean)
  return [...mods,e.code.replace(/^(Key|Digit)/,'')].join('+')
}
