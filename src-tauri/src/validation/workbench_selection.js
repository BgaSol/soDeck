(async()=>{
  const root=document.createElement('div'),previous=document.activeElement;
  root.style.cssText='position:fixed;inset:44px 0 32px;z-index:10000;background:var(--canvas)';
  root.innerHTML='<section class="server-workbench"><header class="component-tabs" tabindex="0">Workbench controls</header></section><div class="component-surfaces" style="top:40px"><div class="component-surface" style="inset:0"><iframe title="Selection probe"></iframe><div class="component-error"><p>Readable diagnostic</p></div></div></div>';
  const frame=root.querySelector('iframe');
  let result;
  try{
    const loaded=new Promise(resolve=>frame.onload=resolve);document.body.append(root);await loaded;
    const child=frame.contentDocument;
    child.body.innerHTML='<p>Plugin selectable text</p><input value="Plugin field">';
    const styles={};
    for(const selector of ['.server-workbench','.component-surfaces','iframe','.component-error p']){
      const node=root.querySelector(selector),css=getComputedStyle(node),value=css.userSelect||css.webkitUserSelect;
      if(value!==(selector==='.component-error p'?'text':'none'))throw Error(selector+' selection boundary: '+value);
      styles[selector]=value;
    }
    const select=(doc,node)=>{const range=doc.createRange();range.selectNodeContents(node);const s=doc.getSelection();s.removeAllRanges();s.addRange(range);return s.toString();};
    // These are native DOM selection checks, not a physical pointer or clipboard test.
    if(select(child,child.querySelector('p'))!=='Plugin selectable text')throw Error('child selection lost');
    const input=child.querySelector('input');input.focus();input.select();if(input.selectionEnd-input.selectionStart!==12)throw Error('child field selection lost');
    if(select(document,root.querySelector('.component-error p'))!=='Readable diagnostic')throw Error('host diagnostic selection lost');
    result={ok:true,styles,childText:true,childField:true,hostDiagnostic:true,input:'DOM selection; no physical pointer or clipboard'};
  }catch(error){result={ok:false,error:String(error)};}
  finally{document.getSelection().removeAllRanges();root.remove();previous?.focus?.({preventScroll:true});}
  await window.__TAURI_INTERNALS__.invoke('plugin:event|emit',{event:'workbench-selection-native-result',payload:result});
})();
