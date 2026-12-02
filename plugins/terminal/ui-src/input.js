(() => {
 const t=(key,args={},fallback='')=>globalThis.pluginT?.(key,args,fallback)??fallback.replace(/\{([A-Za-z][A-Za-z0-9_]*)\}/g,(token,name)=>Object.hasOwn(args,name)?String(args[name]):token);
  window.installTerminalInput = (terminal, host, state, notify, search=()=>{},reading={}) => {
    let selectionVersion=0,composing=false,menu,menuPosition,menuLabels=[],disposed=false;
    const platform=navigator.userAgentData?.platform||navigator.platform||'';
    const mac=/mac/i.test(platform),linux=/linux/i.test(platform);
    const active=()=>!disposed&&document.hasFocus()&&(host.contains(document.activeElement)||Boolean(menu?.contains(document.activeElement)));
    const snapshot=()=>({...state(),active:active(),selection:terminal.getSelection(),selectionVersion});
    const searchKey=event=>{if(event.type!=='keydown'||composing||event.isComposing||event.keyCode===229||event.altKey||event.shiftKey||event.key.toLowerCase()!=='f'||!(mac?event.metaKey&&!event.ctrlKey:event.ctrlKey&&!event.metaKey))return false;event.preventDefault();event.stopPropagation();if(!event.repeat)search();return true;};
    const localSearch=event=>{if(!disposed&&state().canCopy&&host.parentElement.contains(document.activeElement))searchKey(event);};
    const clipboard=new TerminalClipboard(snapshot,valid=>sodeckClipboard.readText(valid),(text,valid)=>sodeckClipboard.writeText(text,valid),text=>terminal.paste(text),()=>terminal.clearSelection(),notify);
    const selection=terminal.onSelectionChange(()=>{selectionVersion++;});
    const closeMenu=(focus=false)=>{menuPosition?.dispose();menuPosition=undefined;menuLabels=[];if(!menu)return;menu.remove();menu=undefined;if(focus&&!disposed)terminal.focus();};
    const menuLabel=(node,value)=>{const text=document.createTextNode(value());node.append(text);menuLabels.push(()=>{text.textContent=value();});};
    const languageChanged=()=>{if(!menu)return;menu.setAttribute('aria-label',t('menu.title',{},'终端操作'));for(const update of menuLabels)update();void menuPosition?.update();};
    function showMenu(reference,row){
      closeMenu();menu=document.createElement('div');menu.className='sd-menu terminal-menu';menu.setAttribute('role','menu');menu.setAttribute('aria-label',t('menu.title',{},'终端操作'));
      const list=document.createElement('div');list.className='sd-menu-list';menu.append(list);
      const rows=[['menu.copy','copy',mac?'⌘C':linux?'Ctrl+Shift+C':'Ctrl+C',!terminal.hasSelection()],['menu.paste','paste',mac?'⌘V':linux?'Ctrl+Shift+V':'Ctrl+V',!state().canPaste],['menu.selectAll','all',mac?'⌘A':'Ctrl+A',false],['menu.find','search',mac?'⌘F':'Ctrl+F',!state().canCopy]];
      for(const [label,action,shortcut,disabled]of rows){const b=document.createElement('button');b.type='button';b.setAttribute('role','menuitem');b.disabled=disabled;menuLabel(b,()=>t(label));const hint=document.createElement('span');hint.className='shortcut';hint.textContent=shortcut;b.append(hint);b.addEventListener('click',()=>{closeMenu(action!=='search');if(action==='copy')void clipboard.copy();if(action==='paste')void clipboard.pasteText();if(action==='all')terminal.selectAll();if(action==='search')search();});list.append(b);}
      for(const item of reading.contextActions?.(row)??[]){const b=document.createElement('button');b.type='button';b.setAttribute('role',item.checked===undefined?'menuitem':'menuitemcheckbox');menuLabel(b,()=>item.label);if(item.checked!==undefined){b.setAttribute('aria-checked',String(item.checked));const hint=document.createElement('span');hint.className='shortcut';menuLabel(hint,()=>item.checked?t("state.on", {}, "已开启"):t("state.off", {}, "已关闭"));b.append(hint);}if(item.title){b.title=item.title;menuLabels.push(()=>{b.title=item.title;});}b.onclick=()=>{closeMenu(true);item.action();};list.append(b);}
      if(!state().canPaste){const reason=document.createElement('p');menuLabel(reason,()=>t("input.readOnly", {}, "当前终端不可输入，仍可复制已显示内容"));list.append(reason);}
      menu.addEventListener('keydown',event=>{if(event.key==='Escape'){event.preventDefault();event.stopPropagation();closeMenu(true);}else if(['ArrowDown','ArrowUp'].includes(event.key)){event.preventDefault();const buttons=[...menu.querySelectorAll('button:not(:disabled)')],index=buttons.indexOf(document.activeElement);buttons[(index+(event.key==='ArrowDown'?1:buttons.length-1))%buttons.length]?.focus();}});
      document.body.append(menu);const current=menu;menuPosition=window.SoDeckMenuPosition.attachMenuPosition(current,reference,{isValid:()=>menu===current&&!disposed,onInvalid:()=>{if(menu===current)closeMenu();}});void menuPosition.ready.then(ready=>{if(ready&&menu===current)current.querySelector('button:not(:disabled)')?.focus();});
    }
    terminal.attachCustomKeyEventHandler(event=>{
      if(event.type!=='keydown'||composing||event.isComposing||event.keyCode===229)return true;
      if(!event.repeat&&!event.altKey&&!event.metaKey&&((event.key==='Enter'&&!event.ctrlKey&&!event.shiftKey)||(event.ctrlKey&&!event.shiftKey&&event.key.toLowerCase()==='j')))reading.submit?.();
      const key=event.key.toLowerCase(),plain=!event.altKey;
      if(searchKey(event))return false;
      const copy=plain&&(mac?event.metaKey&&!event.ctrlKey&&!event.shiftKey&&key==='c':event.ctrlKey&&!event.metaKey&&key==='c'&&(event.shiftKey||(!linux&&terminal.hasSelection())));
      const paste=plain&&(mac?event.metaKey&&!event.ctrlKey&&!event.shiftKey&&key==='v':!event.metaKey&&((event.ctrlKey&&key==='v'&&(!linux||event.shiftKey))||(!event.ctrlKey&&event.shiftKey&&key==='insert')));
      const all=plain&&!event.shiftKey&&key==='a'&&(mac?event.metaKey&&!event.ctrlKey:event.ctrlKey&&!event.metaKey);
      const localMenu=key==='contextmenu'||(event.shiftKey&&!event.ctrlKey&&!event.altKey&&!event.metaKey&&key==='f10');
      if(!copy&&!paste&&!all&&!localMenu)return true;
      event.preventDefault();event.stopPropagation();if(!event.repeat){if(copy)void clipboard.copy();if(paste)void clipboard.pasteText();if(all)terminal.selectAll();if(localMenu)showMenu(host);}return false;
    });
    const pasteEvent=event=>{event.preventDefault();event.stopImmediatePropagation();if(!composing)void clipboard.pasteText();};
    const context=event=>{if(terminal.modes.mouseTrackingMode!=='none'&&!event.shiftKey)return;event.preventDefault();event.stopImmediatePropagation();const rect=host.querySelector('.xterm-screen')?.getBoundingClientRect(),row=rect?terminal.buffer.active.viewportY+Math.max(0,Math.min(terminal.rows-1,Math.floor((event.clientY-rect.top)/(rect.height/terminal.rows)))):undefined;showMenu({x:event.clientX,y:event.clientY,contextElement:host},row);};
    const begin=()=>{composing=true;},end=()=>{composing=false;};
    const outside=event=>{if(menu&&!menu.contains(event.target)){closeMenu();clipboard.invalidate();}};
    const blur=()=>{clipboard.invalidate();closeMenu();};
    const focusOut=event=>{if(!host.contains(event.relatedTarget)&&!menu?.contains(event.relatedTarget))clipboard.invalidate();};
    host.addEventListener('paste',pasteEvent,true);host.addEventListener('contextmenu',context,true);host.addEventListener('compositionstart',begin);host.addEventListener('compositionend',end);host.addEventListener('focusout',focusOut);
    document.addEventListener('pointerdown',outside,true);document.addEventListener('keydown',localSearch);window.addEventListener('blur',blur);
    return {composing(){return composing;},languageChanged,invalidate(){clipboard.invalidate();closeMenu();},themeChanged(){closeMenu(true);},dispose(){disposed=true;clipboard.invalidate();closeMenu();selection.dispose();host.removeEventListener('paste',pasteEvent,true);host.removeEventListener('contextmenu',context,true);host.removeEventListener('compositionstart',begin);host.removeEventListener('compositionend',end);host.removeEventListener('focusout',focusOut);document.removeEventListener('pointerdown',outside,true);document.removeEventListener('keydown',localSearch);window.removeEventListener('blur',blur);}};
  };
})();
