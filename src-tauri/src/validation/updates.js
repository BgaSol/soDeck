(async()=>{
  const call=(name,args)=>window.__TAURI_INTERNALS__.invoke(name,args);
  const emit=payload=>call('plugin:event|emit',{event:'updates-native-result',payload});
  try{
    let settled=false;
    const control=call('pause_update_downloads',{paused:true}).then(()=>{settled=true;});
    const application=await call('snapshot');
    const updates=await call('update_snapshot');
    if(!application.version||!updates.overview.paused||settled)throw Error('reads must complete while control waits for commit');
    document.querySelector('[data-console-page="settings"]').click();
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
    if(document.querySelector('[data-console-page="settings"]').getAttribute('aria-expanded')!=='true')throw Error('native navigation blocked');
    document.querySelector('[data-console-page="updates"]').click();
    await emit({phase:'held',ok:true});
    await control;
    await emit({phase:'finished',ok:true,application:true,updates:true,navigation:true,control:true});
  }catch(error){await emit({ok:false,error:String(error)});}
})();
