const t=(key,args={},fallback='')=>globalThis.pluginT?.(key,args,fallback)??fallback.replace(/\{([A-Za-z][A-Za-z0-9_]*)\}/g,(token,name)=>Object.hasOwn(args,name)?String(args[name]):token);
const source=p=>JSON.stringify([p.pluginId,p.pluginInstanceId,p.viewId]);
export function capacityBytes(value){if(typeof value!=='string'||!/^\d{1,20}$/.test(value))return t("mount.unknown", {}, "未知");const n=BigInt(value);for(const [unit,scale] of [['TiB',1099511627776n],['GiB',1073741824n],['MiB',1048576n],['KiB',1024n]])if(n>=scale)return `${n/scale}.${n%scale*10n/scale} ${unit}`;return `${n} B`;}

const topics = ['filesystem.mounts.v1','filesystem.capacity.v1'];
const providerKey = p => JSON.stringify([p.pluginId,p.viewId]);
function describe(mount, capacity, scan, current, hasCapacity) {
  const label = (mount.readOnly===true ? t("mount.readOnly", {}, "只读挂载") : t("mount.title", {}, "挂载")) +
    (current ? '' : t("mount.expiredSuffix", {}, " · 已过期"));
  const available = hasCapacity && capacityBytes(capacity.availableBytes);
  const detail = [
    label, mount.filesystemType, mount.device,
    scan.coverage==='complete' ? t("mount.fullScan", {}, "完整扫描") : t("mount.partialScan", {}, "部分扫描"),
    scan.publishState==='limited' ? t("mount.capacity", {}, "发布缓存超限") : scan.publishState==='synced' ? '' : t("mount.syncing", {}, "正在同步"),
    hasCapacity ? t('mount.capacityPair',{available,total:capacityBytes(capacity.totalBytes)}, "可用 {available} / {total}") :
      capacity ? t("mount.capacityExpired", {}, "容量已过期") : t("mount.capacityUnknown", {}, "容量未知")
  ].filter(Boolean).join(' · ');
  return {label:label + (hasCapacity ? t('mount.available',{available}, " · 可用 {available}") : ''), detail};
}

export function connectMounts(tree, mount, {client,data}) {
  const state = {visible:mount.visible!==false,connected:mount.connected!==false,frozen:mount.frozen===true};
  const providers = document.createElement('select');
  providers.className = 'mount-provider';
  providers.hidden = true;
  tree.toolbar.append(providers);

  let watch, projection, scan, owner, selected='', choicesKey='', disposed=false;
  let mappings=new Map(), queue=[], resolving=0, display=new Map(), timer, deadline;
  const valid = () => !disposed && watch?.valid;
  const scopeActive = () => projection?.scope?.connected===true && projection.scope.state==='active' && projection.scope.frozen!==true;
  const choose = scans => {
    const choices = scans.map(({producer:p}) => ({
      id:providerKey(p),
      title:p.pluginId + (scans.some(r=>r.producer!==p && r.producer.pluginId===p.pluginId) ? ' · '+p.viewId : '')
    })).sort((a,b)=>a.title.localeCompare(b.title));
    const key = JSON.stringify(choices);
    if (choicesKey!==key) {
      choicesKey=key;
      providers.hidden=choices.length<2;
      providers.replaceChildren();
      for (const choice of [{id:'',title:t("mount.chooseSource", {}, "选择挂载来源")},...choices]) {
        const option=document.createElement('option');
        option.value=choice.id;option.textContent=choice.title;
        providers.append(option);
      }
    }
    if (choices.length===1) selected=choices[0].id;
    if (choices.length>1 && !choices.some(choice=>choice.id===selected)) selected='';
    if (providers.value!==selected && choices.length) providers.value=selected;
    const candidates=scans.filter(record=>providerKey(record.producer)===selected);
    return candidates.length===1 ? candidates[0] : undefined;
  };

  // Mount and capacity observations can have different timestamps. The end
  // of each validity window is inclusive, as is the five-second clock slack.
  function paint() {
    if (!valid() && projection && state.connected) return receive(null);
    const now=Date.now(), next=new Map();
    let boundary=Infinity;
    function fresh(value) {
      if (!Number.isSafeInteger(value?.observedAt) || !Number.isSafeInteger(value.staleAfterMs) || value.staleAfterMs<=0) return false;
      const start=value.observedAt-5000, end=value.observedAt+value.staleAfterMs+1;
      if (now<start) {boundary=Math.min(boundary,start);return false;}
      if (now>=end) return false;
      boundary=Math.min(boundary,end);
      return true;
    }
    for (const {path,mount,capacity} of mappings.values()) {
      if (!path) continue;
      const current=scopeActive() && fresh(mount);
      next.set(path, describe(mount,capacity,scan,current,current && fresh(capacity)));
    }
    if (next.size!==display.size || [...next].some(([path,row])=>{
      const old=display.get(path);
      return !old || row.label!==old.label || row.detail!==old.detail;
    })) {
      display=next;
      tree.setMounts(display);
    }
    if (boundary===deadline) return;
    clearTimeout(timer);
    deadline=boundary;
    if (Number.isFinite(boundary)) timer=setTimeout(() => {
      deadline=undefined;
      paint();
    }, Math.min(2147483647,boundary-now));
  }

  // A removed mapping never regains ownership, even if the same mountId is
  // published again. Its request still occupies a slot until it settles.
  function pump() {
    while (valid() && scopeActive() && queue.length && resolving<2) {
      const item=queue.shift();
      item.started=true;
      resolving++;
      void data('resolveLocation',item.location).then(result=>{
        if (!valid() || !scopeActive() || mappings.get(item.mount.mountId)!==item) return;
        item.path=result.path.replace(/\/$/,'')||'/';
        paint();
      }).catch(()=>{}).finally(()=>{resolving--;pump();});
    }
  }

  function receive(value) {
    const wasActive=scopeActive();
    projection=value;
    const active=scopeActive();
    // Keep only confirmed paths while offline. Always resolve them anew on
    // reactivation, even if the publisher and mount IDs are unchanged.
    if (active && !wasActive) mappings.clear();
    if (providers.disabled !== !active) providers.disabled=!active;
    const records=Array.isArray(value?.records) ? value.records : [];
    const scans=records.filter(r=>r?.topic===topics[0] && r.producer?.kind==='plugin' &&
      typeof r.producer.pluginId==='string' && r.value?.kind==='scanStatus');
    const chosen=choose(scans);
    scan=chosen?.value;
    const nextOwner=chosen && source(chosen.producer);
    const next=new Map(), capacities=new Map();
    if (nextOwner) {
      for (const record of records) {
        if (record?.producer?.kind!=='plugin' || source(record.producer)!==nextOwner) continue;
        const m=record.value;
        if (typeof m?.mountId!=='string' || !m.mountId) continue;
        if (record.topic===topics[1]) {capacities.set(m.mountId,m);continue;}
        if (record.topic!==topics[0] || m.kind!=='mount' || typeof m.path!=='string' || !m.path) continue;
        const location={path:m.path,pathStyle:m.pathStyle,filesystemView:m.filesystemView,witness:m.witness};
        const key=JSON.stringify(location);
        let item=owner===nextOwner && mappings.get(m.mountId);
        if (!item || item.key!==key) item={key,location};
        if (!active && !item.path) continue;
        item.mount=m;
        next.set(m.mountId,item);
      }
    }
    owner=nextOwner;
    mappings=next;
    queue=[];
    for (const [id,item] of mappings) {
      item.capacity=capacities.get(id);
      if (active && !item.started) queue.push(item);
    }
    paint();
    pump();
  }

  function lifecycle(change) {
    if (disposed) return;
    Object.assign(state,change);
    if (!state.visible || !state.connected || state.frozen) {
      const previous=watch;
      watch=undefined;
      previous?.dispose();
      const retain=state.visible && !state.frozen && !state.connected && projection;
      receive(retain ? {scope:{connected:false},records:projection.records} : null);
    } else if (!watch) {
      const current=client.watch({topics},value=>{
        if (current===watch) receive(current.valid ? value : null);
      });
      watch=current;
    }
  }
  function localize() {
    providers.setAttribute('aria-label',t("mount.source", {}, "挂载信息来源"));
    choicesKey='';
    if (projection) receive(projection);
  }
  providers.onchange=()=>{selected=providers.value;receive(projection);};
  const resume=()=>{
    if (!watch) return;
    // A sleeping webview may pause its timers while wall time advances.
    deadline=undefined;
    paint();
  };
  addEventListener('sodeck:localeChanged',localize);
  addEventListener('sodeck:resumed',resume);
  localize();
  lifecycle({});
  return {
    lifecycle,
    dispose(){
      if (disposed) return;
      lifecycle({visible:false});
      disposed=true;
      removeEventListener('sodeck:localeChanged',localize);
      removeEventListener('sodeck:resumed',resume);
      providers.onchange=null;
      providers.remove();
      client.dispose();
    }
  };
}
