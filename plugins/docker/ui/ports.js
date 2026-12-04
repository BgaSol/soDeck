import {t,htmlT} from './localization.js';
import {SharedState} from './sdk/state.js';
import {address,active,present} from './port-presentation.js';
export {address,candidates} from './port-presentation.js';
const serviceTopic='network.tunnelService.v1',rulesTopic='network.tunnelRules.v1';
const escape=value=>String(value??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
export class PortController {
  constructor(root,send,copy,onNavigation=()=>{}) {
    Object.assign(this,{root,send,copy,onNavigation,rows:[],records:[],selected:new Map(),expanded:new Set(),messages:new Map(),copiedUntil:new Map(),history:new Map(),epoch:0,inputEnabled:false});
    root.addEventListener('click',event=>{
      const button=event.target.closest('[data-port-action]');
      if(button&&!button.disabled&&this.inputEnabled)void this.act(button).catch(error=>this.notice(error.message,button.dataset.portKey));
    });
    root.addEventListener('change',event=>{
      if(event.target.matches('[data-port-choice]')){this.selected.set(event.target.dataset.portChoice,event.target.value);this.render();this.onNavigation();}
    });
  }
  enabled(value){this.inputEnabled=value;if(!value)this.unwatch();else if(this.show)this.watch();this.render();}
  mount(mount,navigation={}) {
    this.restored=navigation.portState;
    this.dispose();this.region=new SoDeckDOM.DomRegion(this.root);this.events=new AbortController();
    this.root.ownerDocument.addEventListener('selectionchange',()=>{if(this.deferred){this.deferred=false;this.render();}},{signal:this.events.signal});
    const identity=JSON.stringify([mount.context,mount.viewId]);
    if(identity!==this.identity){this.selected.clear();this.expanded.clear();this.messages.clear();this.copiedUntil.clear();this.history.clear();this.identity=identity;}
    this.mountData=mount;this.inputEnabled=false;this.show=false;this.rows=[];this.snapshot=null;this.root.hidden=true;
  }
  update(rows,snapshot,show) {
    const identity=JSON.stringify([snapshot?.context,snapshot?.engine?.id,snapshot?.endpoint,snapshot?.containerId]);
    if(this.objectIdentity!==identity){this.selected.clear();this.expanded.clear();this.messages.clear();this.copiedUntil.clear();this.history.clear();this.objectIdentity=identity;this.rows=[];
    }
    if(this.restored){this.selected=new Map(this.restored.selected||[]);this.expanded=new Set(this.restored.expanded||[]);this.history=new Map(this.restored.history||[]);this.restored=null;}
    for(const row of this.rows)if(row.targets?.length&&(!this.selected.has(row.key)||!this.history.has(row.key)))this.history.set(row.key,row.targets);
    while(this.history.size>100)this.history.delete(this.history.keys().next().value);
    this.rows=rows||[];this.snapshot=snapshot;this.root.hidden=!show;this.show=show;
    if(show)this.watch();else this.unwatch();this.render();
  }
  watch() {
    if(this.client||!this.mountData||!this.inputEnabled)return;
    const epoch=this.epoch;this.client=new SharedState(this.mountData);
    this.client.watch({topics:[serviceTopic,rulesTopic]},projection=>{
      if(epoch!==this.epoch||!this.show)return;
      this.projection=projection;
      const records=projection?.records?.filter(r=>r.present&&r.producer.kind==='plugin'&&r.producer.pluginId==='sodeck.network-proxy'&&r.value?.version===1)||[];
      const providers=records.filter(r=>r.topic===serviceTopic&&r.key==='current');
      this.provider=providers.length===1?providers[0]:null;
      const producer=this.provider&&JSON.stringify(this.provider.producer);
      this.records=records.filter(r=>r.topic===rulesTopic&&JSON.stringify(r.producer)===producer).map(r=>r.value);this.render();
    });
    this.timer=setInterval(()=>this.render(),1000);
  }
  available(){const age=Date.now()-(this.provider?.value.observedAt||0);return !!(this.provider?.value.ready&&this.provider.value.publishState==='synced'&&this.projection?.scope.connected&&!this.projection.scope.frozen&&age>=0&&age<15000);}
  capable(name,version){return this.provider?.value.capabilities?.[name]?.includes(version)===true;}
  unwatch(){clearInterval(this.timer);this.client?.dispose();this.client=null;this.provider=null;this.records=[];this.projection=null;}
  dispose(){this.epoch++;this.events?.abort();this.region?.dispose();this.unwatch();}
  navigation() {
    const state={selected:[...this.selected],expanded:[...this.expanded],history:[...this.history]};
    while(new TextEncoder().encode(JSON.stringify(state)).length>8192){
      if(state.history.length)state.history.shift();else if(state.expanded.length)state.expanded.shift();else state.selected.shift();
    }
    return state;
  }
  notice(message,key){this.copiedUntil.delete(key||'');this.messages.set(key||'',message||'');this.render();}
  state(row) {return present(row,this.records,this.selected.get(row.key),this.available()&&this.inputEnabled);}
  render() {
    if(!this.show||!this.snapshot)return;
    for(const [key,until]of this.copiedUntil)if(Date.now()>=until){this.messages.delete(key);this.copiedUntil.delete(key);}
    const ready=this.available()&&this.inputEnabled,intent=this.snapshot.tunnel;
    const waiting=this.snapshot.blockingTunnel||['pending','unknown'].includes(intent?.status);
    const writable=this.snapshot.state==='ready'&&this.snapshot.status==='running'&&!this.snapshot.busy;
    const unavailable=!this.provider?t('ui.enable.a.network.tunnels.plugin.with.port.integration.and',{},'需要启用支持端口联动的网络隧道插件，重启后可用'):t('ui.network.tunnel.state.is.not.synchronized.or.is.stale',{},'网络隧道状态尚未同步或已过期');
    let feedback=this.messages.get('')||'';
    if(waiting)feedback=this.snapshot.blockingTunnel?t('ui.another.container.has.an.unconfirmed.tunnel.request.query.the',{},'另一个容器的隧道请求待确认，请查询原请求'):intent?.status==='unknown'?t('ui.creation.result.unconfirmed.query.the.original.request',{},'创建结果待确认，请查询原请求'):t('ui.checking.ports.and.processing.the.tunnel.request',{},'正在核对端口并办理隧道请求…');
    const creation=this.provider?.value.creation;
    if(creation&&creation.commandId===intent?.commandId&&creation.phase==='checkingAlternative')feedback=t('ports.tryAlternative',{},'正在尝试另一发布地址…');
    const content=this.rows.map(row=>{
      const p=this.state(row),{match,selected,run,running,canCopy,choices}=p;
      if(selected&&!this.selected.has(row.key))this.selected.set(row.key,selected.rule.id);
      const labelId='port-label-'+encodeURIComponent(row.key);
      const common=`data-port-key="${escape(row.key)}" aria-describedby="${escape(labelId)}"`;
      const supported=this.capable('tcpEnsure',2);
      const reason=(row.reasonCode?t(row.reasonCode,{},row.reason||''):row.reason)||match.reason||(p.selectionLost?t('ports.selectionChanged',{},'原隧道已变化，请重新选择'):'')||(!writable?t('ui.container.is.not.running.or.port.information.needs.refreshing',{},'容器未运行或端口信息待刷新'):'');
      let status=selected?run?.queryError?t('ui.state.unconfirmed',{},'状态待确认'):run?.stopRequested?t('ui.stopping',{},'正在停止'):running?t('ports.started',{},'隧道已启动'):run?.snapshot?.state==='starting'?t('ui.starting.2',{},'正在启动'):t('ui.saved.not.running',{},'已保存，未运行'):'';
      if(running) {
        const check=selected.check;
        status+=check?.runId===run.runId?(check.checking?t('ui.checking.target.tcp',{},' · 正在检查目标 TCP'):check.ok?t('ui.tcp.reachable',{},' · TCP 可达'):t('ui.check.failed',{},' · 检查失败：')+(check.failure?.message||check.message||t('ui.check.incomplete',{},'检查未完成'))):t('ui.not.checked',{},' · 未检查');
        if(!p.current)status+=t('ui.observation.stale',{},' · 观测已过期');
      }
      const own=intent?.groupKey===row.key;
      const result=own?intent?.result:null;
      const message=this.messages.get(row.key)||(own&&intent?.status==='failed'?intent.error?.message:'')||(result?.outcome==='savedNotStarted'?result.message:'');
      const old=this.history.get(row.key);
      const changed=old&&JSON.stringify(old)!==JSON.stringify(row.targets)&&this.selected.has(row.key)&&!selected;
      const choice=choices.length>1||p.selectionLost?`<label class="port-choice">${htmlT('ui.existing.tunnel',{},'已有隧道')}<select data-port-choice="${escape(row.key)}" aria-label="${htmlT('ports.selectExisting',{port:row.containerPort},'选择 {port} 的已有隧道')}"><option value="">${htmlT('ui.select.existing.tunnel',{},'选择已有隧道')}</option>${choices.map(item=>`<option value="${escape(item.rule.id)}" ${selected?.rule.id===item.rule.id?'selected':''}>${escape(item.rule.name||item.rule.id)} · ${escape(address(item.run?.snapshot?.address)||address(item.rule.target))}</option>`).join('')}</select></label>`:'';
      let actions=canCopy?`<button type="button" data-port-action="copy" ${common}>${htmlT('ports.copyAddress',{},'复制地址')}</button>`:`<button type="button" data-port-action="create" ${common} ${reason||!ready||!supported||waiting||p.selectionLost||choices.length>1&&!selected||active(run)?'disabled':''}>${run?.snapshot?.state==='starting'?htmlT('ui.starting.2',{},'正在启动'):selected?htmlT('ui.start.tunnel',{},'启动隧道'):htmlT('ui.create.tunnel',{},'创建隧道')}</button>`;
      actions+=`<button type="button" class="flat" data-port-action="details" ${common} aria-expanded="${this.expanded.has(row.key)}">${htmlT('ports.details',{},'详情')}</button>`;
      const portLabel=row.containerPort.replace(/\/(tcp|udp)$/,(_,protocol)=>' / '+protocol.toUpperCase());
      const target=row.hostPort?(row.addressScope==='all'?String(row.hostPort):address({host:row.bindings?.[0]?.hostIp,port:row.hostPort})):t('ui.not.published',{},'未发布');
      if(p.selectionLost&&!choices.length)actions+=`<button type="button" class="flat" data-port-action="forget" ${common}>${htmlT('ports.useCurrent',{},'使用当前映射')}</button>`;
      const known=selected||match.blocked;
      const details=this.expanded.has(row.key)?`<div class="port-detail"><div>${htmlT('ports.publishedAddresses',{},'发布地址')}：${(row.bindings||[]).map(b=>`<code>${escape(address({host:b.hostIp,port:b.hostPort}))}</code>`).join(' · ')}</div>${selected?`<div>${htmlT('ports.remoteTarget',{},'远端目标')}：<code>${escape(address(run?.rule?.target||selected.rule.target))}</code></div>`:''}${selected?.check?.observedAt&&selected.check.runId===run?.runId?`<div>${escape(new Date(selected.check.observedAt).toLocaleString())}</div>`:''}<div class="port-actions">${canCopy&&this.capable('ruleCheck',1)?`<button type="button" data-port-action="check" ${common} ${waiting||selected?.check?.checking?'disabled':''}>${htmlT('ports.checkAgain',{},'重新检查')}</button>`:''}${known?`<button type="button" data-port-action="reveal" ${common} ${waiting?'disabled':''}>${htmlT('ui.view.tunnel',{},'查看隧道')}</button>`:''}</div>${known?`<p>${htmlT('ports.fixedTarget',{},'隧道固定连接服务器端口，容器重建后请核对映射。')}</p>`:''}</div>`:'';
      return `<li class="port-row" data-dom-key="port:${escape(row.key)}"><div class="port-line"><code id="${escape(labelId)}">${escape(target)} → <strong>${escape(portLabel)}</strong></code><span class="port-actions">${actions}</span></div>${canCopy?`<div class="port-state">${htmlT('ports.localAddress',{},'本机地址')} <code class="port-entry">${escape(p.entry)}</code></div>`:''}<div class="port-state">${escape(status)}</div>${reason||message||changed?`<div class="port-feedback" role="status">${escape(message||reason||t('ports.mappingChanged',{},'原隧道对应的发布地址已变化'))}</div>`:''}${choice}${details}</li>`;
    }).join('');
    const selection=this.root.ownerDocument.getSelection();
    if(selection&&!selection.isCollapsed&&selection.rangeCount&&selection.getRangeAt(0).intersectsNode(this.root)){this.deferred=true;return;}
    const removed=[...this.history].filter(([key])=>this.snapshot.missingPortKeys?.includes(key)&&this.selected.has(key)).map(([key,targets])=>{
      const old=present({targets},this.records,this.selected.get(key),ready);
      return old.selected?'<p class="port-feedback">'+escape(t('ports.mappingChanged',{},'原隧道对应的发布地址已变化'))+' <button type="button" class="flat" data-port-action="history" data-rule="'+escape(old.selected.rule.id)+'">'+htmlT('ui.view.tunnel',{},'查看隧道')+'</button></p>':'';
    }).join('');
    const empty=this.snapshot.portsError||(!this.snapshot.portsLoaded?t('ui.reading',{},'正在读取…'):t('ports.empty',{},'此容器没有声明或发布端口'));
    this.region.update(this.root,`${removed}${this.snapshot.portsPartial?`<p class="notice">${htmlT('ports.partial',{},'仅显示部分端口，数字为已保留的完整映射。')}</p>`:''}${!ready?`<p class="notice">${escape(unavailable)}</p>`:!this.capable('tcpEnsure',2)?`<p class="notice">${htmlT('ports.upgradeNetwork',{},'请升级网络隧道插件以使用新版端口快捷操作。')}</p>`:''}<p class="port-feedback" role="status" ${feedback?'':'hidden'}>${escape(feedback)}${waiting?`<button type="button" class="flat" data-port-action="query">${htmlT('ui.query.state',{},'查询状态')}</button>`:''}</p><p class="port-heading">${htmlT('ports.direction',{},'服务器端口 → 容器端口')}</p><ul class="port-list">${content||`<li class="muted">${escape(empty)}</li>`}</ul>`,false);
  }
  async act(button) {
    const action=button.dataset.portAction,epoch=this.epoch;
    if(action==='query'){const result=await this.send({action:'tunnel.status'});if(epoch===this.epoch&&result){this.snapshot=result;this.render();}return;}
    if(action==='history'){
      const s=this.snapshot;await this.send({action:'tunnel.reveal',requestId:crypto.randomUUID(),id:s.containerId,revealRule:button.dataset.rule,expectedContext:s.context,engineId:s.engine?.id,endpoint:s.endpoint});return;
    }
    const row=this.rows.find(row=>row.key===button.dataset.portKey);if(!row)return;
    if(action==='details'){if(this.expanded.has(row.key))this.expanded.delete(row.key);else this.expanded.add(row.key);this.render();this.onNavigation();return;}
    if(action==='forget'){this.selected.delete(row.key);this.history.delete(row.key);this.render();this.onNavigation();return;}
    const p=this.state(row),selected=p.selected||p.match.blocked;
    if(action==='copy') {
      if(!p.canCopy)return;
      const copied=await this.copy(p.entry);
      if(epoch===this.epoch)this.notice(copied===false?t('ports.copyFailed',{},'复制失败，可手动复制'):t('ui.endpoint.copied',{},'入口已复制'),row.key);
      if(copied!==false)this.copiedUntil.set(row.key,Date.now()+2500);
      this.onNavigation();
      return;
    }
    const snapshot=this.snapshot;
    const data={action:'tunnel.'+(action==='reveal'?'reveal':action==='check'?'check':'create'),requestId:crypto.randomUUID(),id:snapshot.containerId,groupKey:row.key,expectedContext:snapshot.context,engineId:snapshot.engine?.id,endpoint:snapshot.endpoint};
    if(action==='reveal'){if(!selected)return;data.revealRule=selected.rule.id;}
    else if(action==='check'){if(!p.canCopy||!this.capable('ruleCheck',1))return;data.checkRule={ruleId:selected.rule.id,ruleRevision:selected.rule.revision,runId:selected.run.runId};}
    else {
      if(!this.available()||!this.capable('tcpEnsure',2)||!row.targets?.length||p.match.blocked||p.selectionLost||this.snapshot.state!=='ready'||this.snapshot.status!=='running'||this.snapshot.busy||['pending','unknown'].includes(snapshot.tunnel?.status)||snapshot.blockingTunnel||p.choices.length>1&&!selected||active(p.run)||row.reason)return;
      data.expectedBindings=row.bindings;data.observationRevision=snapshot.observationRevision;data.selectedRule=selected?{id:selected.rule.id,revision:selected.rule.revision}:null;
    }
    this.messages.delete(row.key);button.disabled=true;
    const result=await this.send(data);if(epoch===this.epoch&&result){this.snapshot=result;this.render();}
  }
}
