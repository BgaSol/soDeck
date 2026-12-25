// One root read arms one change. A write, hide or transfer invalidates the
// pending projection, never the underlying Docker operation or log capture.
export function viewRefresh(visible, read, error) {
  let generation=0, running, queued=false, wanted=-1n, applied=-1n, retry, failures=0;
  function invalidate() {
    generation++;
    clearTimeout(retry);
    retry=undefined;
    queued=false;
    failures=0;
  }
  function reset() {
    invalidate();
    running=undefined;
    applied=wanted=-1n;
  }
  function refresh() {
    if(!visible())return;
    clearTimeout(retry);
    retry=undefined;
    if(running){queued=true;return running;}
    const local=generation;
    const current=()=>generation===local&&visible();
    queued=false;
    const task=Promise.resolve().then(async()=>{
      if(!current())return;
      const revision=await read(current);
      if(!current())return;
      applied=BigInt(revision);
      if(applied<wanted)queued=true;
      failures=0;
    }).catch(e=>{
      if(!current())return;
      error(e);
      const delay=[250,1000,3000][failures++];
      if(delay&&!queued&&!['staleContext','viewClosed','surfaceClosed','invalidParams'].includes(e.data?.code))
        retry=setTimeout(refresh,delay);
    }).finally(()=>{
      if(running!==task)return;
      running=undefined;
      if(queued&&visible())return refresh();
    });
    running=task;
    return running;
  }
  function changed({revision}) {
    const version=BigInt(revision);
    if(version<=wanted||version<=applied)return;
    wanted=version;
    if(!running)return refresh();
    if(!visible())queued=true;
  }
  return {refresh,changed,reset,invalidate};
}
