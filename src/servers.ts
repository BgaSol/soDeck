import {withLanguageUpdate} from './dom-update';
import {t,ht,subscribeLocale} from './localization.ts';
import {enterMotion} from './motion.js';
import {ServerDialogs} from './server-dialogs';
import {ServerSharing} from './server-sharing';
import {connectionTree, filterTree, routeTo, targetPath, ancestors, visibleNodes, type ConnectionTree} from './connection-tree';
import {chooseLocalPath} from "./desktop";
import {ConnectionPreview, connectionsChanged, readyForPreview, sameImpact} from './server-preview';
import type { ObserveConfiguration } from './close';
import { readWithin, ServerSave, type SaveResult } from './server-save';
import { address, writeRejection, commitTagInput, newDraft, newCopyDraft, newViaDraft, referenced, serverApi, toInput, type Catalog, type Change, type Draft, type ServerApi } from "./server-api";
import { action, editor, page, type PageState } from "./server-views";
import { escape as e } from "./ui";
import { updateDOM } from "./dom-update";
import type { ConnectionView } from "./connections";
import {type MenuReference} from './menu-position.js';
import {commandKey,serverActions,type ServerCommand,type ConnectionActions} from './server-actions';
import {ServerMenu,type MenuSource} from './server-menu';

type EditorIntent={kind:'new-server';path?:string}|{kind:'new-proxy';parent?:EditorFrame}|{kind:'edit'|'copy';id:string};
interface LocalAction {name:string;id:string;path?:string;index?:string}


interface ConfirmFrame {kind:'confirm'; dialog:HTMLDialogElement; refresh?:()=>void; cancel?:()=>void}
interface EditorFrame {
  kind:'editor'; dialog:HTMLDialogElement; draft:Draft; initial:string; proxy:boolean;
  revision:number; error:string; save?:ServerSave; comparing?:boolean; comparison?:string;
  preview:ConnectionPreview; composing?:boolean;
  returnFocus?:HTMLElement; returnPath?:string; notice?:string; parent?:EditorFrame;
}
type Frame=EditorFrame|ConfirmFrame;
export class ServerManager {
  private stopLocale=subscribeLocale(()=>withLanguageUpdate(()=>{if(this.catalog)this.tree=connectionTree(this.catalog);this.render();for(const f of this.frames){if(f.kind==='editor')this.renderEditor(f);else f.refresh?.();}}));
  observeConfiguration?:ObserveConfiguration;
  private refreshingSaved=false;
  onSelection?:()=>void;
  onCatalogReady?:()=>void;
  private connections: ConnectionView[] = [];
  setConnections(views:ConnectionView[]){
    const f=this.top(),before=this.connections;
    this.connections=views;
    this.render();
    if(f?.kind==='editor'&&f.draft.id&&connectionsChanged(before,views))this.impactChanged(f);
  }
  private catalog?: Catalog;
  private tree?:ConnectionTree;
  connectionActions?:ConnectionActions;
  private menu=new ServerMenu((command,source)=>{void this.executeAction(commandKey(command),source).catch(error=>this.notify(String(error)));});
  private state: PageState = { query: "", tags: [], selected: "", collapsed: new Set(), detailOpen: false };
  private frames: Frame[] = [];
  private dialogs = new ServerDialogs();
  private importedTargets: string[] = [];
  private copyingAll = false;
  private sharing = new ServerSharing(this.dialogs, () => this.catalog, (catalog, ids) => {this.generation++; this.acceptCatalog(catalog); this.importedTargets = ids; this.selectRecord(ids[0]); this.render();}, text => this.notify(text));
  private busy = false;
  private generation = 0;
  private disposed = false;
  private readError = "";

  private linesFrame?:number;
  private linesTree?:HTMLElement;
  private linesObserver = new ResizeObserver(()=>this.scheduleLines());
  private selectionTimer?: ReturnType<typeof setTimeout>;
  private route?: Element;
  private routeObserver = new IntersectionObserver(entries => {
    for (const entry of entries) if (entry.target === this.route) this.host.classList.toggle('route-motion-paused', !entry.isIntersecting);
  });
  private routeEvents = new AbortController();
  constructor(private host: HTMLElement, private notify: (message: string) => void, private api: ServerApi = serverApi) {
    this.linesObserver.observe(host);
    const visibility = () => host.classList.toggle('route-background', document.hidden);
    visibility();
    document.addEventListener('visibilitychange', visibility, { signal: this.routeEvents.signal });
    const signal=this.routeEvents.signal;
    host.addEventListener('contextmenu',event=>this.contextMenu(event),{signal});
    host.addEventListener('dblclick',event=>{
      const row=(event.target as Element).closest<HTMLElement>('[data-connect-server-on-double-click]');
      if(row&&!(event.target as Element).closest('.tree-toggle')){clearTimeout(this.selectionTimer);void this.execute({kind:'connect',id:row.dataset.id!,path:row.dataset.path!}).catch(error=>notify(String(error)));}
    },{signal});
    host.addEventListener("keydown",event=>this.treeKey(event),{signal});
    host.addEventListener("mousedown", event => {
      if (event.detail === 2 && (event.target as Element).closest("[data-connect-server-on-double-click]")) clearTimeout(this.selectionTimer);
    },{signal});
    host.addEventListener("click", event => {
      clearTimeout(this.selectionTimer);
      const b = (event.target as Element).closest<HTMLButtonElement>("[data-server-command],[data-server-action]");
      if (!b || b.disabled) return;
      const perform = () => { void this.handleButton(b).catch(error => notify(String(error))); };
      // Narrow layouts hide the list on selection; allow the second click to reach its row first.
      if (b.hasAttribute("data-connect-server-on-double-click") && event.detail === 1 && matchMedia("(max-width: 760px)").matches) this.selectionTimer = setTimeout(perform, 500);
      else perform();
    },{signal});
    host.addEventListener("input", event => {
      clearTimeout(this.selectionTimer);
      const input = event.target as HTMLInputElement;
      if (input.id === "catalog-query") { this.state.query = input.value; this.render(); }
    },{signal});
  }
  async start(bounded=false) {
    const generation = ++this.generation;
    try {
      const catalog = await (bounded||this.refreshingSaved?readWithin(this.api.read()):this.api.read());
      if (this.disposed || generation !== this.generation) return false;
      this.acceptCatalog(catalog); this.render(); return !catalog.error;
    } catch (error) {
      if (this.disposed || generation !== this.generation) return false;
      this.readError = t("servers.unable.to.read.server.catalog.2",{value0:(error)},"无法读取服务器目录：{value0}"); this.render(); return false;
    }
  }
  private acceptCatalog(catalog:Catalog) {
    if(catalog.error){this.readError=catalog.error;this.catalog=this.catalog?{...this.catalog,error:catalog.error,canRecover:catalog.canRecover}:catalog;return;}
    if(this.catalog&&catalog.revision<this.catalog.revision)return;
    const previous=this.tree?.index.get(this.state.selected);
    this.refreshingSaved=false;
    this.catalog=catalog;this.tree=connectionTree(catalog);this.readError='';this.sharing.catalogChanged();
    const f=this.top();
    if(f?.kind==='editor'&&f.revision!==catalog.revision)this.impactChanged(f);
    this.onCatalogReady?.();
    const tree=this.tree!,used=new Set(catalog.servers.flatMap(server=>server.tagIds));
    this.state.tags=this.state.tags.filter(id=>used.has(id));
    if(this.state.selected&&!tree.index.has(this.state.selected)){this.state.selected=previous?this.recordPath(previous.recordId):'';if(!this.state.selected){this.state.detailOpen=false;this.notify(t("servers.selected.entry.no.longer.exists",{},"所选资料已不存在"));}}
    this.state.collapsed=new Set([...this.state.collapsed].filter(key=>tree.index.has(key)));
  }
  private recordPath(id:string,preferred=this.state.selected) {
    const tree=this.tree!,old=tree.index.get(preferred);
    if(old?.recordId===id)return old.key;
    const rows=visibleNodes(tree.roots,new Set(),false);
    return rows.find(node=>node.recordId===id&&(node.kind==='socks5'||node.target))?.key??'';
  }
  private selectRecord(id:string,path?:string) {
    const tree=this.tree!;
    this.state.selected=path&&tree.index.get(path)?.recordId===id?path:this.recordPath(id);
    this.state.detailOpen=!!this.state.selected;
    for(const key of ancestors(tree.index.get(this.state.selected),tree.index))if(key!==this.state.selected)this.state.collapsed.delete(key);
  }
  private treeKey(event:KeyboardEvent) {
    if(event.isComposing)return;
    if(event.key==='ContextMenu'||event.shiftKey&&event.key==='F10'){
      const anchor=(event.target as Element).closest<HTMLElement>('.connection-node,.tree-origin');
      if(anchor){event.preventDefault();event.stopPropagation();this.openNodeMenu(anchor);}return;
    }
    const row=(event.target as Element).closest<HTMLElement>('.connection-node');if(!row||event.target!==row)return;
    const rows=[...this.host.querySelectorAll<HTMLElement>('.connection-node')],index=rows.indexOf(row);
    if(['ArrowDown','ArrowUp','Home','End'].includes(event.key)){event.preventDefault();rows[event.key==='Home'?0:event.key==='End'?rows.length-1:Math.max(0,Math.min(rows.length-1,index+(event.key==='ArrowUp'?-1:1)))]?.focus();}
    if(event.key==='ArrowLeft'||event.key==='ArrowRight'){event.preventDefault();const toggle=row.querySelector<HTMLButtonElement>('[data-server-action="collapse"]');if(toggle&&!toggle.disabled&&((event.key==='ArrowLeft'&&row.getAttribute('aria-expanded')==='true')||(event.key==='ArrowRight'&&row.getAttribute('aria-expanded')==='false')))toggle.click();else if(event.key==='ArrowLeft'){this.host.querySelector<HTMLElement>(`[data-path="${CSS.escape(row.dataset.parent??'')}"]`)?.focus();}else rows.find(child=>child.dataset.parent===row.dataset.path)?.focus();}
    if(event.key==='Enter'||event.key===' '){event.preventDefault();row.click();}
  }
  private scheduleLines() {if(this.linesFrame!==undefined)return;this.linesFrame=requestAnimationFrame(()=>{this.linesFrame=undefined;this.drawLines();});}
  private drawLines() {
    const tree=this.host.querySelector<HTMLElement>('.connection-tree'),svg=tree?.querySelector<SVGElement>('.tree-lines'),origin=tree?.querySelector<HTMLElement>('.tree-origin');
    if(!tree||!svg||!origin)return;
    const bounds=tree.getBoundingClientRect(),rows=[...tree.querySelectorAll<HTMLElement>('.connection-node')];
    if(!bounds.width||!bounds.height){svg.innerHTML='';return;}
    const index=new Map(rows.map(row=>[row.dataset.path,row]));
    const originBox=origin.querySelector('.tree-origin-symbol')!.getBoundingClientRect();
    svg.setAttribute('viewBox',` 0 0 ${bounds.width} ${bounds.height}`.trim());
    const lines=rows.map(row=>{
      const parent=index.get(row.dataset.parent),anchor=parent?.querySelector('.node-card')!.getBoundingClientRect()??originBox;
      const box=row.querySelector('.node-card')!.getBoundingClientRect();
      const inset=parent?Math.min(originBox.width/2,box.left-anchor.left-4):originBox.width/2;
      const x=Math.round(anchor.left-bounds.left+inset)+.5,py=Math.round(anchor.bottom-bounds.top)+.5,y=Math.round(box.top-bounds.top+box.height/2)+.5;
      return {d:`M ${x} ${py} V ${y-4} Q ${x} ${y} ${x+4} ${y} H ${box.left-bounds.left}`,selected:row.classList.contains('on-route')};
    });
    svg.innerHTML=lines.map(line=>`<path d="${line.d}"/>`).join('')+lines.filter(line=>line.selected).map(line=>`<path class="on-route" d="${line.d}"/>`).join('');
  }
  private render(motion=false) {
    if (this.disposed) return;
    updateDOM(this.host, this.catalog ? page({...this.catalog,error:this.refreshingSaved&&this.readError?t('connectionChange.refreshFailed'):this.readError||this.catalog.error}, this.state, this.connections,this.tree,this.importedTargets,this.copyingAll) : this.readError ? `<div class="error-box" role="alert">${e(this.readError)} ${action("reload", t("servers.retry",{},"重试"))}</div>` : "", motion);
    const tree=this.host.querySelector<HTMLElement>('.connection-tree')??undefined;
    if(this.linesTree!==tree){if(this.linesTree)this.linesObserver.unobserve(this.linesTree);this.linesTree=tree;if(tree)this.linesObserver.observe(tree);}
    const route = this.host.querySelector('.catalog-detail .route-preview') ?? undefined;
    if (this.route !== route) { if (this.route) this.routeObserver.unobserve(this.route); this.route = route; if (route) this.routeObserver.observe(route); }
    this.updateMenu();
    this.scheduleLines();
  }
  dispose() {this.stopLocale(); this.sharing.dispose();this.menu.dispose();this.linesObserver.disconnect();this.routeObserver.disconnect();this.routeEvents.abort();this.host.classList.add('route-motion-paused');if(this.linesFrame!==undefined)cancelAnimationFrame(this.linesFrame);this.disposed = true; this.generation++; clearTimeout(this.selectionTimer); while(this.frames.length)this.dismiss(this.frames[this.frames.length-1]);this.dialogs.dispose(); }
  private top() { return this.frames.at(-1); }
  private editorFrame(dialog:HTMLDialogElement,draft:Draft,proxy:boolean):EditorFrame{
    const frame:EditorFrame={
      dialog,kind:'editor',draft,initial:JSON.stringify(draft),proxy,revision:this.catalog!.revision,error:"",
      preview:new ConnectionPreview(()=>this.api.preview(frame.revision,this.change(frame)),()=>this.renderEditor(frame)),
    };
    return frame;
  }
  private frame(kind:'confirm'):ConfirmFrame;
  private frame(kind:'editor',draft:Draft,proxy:boolean):EditorFrame;
  private frame(kind: Frame["kind"],draft?:Draft,proxy=false): Frame {
    this.menu.close('immediate');
    const previous=this.top();
    if(previous?.kind==='editor')previous.preview.pause();
    const dialog = this.dialogs.create(kind === "editor" ? t("servers.edit.details",{},"编辑资料") : t("servers.confirm.action",{},"确认操作"), kind === "editor" ? "endpoint-dialog" : "small-dialog", () => {void this.cancel(frame);});
    const frame: Frame = kind==='confirm'?{dialog,kind}:
      this.editorFrame(dialog,draft!,proxy);
    dialog.addEventListener("click", event => {
      if (frame !== this.top()) return;
      const button = (event.target as Element).closest<HTMLButtonElement>("[data-server-action]");
      if (button && !button.disabled) void this.handleButton(button).catch(error => this.notify(String(error)));
    });
    this.frames.push(frame);
    if(frame.kind==='confirm')return frame;
    dialog.addEventListener('compositionstart',()=>{
      frame.composing=true;
      frame.preview.pause();
    });
    dialog.addEventListener('compositionend',()=>{
      frame.composing=false;
      queueMicrotask(()=>this.refreshPreview(frame));
    });
    dialog.addEventListener("input", event => this.editField(frame, event.target as HTMLInputElement));
    dialog.addEventListener("change", event => this.editField(frame, event.target as HTMLInputElement));
    dialog.addEventListener("keydown", event => {
      const input=event.target as HTMLInputElement;
      if(input.dataset.field==='tagInput'&&event.key==='Enter'&&!event.isComposing){event.preventDefault();if(!frame.save){commitTagInput(frame.draft,this.catalog!);this.renderEditor(frame);}}
    });
    dialog.addEventListener("submit", event => { event.preventDefault(); void this.save(frame); });
    return frame;
  }
  private dismiss(f: Frame, resume=true) {
    if (f !== this.top()) return;
    this.dialogs.dismiss(f.dialog, false);this.frames.pop();
    const parent=this.top();
    if(resume&&!this.disposed&&parent?.kind==='editor'&&!parent.save)this.refreshPreview(parent);
    if(f.kind==='confirm')return;
    f.save?.stop();
    f.save=undefined;
    f.preview.pause();
    f.draft.password="";
    if(f.returnPath)this.focusPath(f.returnPath);
    else if (f.returnFocus?.isConnected) f.returnFocus.focus({preventScroll:true});
    else if (f.draft?.copySource) this.host.querySelector<HTMLElement>('.catalog-detail [data-server-action="copy"]')?.focus();
  }
  private renderEditor(f: EditorFrame) {
    if(this.disposed||!this.frames.includes(f))return;
    updateDOM(f.dialog, editor(this.catalog!, f.draft, f.proxy, f.error, f.save, f.dialog.id,
      f.notice, f.preview.impact, f.comparison, f.comparing));
  }
  private change(f:EditorFrame):Change {
    return {op:f.proxy?'saveProxy':'saveServer',draft:toInput(f.draft,f.proxy)};
  }
  private refreshPreview(f:EditorFrame,delay=180,typing=false) {
    if(this.disposed||f!==this.top()||f.save)return;
    const previous=f.preview.impact.state;
    const conflict=f.revision!==this.catalog!.revision;
    if(conflict)f.error=t('connectionChange.conflict');
    if(!f.draft.id){
      f.preview.pause();
      f.preview.impact={state:'ready',targets:[]};
    }else{
      f.preview.schedule(!conflict&&!f.composing&&!!readyForPreview(f.draft,f.proxy),delay);
    }
    // While typing, preserve the live control if only the next read changed.
    if(!typing || previous!==f.preview.impact.state || conflict)this.renderEditor(f);
  }
  private impactChanged(f:EditorFrame){
    if(f.save?.phase==='checking'){
      f.save.stop();
      f.save=undefined;
      f.notice=t('connectionChange.review');
    }
    this.refreshPreview(f);
  }
  private openEditor(intent:EditorIntent,returnPath?:string) {
    const copy=intent.kind==='copy',id='id'in intent?intent.id:undefined;
    const record=id?[...(this.catalog?.servers??[]),...(this.catalog?.proxies??[])].find(r=>r.id===id):undefined;
    if(id&&!record)throw new Error(t("servers.entry.no.longer.exists.refresh.the.catalog",{},"资料已不存在，请刷新目录"));
    const proxy=intent.kind==='new-proxy'||record?.protocol==='socks5';
    const draft=intent.kind==='new-server'&&intent.path?newViaDraft(routeTo(this.tree!,intent.path),this.state.tags):copy&&record?.protocol==='ssh'?newCopyDraft(record):newDraft(record);
    if(proxy&&!record){draft.port='1080';draft.authType='none';}
    if(!proxy&&!record)draft.tagIds=[...this.state.tags];
    const returnFocus=copy&&!returnPath?this.host.querySelector<HTMLElement>('.catalog-detail [data-server-action="copy"]')??undefined:document.activeElement instanceof HTMLElement?document.activeElement:undefined;
    this.menu.close('immediate');this.onSelection?.();const f=this.frame('editor',draft,proxy);
    f.returnPath=returnPath;f.returnFocus=returnFocus;
    if(intent.kind==='new-proxy'&&intent.parent){f.parent=intent.parent;f.revision=intent.parent.revision;}
    if(intent.kind==='new-server'&&intent.path)f.notice=t("servers.access.path.through.is.prefilled.and.can.be",{value0:(this.tree!.index.get(intent.path)!.record!.name)},"已带入经「{value0}」的访问路径，可调整。");
    if(copy)f.dialog.setAttribute('aria-label',t("servers.duplicate.server",{},"复制服务器"));
    this.refreshPreview(f);this.dialogs.show(f.dialog);
    const host=f.dialog.querySelector<HTMLInputElement>('[data-field="host"]');host?.focus();if(copy)host?.select();
  }
  private editField(f:EditorFrame,input:HTMLInputElement){
    if (f.save||f!==this.top())return;
    const d=f.draft,key=input.dataset.field;
    if(input.dataset.step!==undefined){
      const step=d.route[Number(input.dataset.step)];
      if(!step)return;
      if(step.kind==='ssh'){
        if(step.serverId===input.value)return;
        step.serverId=input.value;
      }else{
        if(step.proxyId===input.value)return;
        step.proxyId=input.value;
      }
    }else if(key==='remember'){
      if(d.remember===input.checked)return;
      d.remember=input.checked;
    }else if(key==='routed'){
      if(d.routed===(input.value==='true'))return;
      d.routed=input.value==='true';
    }else if(key==='authType'){
      if(d.authType===input.value)return;
      d.authType=input.value as Draft['authType'];
      d.password='';d.remember=true;d.clearSecret=!!d.copySource;
    }else if(key==='host'||key==='port'||key==='username'||key==='privateKeyPath'||key==='password'||key==='name'||key==='tagInput'){
      if(d[key]===input.value)return;
      d[key]=input.value;
      if(key==='name'||key==='tagInput')return;
      if(key==='password'&&input.value&&!d.copySource)d.clearSecret=false;
      if(key==='privateKeyPath'&&d.copySource)d.clearSecret=true;
    }else return;
    const typing=key==='host'||key==='port'||key==='username'||(!d.copySource&&(key==='password'||key==='privateKeyPath'));
    this.refreshPreview(f,180,typing);
  }
  private dirty(f: Frame) {
    return f.kind==='editor' && (f.save?.phase==='unknown'||f.initial!==JSON.stringify(f.draft));
  }
  private confirm(title: string|(()=>string), text: string|(()=>string), accept: string|(()=>string) = t("servers.confirm",{},"确定")): Promise<boolean> {
    const f = this.frame("confirm");
    const read=(value:string|(()=>string))=>typeof value==='function'?value():value;
    f.refresh=()=>updateDOM(f.dialog,`<header class="catalog-dialog-heading"><h2>${e(read(title))}</h2></header><div class="confirmation-body"><p>${e(read(text))}</p></div><footer class="catalog-dialog-footer">${action("confirm-no",t("servers.cancel",{},"取消"))}${action("confirm-yes",e(read(accept)),"","primary")}</footer>`);
    f.refresh();
    return new Promise(resolve => {
      const finish = (value: boolean) => { this.dismiss(f); resolve(value); };
      f.cancel=()=>finish(false);
      f.dialog.addEventListener("click", event => {
        const name = (event.target as Element).closest<HTMLElement>("[data-server-action]")?.dataset.serverAction;
        if (name === "confirm-yes") finish(true); else if (name === "confirm-no") finish(false);
      });
      f.dialog.addEventListener("cancel", () => finish(false), { once: true });
      this.dialogs.show(f.dialog); f.dialog.querySelector<HTMLElement>("button")?.focus();
    });
  }
  private async cancel(f: Frame) {
    if (f.kind==='confirm'||f.save?.busy||f!==this.top()) return;
    if(f.save?.phase==='checking'){f.save.stop();f.save=undefined;this.renderEditor(f);}
    if(f.save?.phase==='unknown'){
      const save=f.save;
      const discard=await this.confirm(()=>t('connectionChange.closeUnknown'),()=>t('connectionChange.discardWarning'),()=>t('connectionChange.discardInput'));
      if(discard&&f.save===save&&save.phase==='unknown')this.dismiss(f);
      return;
    }
    if (!this.dirty(f) || await this.confirm(()=>(t("servers.discard.unsaved.changes",{},"放弃未保存的修改？")), ()=>(t("servers.changes.in.this.form.are.unsaved.proxies.saved",{},"当前表单的修改尚未保存。已经单独保存的代理会保留；未保存的标签会随表单丢弃。")), ()=>(t("servers.discard.changes",{},"放弃修改")))) this.dismiss(f);
  }
  setCloseBlocked(blocked:boolean) {if(blocked)this.menu.close('immediate');this.dialogs.block(blocked);}
  async closeInputs(decision:"collect"|"save"|"discard") {
    if(decision!=="collect"&&(this.busy||this.sharing.submitting||this.frames.some(f=>f.kind==='editor'&&f.save?.busy)))throw new Error(t("servers.server.details.are.saving.wait.for.the.original",{},"服务器资料正在保存，请等待原操作结束"));
    const drafts=this.frames.flatMap((f,index)=>{
      if(f.kind!=='editor')return [];
      const dirty=this.dirty(f), busy=!!f.save?.busy;
      const title=f.save?.phase==='unknown'?t('connectionChange.unknownDraft'):t("servers.server.details.form",{},"服务器资料表单");
      return dirty||busy?[{id:`server:${index}`,title,dirty,busy}]:[];
    });
    if(this.sharing.submitting)drafts.push({id:"server:import",title:t("servers.import.server.connections",{},"导入服务器连接"),dirty:false,busy:true});
    if(decision==="save"&&drafts.length)throw new Error(t("servers.save.in.the.server.details.form.then.close",{},"请返回服务器资料表单保存，然后重新关闭"));
    if(decision==="discard"){this.sharing.close();while(this.frames.length)this.dismiss(this.frames[this.frames.length-1]);}
    return decision==="discard"?[]:drafts;
  }
  private async mutate(change: Change, revision = this.catalog!.revision) {
    this.generation++;
    const result = await this.api.change(revision, change).catch(reason=>{throw new Error(writeRejection(reason)??t('connectionChange.unknown'));});
    if(!this.disposed){this.acceptCatalog(result.catalog);this.render();}return result.selectedId;
  }
  private async save(f: EditorFrame) {
    if (f.save || f.composing || f !== this.top() || f.dialog.inert || this.disposed) return;
    if(f.preview.impact.state==='failed'){this.refreshPreview(f,0);return;}
    f.error = "";
    const d=f.draft;
    const save=new ServerSave(this.api,this.observeConfiguration,()=>{
      if(f.save!==save)return;
      if(save.phase==='unknown'&&!f.comparison&&!f.comparing){
        void this.compareCatalog(f);
        f.dialog.querySelector('[data-dom-key="save-result"]')?.scrollIntoView({block:'nearest'});
        return;
      }
      this.renderEditor(f);
    },result=>this.finishSave(f,save,result));
    f.save=save;
    const shown=f.preview.impact.state==='ready'?f.preview.impact.targets:[];
    f.preview.pause();
    try {
      if(this.readError||this.catalog?.error)throw new Error(this.readError||this.catalog!.error!);
      if(!f.proxy)commitTagInput(d,this.catalog!);
      if (d.routed && !f.proxy && !d.route.length) throw new Error(t("servers.add.a.hop.or.choose.a.direct.connection",{},"请添加中转节点，或选择直接连接"));
      if (d.routed && d.route.some(r => r.kind === "ssh" ? !r.serverId : !r.proxyId)) throw new Error(t("servers.choose.a.saved.entry.for.each.hop",{},"请为每一站选择已保存的资料"));
      if (!/^\d+$/.test(d.port) || +d.port < 1 || +d.port > 65535) throw new Error(t("servers.port.must.be.between.1.and.65535",{},"端口范围为 1–65535"));
      this.renderEditor(f);
      const change=this.change(f);
      const preview=await readWithin(this.api.preview(f.revision,change));
      if(f.save!==save||f!==this.top())return;
      if(f.dialog.inert||this.readError||preview.revision!==f.revision){
        this.finishSave(f,save,{kind:'rejected',message:this.readError||t('connectionChange.review')});
        return;
      }
      if(!sameImpact(shown,preview.targets)){
        this.finishSave(f,save,{kind:'review',preview});
        return;
      }
      save.submit(f.revision,change,preview);
    } catch (error) {
      this.finishSave(f,save,{kind:'rejected',message:String(error)});
    }
  }

  private async compareCatalog(f:EditorFrame) {
    const save=f.save;
    if(save?.phase!=='unknown'||f.comparing)return;
    f.comparing=true;
    this.renderEditor(f);
    const loaded=await this.start(true);
    if(f.save!==save)return;
    f.comparing=false;
    if(save.phase!=='unknown')return;
    const id=f.draft.id;
    const record=(f.proxy?this.catalog?.proxies:this.catalog?.servers)?.find(r=>r.id===id);
    if(!loaded)f.comparison=t('connectionChange.readFailed');
    else if(!id)f.comparison=t('connectionChange.checkCreated');
    else if(!record)f.comparison=t('connectionChange.recordMissing');
    else {
      const username=record.protocol==='ssh'?record.username:record.authentication.username;
      const route=record.protocol==='ssh'?record.route.map(step=>{
        const node=step.kind==='ssh'?this.catalog!.servers.find(s=>s.id===step.serverId):this.catalog!.proxies.find(p=>p.id===step.proxyId);
        return node?address(node):'?';
      }):[];
      f.comparison=t('connectionChange.current',{details:[record.name,...route,address(record),username,record.authentication.type].filter(Boolean).join(' · ')});
    }
    this.renderEditor(f);
  }

  private finishSave(f:EditorFrame,save:ServerSave,result:SaveResult){
    if(f.save!==save||this.disposed)return;
    save.stop();
    f.save=undefined;
    f.comparing=false;
    f.comparison=undefined;
    const top=this.top();
    if(top?.kind==='confirm'&&this.frames.at(-2)===f)top.cancel?.();
    if(f!==this.top())return;
    if(result.kind==='saved'){
      this.saved(f,result.id,result.catalog);
      return;
    }
    if(result.kind==='review'){
      f.preview.impact={state:'ready',targets:result.preview.targets};
      f.notice=t('connectionChange.review');
      this.renderEditor(f);
    } else {
      f.error=result.message;
      this.refreshPreview(f);
    }
    f.dialog.querySelector('.error-box:not([hidden]), [data-dom-key="configuration-impact"], .catalog-form-fields > [role="status"]')?.scrollIntoView({block:'nearest'});
  }

  private saved(f:EditorFrame,id:string|null,catalog?:Catalog){
    const {parent,draft:d}=f;
    this.dismiss(f,false);
    if(!catalog){
      // The configuration has committed. Reading the directory cannot undo it.
      this.notify(t('connectionChange.committed'));
      this.refreshingSaved=true;
      void this.start();
      return;
    }
    this.generation++;
    if(parent&&parent===this.top()){
      if(id && catalog.proxies.some(p=>p.id===id) && catalog.revision>=this.catalog!.revision){
        parent.revision=catalog.revision;
        parent.error='';
        parent.draft.routed=true;
        parent.draft.route.push({id:crypto.randomUUID(),kind:'socks5',proxyId:id});
      } else parent.error=t('connectionChange.parentConflict');
    }
    this.acceptCatalog(catalog);
    if(parent&&parent===this.top()){
      this.refreshPreview(parent);
    } else if(id && this.catalog && [...this.catalog.servers,...this.catalog.proxies].some(r=>r.id===id)){
      const saved=this.catalog.servers.find(s=>s.id===id);
      this.selectRecord(id,d.id&&f.returnPath?f.returnPath:saved?targetPath(saved):undefined);
    }
    this.render();
    this.notify(f.proxy ? t("servers.proxy.details.saved",{},"代理资料已保存") : !d.id ? t("servers.server.entry.created",{},"服务器资料已创建")+(this.state.query||this.state.tags.length?t("servers.if.hidden.by.filters.click.show.this.entry",{},"；当前筛选未显示时可点击显示此资料"):"") : t("servers.server.details.saved",{},"服务器资料已保存"));
    if(d.copySource)this.host.querySelector<HTMLElement>('.catalog-detail [data-connect-server]')?.focus();
  }
  private focusPath(path:string){
    if(this.disposed)return;
    const visible=(node:HTMLElement)=>node.isConnected&&!node.matches(':disabled')&&!node.closest('[hidden],[inert]')&&node.getClientRects().length>0&&getComputedStyle(node).visibility!=='hidden';
    const selector=path==='@root'?'#tree-origin':path==='@new'?'#catalog-new-menu':`[data-path="${CSS.escape(path)}"]`;
    const choices=[this.host.querySelector<HTMLElement>(selector),...this.host.querySelectorAll<HTMLElement>('.connection-node[tabindex="0"],.connection-node,#tree-origin,#catalog-query')];
    choices.find((node):node is HTMLElement=>!!node&&visible(node))?.focus({preventScroll:true});
  }
  private unavailable(){return this.readError||this.catalog?.error||(this.busy?t("servers.entry.is.saving.wait.for.it.to.finish",{},"资料正在保存，请等待完成"):'');}
  private pathStamp(path:string){
    return JSON.stringify([...ancestors(this.tree?.index.get(path),this.tree!.index)].map(key=>{
      const node=this.tree!.index.get(key)!,r=node.record;
      return [key,node.target,r?.host,r?.port,r&&'username'in r?r.username:undefined,r?.authentication.type,r?.authentication.privateKeyPath,r?.authentication.username];
    }));
  }
  private actions(path?:string){return serverActions(path?this.tree?.index.get(path):undefined,this.tree!,this.connections.find(v=>v.serverId===this.tree?.index.get(path??'')?.recordId),this.unavailable()).map(a=>a.command.kind==='copy-all'?{...a,disabled:a.disabled||(!this.catalog?.servers.length?t("servers.no.servers.available.to.share",{},"暂无可分享的服务器"):'')}:a);}
  private contextMenu(event:MouseEvent){
    const anchor=(event.target as Element).closest<HTMLElement>('.connection-node,.tree-origin');if(!anchor||!this.catalog)return;
    event.preventDefault();this.openNodeMenu(anchor,{x:event.clientX,y:event.clientY,contextElement:anchor});
  }
  private menuSourceValid(source:MenuSource){
    if(this.disposed)return false;
    return source.kind==='node'?this.tree?.index.get(source.path)?.target===source.role&&this.pathStamp(source.path)===source.stamp:source.kind==='toolbar'?!this.unavailable():!!this.catalog;
  }
  private openNodeMenu(anchor:HTMLElement,reference:MenuReference=anchor){
    clearTimeout(this.selectionTimer);const path=anchor.dataset.path;
    if(path){this.onSelection?.();this.state.selected=path;this.render();anchor=this.host.querySelector<HTMLElement>(`[data-path="${CSS.escape(path)}"]`)!;}
    const source:MenuSource=path?{kind:'node',path,role:this.tree!.index.get(path)!.target,stamp:this.pathStamp(path)}:{kind:'root'};
    this.menu.show({source,title:this.menuTitle(source),actions:this.actions(path).filter(a=>path||a.command.kind!=='copy-all'),anchor,reference,
      scrollElement:this.host.querySelector<HTMLElement>('.catalog-list')??undefined,
      restore:()=>this.focusPath(path??'@root'),valid:()=>this.menuSourceValid(source)});
  }
  private menuTitle(source:MenuSource){
    if(source.kind==='toolbar')return t("servers.add.entry",{},"新增资料");if(source.kind==='root')return t("servers.this.device",{},"本机");
    const node=this.tree!.index.get(source.path)!;
    return `${node.record?.name??t("servers.entry.no.longer.exists",{},"资料已不存在")} · ${node.kind==='ssh'?'SSH':'SOCKS5'}`;
  }
  private openMenu(anchor:HTMLElement){
    if(this.menu.source?.kind==='toolbar'){this.menu.close('cancel');return;}
    const source:MenuSource={kind:'toolbar'};
    this.menu.show({source,title:this.menuTitle(source),actions:this.actions().filter(a=>a.group==='create'),anchor,reference:anchor,
      restore:()=>this.focusPath('@new'),valid:()=>this.menuSourceValid(source)});
  }
  private updateMenu(){
    const source=this.menu.source;if(!source)return;
    if(!this.menuSourceValid(source)){this.menu.close('immediate');if(source.kind==='node')this.notify(t("servers.node.position.changed.reopen.the.menu",{},"节点位置已变化，请重新打开菜单"));return;}
    this.menu.update(this.actions(source.kind==='node'?source.path:undefined).filter(a=>source.kind==='root'?a.command.kind!=='copy-all':source.kind!=='toolbar'||a.group==='create'),this.menuTitle(source));
  }
  private async executeAction(key:string,source?:MenuSource){
    const path=source ? (source.kind==='node'?source.path:undefined) : this.state.selected;
    const item=this.actions(path).find(a=>commandKey(a.command)===key);
    if(item&&!item.disabled)await this.execute(item.command,source);
  }
  private async handleButton(button:HTMLElement){
    if(button.dataset.serverCommand)return this.executeAction(button.dataset.serverCommand);
    const {serverAction:name,id='',path,index}=button.dataset;
    if(name==='share'){await this.execute({kind:'share',id,path});return;}
    if(name==='import-results'){this.state.query='';this.state.tags=[];this.selectRecord(id||this.importedTargets[0]);this.render();return;}
    if(['edit','copy','delete'].includes(name!)){await this.execute({kind:name as 'edit'|'copy'|'delete',id,path});return;}
    if(['new-server','new-proxy','reload','copy-all','import-share'].includes(name!)){await this.execute({kind:name as 'new-server'|'new-proxy'|'reload'|'copy-all'|'import-share'});return;}
    await this.perform({name:name!,id,path,index});
  }
  private async execute(command:ServerCommand,source?:MenuSource){
    if(this.disposed||this.busy||this.top())return;
    if(source&&!this.menuSourceValid(source))throw new Error(t("servers.menu.source.changed.please.choose.again",{},"菜单来源已变化，请重新选择"));
    const path='path'in command?command.path:undefined;
    if(path&&!this.tree?.index.has(path))throw new Error(t("servers.node.position.changed.reopen.the.menu",{},"节点位置已变化，请重新打开菜单"));
    const item=this.actions(path).find(a=>a.command.kind===command.kind&&(!('id'in command)||'id'in a.command&&a.command.id===command.id));
    if(item?.disabled)throw new Error(item.disabled);
    if(['share','copy-all','import-share','edit','copy','delete','new-server','new-proxy','new-via','connect'].includes(command.kind)&&this.unavailable())throw new Error(this.unavailable());
    const origin=source?.kind==='node'?source.path:source?.kind==='root'?'@root':source?.kind==='toolbar'?'@new':undefined;
    const id='id'in command?command.id:'',record=[...(this.catalog?.servers??[]),...(this.catalog?.proxies??[])].find(r=>r.id===id);
    if(['share','edit','copy','delete','locate-target'].includes(command.kind)&&!record)throw new Error(t("servers.entry.no.longer.exists.refresh.the.catalog",{},"资料已不存在，请刷新目录"));
    switch(command.kind){
      case 'disconnection':this.menu.close('immediate');await this.connectionActions?.showDisconnection(command.context);break;
      case 'share':this.menu.close('immediate');this.onSelection?.();await this.sharing.export(id);break;
      case 'copy-all':
        if(this.copyingAll)return;
        this.menu.close('immediate');this.copyingAll=true;this.render();
        try{await this.sharing.copyAll();}finally{this.copyingAll=false;this.render();}
        break;
      case 'import-share':this.menu.close('immediate');this.onSelection?.();this.sharing.import();break;
      case 'reload':await this.start();break;
      case 'new-server':this.openEditor({kind:'new-server'},origin);break;
      case 'new-proxy':this.openEditor({kind:'new-proxy'},origin);break;
      case 'new-via':this.openEditor({kind:'new-server',path:command.path},command.path);break;
      case 'edit':this.openEditor({kind:'edit',id},origin);break;
      case 'copy':if(record!.protocol==='ssh')this.openEditor({kind:'copy',id},origin);else{await this.listMutation({op:'copyProxy',id});this.notify(t("servers.proxy.details.copied.without.passwords.or.passphrases",{},"已复制代理资料，未复制密码或口令"));}break;
      case 'locate-target':await this.perform({name:'locate-target',id});break;
      case 'delete':{
        if(this.connections.some(v=>v.serverId===id&&v.state==='connecting'))throw new Error(t("servers.cancel.the.connection.and.wait.for.it.to",{},"请先取消连接并等待结束"));
        const deps=referenced(this.catalog!,id);if(deps.length){await this.confirm(()=>(t("servers.this.entry.is.referenced",{},"此资料正在被引用")),()=>(t("servers.edit.these.server.paths.first",{value0:(deps.map(s=>s.name).join('、'))},"请先编辑以下服务器的路径：{value0}")),()=>(t("servers.got.it",{},"知道了")));if(path)this.focusPath(path);break;}
        const revision=this.catalog!.revision;
        if(await this.confirm(()=>(t("servers.delete.this.entry",{},"删除这条资料？")),()=>(t("servers.delete.and.its.current.credentials.remote.servers.and",{count:(record!.name),value0:(record!.name)},"删除「{value0}」及其当前凭据。远端服务器和本机私钥文件不受影响。")),()=>(t("servers.delete.details",{},"删除资料")))){
          this.busy=true;try{await this.mutate({op:record!.protocol==='socks5'?'deleteProxy':'deleteServer',id},revision);this.state.selected='';this.render();this.focusPath(path??'');this.notify(t("servers.entry.deleted",{},"资料已删除"));}finally{this.busy=false;this.render();}
        }else if(path)this.focusPath(path);break;
      }
      case 'connect':{
        const node=this.tree!.index.get(command.path);if(!node?.target||node.kind!=='ssh'||node.recordId!==id)throw new Error(t("servers.this.location.is.not.a.server.target",{},"此位置不是服务器目标"));
        if(!this.connectionActions)throw new Error(t("servers.connection.service.is.not.ready",{},"连接服务尚未就绪"));await this.connectionActions.connect(id);break;
      }
      case 'focus':if(!this.connectionActions)throw new Error(t("servers.connection.service.is.not.ready",{},"连接服务尚未就绪"));await this.connectionActions.focusWorkspace(id,command.attempt);break;
      case 'cancel-attempt':if(!this.connectionActions)throw new Error(t("servers.connection.service.is.not.ready",{},"连接服务尚未就绪"));await this.connectionActions.cancelAttempt(command.attempt);break;
      case 'continue-attempt':if(!this.connectionActions)throw new Error(t("servers.connection.service.is.not.ready",{},"连接服务尚未就绪"));await this.connectionActions.continueAttempt(command.attempt,command.question);break;
    }
  }
  private async performEditor(input:LocalAction){
    const {name,id}=input,f=this.top();
    if(f?.kind!=='editor'||this.disposed||this.busy||f.save)return;
    const d=f.draft;
    switch(name){
      case "remove-tag":d.tagIds=d.tagIds.filter(tag=>tag!==id);this.renderEditor(f);break;
      case "remove-new-tag":d.newTagNames.splice(Number(input.index),1);this.renderEditor(f);break;
      case "cancel": await this.cancel(f); break;
      case "reload-editor": {
        if (!d.id) {
          if (!await this.start(true)) throw new Error(this.readError || t("servers.unable.to.read.server.catalog",{},"无法读取服务器目录"));
          if(f!==this.top()||f.draft!==d||f.save)return;
          f.revision = this.catalog!.revision; f.error = "";
          f.notice = d.copySource?t("servers.input.is.preserved.reused.credentials.use.the.original",{},"输入已保留；沿用凭据时将使用原服务器当前的值，记住选项保持当前选择。"):t("servers.input.is.preserved.review.paths.and.tags.before",{},"输入已保留，请核对路径与标签后再次保存。");
          this.refreshPreview(f); break;
        }
        if (!await this.confirm(()=>(t("servers.read.the.form.again",{},"重新读取表单？")), ()=>(t("servers.current.input.will.be.replaced.by.the.latest",{},"当前输入将被目录中最新保存的资料替换。")), ()=>(t("servers.read.again",{},"重新读取")))) break;
        if (!await this.start(true)) throw new Error(this.readError || t("servers.unable.to.read.server.catalog",{},"无法读取服务器目录"));
        if(f!==this.top()||f.draft!==d||f.save)return;
        const r = (f.proxy ? this.catalog!.proxies : this.catalog!.servers).find(r => r.id === d?.id);
        if (d?.id && !r) throw new Error(t("servers.entry.deleted.current.draft.is.preserved",{},"资料已被删除，当前草稿已保留"));
        f.draft = newDraft(r); if (f.proxy && !r) { f.draft.port = "1080"; f.draft.authType = "none"; }
        f.initial = JSON.stringify(f.draft); f.revision = this.catalog!.revision; f.error = ""; this.refreshPreview(f); this.render(); break;
      }
      case "inline-proxy": this.openEditor({kind:'new-proxy',parent:f}); break;
      case "add-ssh": case "add-socks":
        if (d) {
          d.route.push(name === "add-ssh" ? { id: crypto.randomUUID(), kind: "ssh", serverId: "" } : { id: crypto.randomUUID(), kind: "socks5", proxyId: "" });
          this.refreshPreview(f); f.dialog.querySelector<HTMLElement>(`[data-step="${d.route.length - 1}"]`)?.focus();
        }
        break;
      case "step-up": case "step-down": case "step-remove": {
        const i = Number(input.index); const j = i + (name === "step-up" ? -1 : 1);
        if (name === "step-remove") d.route.splice(i, 1);
        else if (j >= 0 && j < d.route.length) [d.route[i], d.route[j]] = [d.route[j], d.route[i]];
        this.refreshPreview(f); break;
      }
      case "clear-secret": d.clearSecret = !d.clearSecret; d.password = ""; this.refreshPreview(f); break;
      case "choose-key": {
        const previous=d.privateKeyPath;
        const path = await chooseLocalPath("privateKey");
        if (typeof path === "string" && f === this.top() && !f.save && d===f.draft && d.authType==="privateKey" && previous===d.privateKeyPath && path!==previous) { if (d.copySource) d.clearSecret = true; d.privateKeyPath = path; this.refreshPreview(f); } break;
      }
    }
  }
  private async perform(input:LocalAction) {
    const {name,id}=input;
    const f = this.top();
    if (this.disposed || this.busy) return;
    if(f?.kind==='editor'&&f.save){
      if(name==='cancel')await this.cancel(f);
      if(name==='check-save')await f.save?.check();
      if(name==='compare-catalog')await this.compareCatalog(f);
      return;
    }
    if (name === "confirm-no" || name === "confirm-yes") return;
    if(name==='new-menu'&&(this.readError||this.catalog?.error))throw new Error(this.readError||this.catalog!.error!);
    if(["remove-tag","remove-new-tag","cancel","reload-editor","inline-proxy","add-ssh","add-socks","step-up","step-down","step-remove","clear-secret","choose-key"].includes(name))return this.performEditor(input);
    switch (name) {
      case "select":
        this.onSelection?.();
        this.selectRecord(id,input.path); this.render();
        if(matchMedia('(max-width: 760px)').matches)enterMotion(this.host.querySelector<HTMLElement>('.catalog-detail')!,'x');
        this.host.querySelector<HTMLElement>(matchMedia("(max-width: 760px)").matches ? '.catalog-detail [data-connect-server], .catalog-detail [data-server-action="edit"]' : `[data-path="${CSS.escape(this.state.selected)}"]`)?.focus();
        break;
      case "collapse": {const path=input.path!;this.state.collapsed.has(path)?this.state.collapsed.delete(path):this.state.collapsed.add(path);this.render(true);this.host.querySelector<HTMLElement>(`[data-path="${CSS.escape(path)}"]`)?.focus();break;}
      case "back": {
        const selected = this.state.selected; this.state.detailOpen = false; this.render();
          if(matchMedia('(max-width: 760px)').matches)enterMotion(this.host.querySelector<HTMLElement>('.catalog-directory')!,'back');
        this.host.querySelector<HTMLElement>(`[data-path="${CSS.escape(selected)}"]`)?.focus();
        break;
      }

      case "new-menu": this.openMenu(this.host.querySelector<HTMLElement>('#catalog-new-menu')!); break;
      case "toggle-tag": this.state.tags=this.state.tags.includes(id)?this.state.tags.filter(tag=>tag!==id):[...this.state.tags,id];this.render();break;
      case "clear-tags":this.state.tags=[];this.render();break;
      case "reveal":this.state.query="";this.state.tags=[];this.selectRecord(this.tree!.index.get(this.state.selected)?.recordId??"");this.render();break;
      case "clear-filters": this.state.query = ""; this.state.tags = []; this.render(); this.host.querySelector<HTMLElement>("#catalog-query")?.focus(); break;
      case "locate": case "locate-target": {
        if (f) { if (await this.confirm(()=>(t("servers.leave.this.form",{},"离开当前表单？")), ()=>(t("servers.close.the.form.before.locating.this.entry.unsaved",{},"先关闭表单，再定位这条资料；未保存的修改将被放弃。")), ()=>(t("servers.locate.entry",{},"定位资料")))) { this.dismiss(f); } else break; }
        this.onSelection?.();this.selectRecord(id,name==="locate"?input.path:this.catalog!.servers.find(s=>s.id===id)?targetPath(this.catalog!.servers.find(s=>s.id===id)!):undefined);
        const filtered=filterTree(this.tree!,this.catalog!,{query:this.state.query,tags:this.state.tags});if(!filtered.index.has(this.state.selected)||name==="locate-target"&&!filtered.index.get(this.state.selected)?.target){this.state.tags=[];this.state.query="";}this.render();break;
      }
      case "recover":
        if (await this.confirm(()=>(t("servers.restore.catalog.from.backup",{},"从备份恢复目录？")), ()=>(t("servers.restore.the.last.valid.catalog.and.keep.the",{},"会恢复上一份有效目录，当前文件另存保留。备份可能包含旧密码。")), ()=>(t("servers.restore.catalog",{},"恢复目录")))) { this.acceptCatalog(await this.api.recover()); this.render(); this.notify(t("servers.catalog.restored",{},"目录已恢复")); } break;
    }
  }
  private async listMutation(change: Change) {
    this.busy = true;
    try { const id = await this.mutate(change); if (id) this.selectRecord(id); this.render(); }
    finally { this.busy = false; this.render(); }
  }
}
