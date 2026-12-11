(async()=>{
  const context=__END_CONTEXT__,deadline=Date.now()+12000;let stage='status';
  const wait=async read=>{while(Date.now()<deadline){const value=await read();if(value)return value;await new Promise(resolve=>setTimeout(resolve,30));}throw Error('native connection details timeout at '+stage+'; status='+document.querySelector('#shell-status')?.textContent+'; tabs='+[...document.querySelectorAll('.server-tab')].map(n=>n.dataset.id).join(','));};
  const send=payload=>window.__TAURI_INTERNALS__.invoke('plugin:event|emit',{event:'connection-end-native-result',payload});
  try{
    stage='select original workspace';
    const tab=await wait(()=>[...document.querySelectorAll('[data-workspace-action="select"]')].find(node=>node.closest('.server-tab')?.dataset.id===context.workspaceId));
    tab.click();stage='reason button';
    const button=await wait(()=>[...document.querySelectorAll('#shell-status [data-connection-reason]')].find(node=>JSON.parse(node.dataset.connectionReason).connectionId===context.connectionId));
    button.click();
    stage='dialog';
    const dialog=await wait(()=>document.querySelector('.connection-end-dialog[open]'));
    const record=await window.__TAURI_INTERNALS__.invoke('connection_disconnection',{context});
    if(record.reason.code!=='manualDisconnect'||record.context.connectionId!==context.connectionId)throw Error('incorrect original record');
    if(!dialog.textContent.includes(record.summary)||!dialog.textContent.includes(record.target.endpoint))throw Error('missing reason or target');
    if(dialog.querySelector('details').open)throw Error('technical details must initially be collapsed');
    dialog.querySelector('summary').click();
    if(!dialog.querySelector('pre').textContent.includes('manualDisconnect'))throw Error('technical reason missing');
    if(!record.diagnostic.includes('\n')||record.diagnostic.length>8195)throw Error('diagnostic format or bound');
    dialog.querySelector('[data-end-close]').click();
    await wait(()=>!document.querySelector('.connection-end-dialog[open]'));
    await send({ok:true,originalContext:true,reason:true,route:true,technicalDetails:true,closed:true});
  }catch(error){await send({ok:false,error:String(error)});}
})();
