/* Surface-owned bounded clipboard transport. No terminal behavior belongs in the host. */
(() => {
  let surface,visible=true,frozen=false,epoch=0;
  addEventListener('sodeck:unmount',()=>{surface=undefined;epoch++;});
  addEventListener('sodeck:mount',event=>{surface=event.detail.surfaceId;visible=event.detail.visible!==false;frozen=false;epoch++;});
  addEventListener('sodeck:visibilityChanged',event=>{visible=event.detail.visible;if(!visible)epoch++;});
  addEventListener('sodeck:contextChanged',()=>epoch++);
  addEventListener('sodeck:flush',event=>{if(event.detail.freeze){frozen=true;epoch++;}});
  addEventListener('sodeck:transferCancelled',()=>{frozen=false;});
  addEventListener('blur',()=>epoch++);
  document.addEventListener('visibilitychange',()=>{if(document.hidden)epoch++;});
  const interaction=()=>{if(surface)sodeck.interaction();};
  document.addEventListener('pointerdown',interaction,true);
  document.addEventListener('keydown',interaction,true);
  const request = params => sodeck.request('clipboard',params);
  const scope = valid => {const revision=epoch;return ()=>surface!==undefined&&visible&&!frozen&&epoch===revision&&document.hasFocus()&&valid();};
  window.sodeckClipboard = {
    async readText(valid=()=>true) {
      const current=scope(valid);
      if(!current())return null;
      try{
        const result=await request({op:'read'});let text='';
        while(text.length<result.length){if(!current())return null;const block=await request({op:'chunk',id:result.id,offset:text.length});if(!current())return null;if(!block.text)throw new Error('剪贴板内容不完整');text+=block.text;}
        return current()?text:null;
      }catch(error){if(current())throw error;return null;}
    },
    async writeText(text,valid=()=>true) {
      if(new TextEncoder().encode(text).length>256*1024)throw new Error('剪贴板文本超过 256 KiB');
      const current=scope(valid);
      if(!current())return false;
      try{
        const result=await request({op:'beginWrite',length:text.length});
        for(let offset=0;offset<text.length;offset+=2048){if(!current())return false;await request({op:'writeChunk',id:result.id,offset,text:text.slice(offset,offset+2048)});}
        if(!current())return false;
        await request({op:'commitWrite',id:result.id});return current();
      }catch(error){if(current())throw error;return false;}
    }
  };
  const menu = window.installTextMenu?.({
    read: valid => sodeckClipboard.readText(valid),
    write: (text, valid) => sodeckClipboard.writeText(text, valid),
    notify: error => dispatchEvent(new CustomEvent('sodeck:textMenuError', { detail: error })),
  });
  for (const name of ['mount', 'contextChanged', 'themeChanged', 'visibilityChanged']) addEventListener('sodeck:' + name, () => menu?.close());
  addEventListener('sodeck:unmount', () => menu?.close());
})();
