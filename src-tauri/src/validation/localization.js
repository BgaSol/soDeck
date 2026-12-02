(async()=>{
  const invoke=(command,args)=>window.__TAURI_INTERNALS__.invoke(command,args);
  const wait=async predicate=>{const end=Date.now()+10000;while(Date.now()<end){if(predicate())return;await new Promise(resolve=>setTimeout(resolve,30));}throw Error('Language did not reach the native WebView');};
  let report;
  try{
    const expected=probeLanguage==='en'?'Connections':'服务器连接';
    await wait(()=>document.documentElement.lang===probeLanguage&&document.querySelector('#catalog-tab')&&document.querySelector('[data-console-page="connections"]')?.textContent===expected);
    const catalog=document.querySelector('#catalog-tab'),root=document.querySelector('#app');
    if(probePhase==='initial')window.__sodeckLocalizationProbe={catalog,root};
    const retained=window.__sodeckLocalizationProbe;
    if(retained?.catalog!==catalog||retained?.root!==root)throw Error('Language change rebuilt the Shell');
    const state=await invoke('get_locale');
    if(state.language!==probeLanguage)throw Error('Saved language differs from the display');
    report={ok:true,window:probeWindow,phase:probePhase,language:state.language,retainedShell:true};
  }catch(error){report={ok:false,window:probeWindow,phase:probePhase,error:String(error)};}
  await invoke('plugin:event|emit',{event:'localization-native-result',payload:report});
})();
