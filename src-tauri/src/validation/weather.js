(async()=>{
  const invoke=(command,args)=>window.__TAURI_INTERNALS__.invoke(command,args);
  const wait=async predicate=>{const end=Date.now()+10000;while(Date.now()<end){if(predicate())return;await new Promise(resolve=>setTimeout(resolve,30));}throw Error('Weather did not reach the native WebView');};
  let report;
  try{
    await wait(()=>{const layer=document.querySelector('.weather-ambience');return layer&&!layer.hidden&&layer.dataset.kind===probeKind&&document.documentElement.dataset.theme===probeTheme;});
    const layer=document.querySelector('.weather-ambience');
    if(window.__weatherNativeLayer&&window.__weatherNativeLayer!==layer)throw Error('Weather updates rebuilt the decoration owner');
    window.__weatherNativeLayer=layer;
    if(getComputedStyle(layer).pointerEvents!=='none')throw Error('Weather captures input');
    const reduced=matchMedia('(prefers-reduced-motion: reduce)').matches;
    let animated=false;
    if(['snow','rain','storm'].includes(probeKind)&&!reduced){
      const particle=[...layer.querySelectorAll('.weather-particle')].find(e=>getComputedStyle(e).display!=='none');
      if(!particle)throw Error('Native weather has no visible particles');
      const before=getComputedStyle(particle).transform;await new Promise(resolve=>setTimeout(resolve,180));
      animated=before!==getComputedStyle(particle).transform;if(!animated)throw Error('Packaged weather CSS did not animate');
    }
    report={ok:true,window:probeWindow,kind:probeKind,theme:probeTheme,animated,reducedMotion:reduced,retainedOwner:true};
  }catch(error){report={ok:false,window:probeWindow,kind:probeKind,error:String(error)};}
  await invoke('plugin:event|emit',{event:'weather-native-result',payload:report});
})();
