import {withLanguageUpdate} from './dom-update';
import {t,ht,locale,subscribeLocale} from './localization.ts';
import { enterMotion, exitMotion } from './motion.js';
import { updateDOM } from './dom-update';
import type { HostTabTarget, TabTarget } from './tab-navigation';
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { escape as e } from "./ui";

export type CloseTarget = {kind:"connections";ids:string[]} | {kind:"views";ids:string[]} | {kind:"workspace";id:string} | {kind:"host";id:string} | {kind:"group";id:string;workspaceId:string} | {kind:"window";id:string} | {kind:"application";action:"exit"|"restart"|"installAndRestart"|"applyUpdates"};
export interface CloseDraft {id:string;title:string;dirty:boolean;busy:boolean;error?:string}
export type ExpectedTab = {kind:'host';target:HostTabTarget} | {kind:'page';target:TabTarget};
interface Operation {configurationApply?:{saved:boolean;targets:{serverId:string;endpoint:string;state:string;error?:string}[]};updateSummary?:{prepared:string[];interrupted:string[]};id:string;window:string;target:CloseTarget;phase:string;failedStage?:string;revision:number;inputRound:number;decisionRevision:number;decision?:string;workspaces:string[];views:string[];inputs:Record<string,unknown|null>;dirty:CloseDraft[];error?:string;adoptedBy?:string}
type Call = <T>(command:string,args?:Record<string,unknown>)=>Promise<T>;
export type HostInputs = (decision:"collect"|"save"|"discard",operationId:string)=>Promise<CloseDraft[]>;

/** The browser synchronizes inputs and displays decisions. Core owns execution. */
export class CloseCoordinator {
  private stopLocale=subscribeLocale(()=>withLanguageUpdate(()=>{if(this.dialogOperation){const op=this.operations.get(this.dialogOperation);if(op)this.paint(op);}}));
  private operations = new Map<string,Operation>();
  private reporting = new Map<string,Promise<void>>();
  private reports = new Map<string,Record<string,unknown>>();
  private automaticDecisions = new Map<string,number|'failed'>();
  private recovering?: Promise<void>;
  private listeners:UnlistenFn[]=[];
  private dialog?:HTMLDialogElement;
  private dialogOperation?:string;
  private applyProgress?:HTMLElement;
  private disposed=false;
  private timer?:ReturnType<typeof setInterval>;
  hostInputs:HostInputs=async()=>[];
  constructor(private call:Call,private windowId:()=>string,private flush:(ids:string[])=>Promise<unknown>,private block:(ids:string[],blocked:boolean,host:boolean)=>void,private notify:(text:string)=>void) {}
  async start() {
    await this.call("close_register_host");
    for(const name of ["core-close-inputs","core-close-changed"]) {
      const unlisten=await listen<Operation>(name,event=>this.receive(event.payload));
      if(this.disposed)unlisten();else this.listeners.push(unlisten);
    }
    if(this.disposed)return;
    await this.recover();
    if(this.disposed)return;
    this.timer=setInterval(()=>void this.recover().catch(()=>{}),500);
  }
  private recover() {
    if(this.recovering)return this.recovering;
    this.recovering=(async()=>{
      const operations=await this.call<Operation[]>("close_operations");
      if(this.disposed)return;
      const present=new Set(operations.map(o=>o.id));
      for(const [id,old] of this.operations)if(!present.has(id)&&!["completed","aborted"].includes(old.phase)) {
        try {
          const current=await this.call<Operation>("close_status",{operationId:id});this.receive(current);continue;
        } catch(error) {if(!(error&&typeof error==='object'&&'data'in error&&(error.data as {code?:string})?.code==='closeOperationExpired'))continue;}
        this.operations.delete(id);
        if(this.dialogOperation===id)this.dismissDialog();
      }
      for(const op of operations)this.receive(op);
      this.updateBlock();
    })().finally(()=>{this.recovering=undefined;});
    return this.recovering;
  }
  private updateBlock() {
    const active=[...this.operations.values()].filter(o=>!["completed","aborted"].includes(o.phase)&&!o.adoptedBy);
    this.block([...new Set(active.flatMap(o=>o.views))],active.length>0,active.some(o=>(o.phase!=="preparing"||this.reports.has(`${o.id}/${o.inputRound}`))&&(o.target.kind==="application"||o.target.kind==="window")));
  }
  private receive(op:Operation) {
    if(this.disposed||(!(this.windowId() in op.inputs)&&op.window!==this.windowId()))return;
    if((this.operations.get(op.id)?.revision??0)>op.revision)return;
    const previous=this.operations.get(op.id);
    this.operations.set(op.id,op);
    const reportKey=`${op.id}/${op.inputRound}`;
    for(const key of this.reporting.keys())if(key.startsWith(`${op.id}/`)&&key!==reportKey)this.reporting.delete(key);
    for(const key of this.reports.keys())if(key.startsWith(`${op.id}/`)&&key!==reportKey)this.reports.delete(key);
    const terminal=["completed","aborted"].includes(op.phase)||Boolean(op.adoptedBy);
    this.updateBlock();
    this.paintApplyProgress();
    if(terminal) {
      if(op.configurationApply?.saved&&previous&&!['completed','aborted'].includes(previous.phase)){
        const failed=op.configurationApply.targets.filter(target=>target.state==='failed');
        if(failed.length)this.notify(t('connectionChange.partial',{count:failed.length},'{count} 台服务器重新连接失败；配置已保存，可在连接页重试'));
      }
      this.automaticDecisions.delete(op.id);
      if(this.dialogOperation===op.id)this.dismissDialog();
      for(const key of this.reporting.keys())if(key.startsWith(`${op.id}/`))this.reporting.delete(key);
      for(const key of this.reports.keys())if(key.startsWith(`${op.id}/`))this.reports.delete(key);
      if(this.operations.size>128)for(const [id,old] of this.operations)if(["completed","aborted"].includes(old.phase)&&id!==op.id){this.operations.delete(id);break;}
      return;
    }
    if(op.inputs[this.windowId()]===null && (op.phase==="preparing"||op.decision))void this.report(op);
    if(op.window===this.windowId() && op.phase!=="preparing")this.paint(op);
  }
  private paintApplyProgress(){
    const operations=[...this.operations.values()].filter(op=>op.window===this.windowId()&&op.configurationApply?.saved&&op.phase==='cleaning'&&!op.adoptedBy);
    if(!operations.length){this.applyProgress?.remove();this.applyProgress=undefined;return;}
    if(!this.applyProgress){this.applyProgress=document.createElement('aside');this.applyProgress.className='configuration-apply-progress connection-card';this.applyProgress.setAttribute('aria-label',t('connectionChange.progress',{},'连接配置生效进度'));document.body.append(this.applyProgress);
      this.applyProgress.addEventListener('click',event=>{const id=(event.target as Element).closest<HTMLElement>('[data-apply-cancel]')?.dataset.applyCancel;const op=id?this.operations.get(id):undefined;if(op)void this.decide(op,'cancel');});}
    const labels:Record<string,string>={pending:t('connectionChange.pending',{},'等待切换'),connecting:t('connectionChange.connecting',{},'正在连接'),connected:t('connectionChange.connected',{},'已连接'),failed:t('connectionChange.failed',{},'连接失败'),cancelled:t('connectionChange.cancelledAttempt',{},'已取消')};
    updateDOM(this.applyProgress,operations.map(op=>`<div data-dom-key="${e(op.id)}"><p role="status">${ht('connectionChange.switching',{},'配置已保存，正在结束旧资源并重新连接…')}</p><details><summary>${ht('connectionChange.resultCount',{count:op.configurationApply!.targets.filter(t=>t.state==='connected').length,total:op.configurationApply!.targets.length},'{count}/{total} 台已连接')}</summary><ul>${op.configurationApply!.targets.map(target=>`<li>${e(target.endpoint)} · ${e(labels[target.state]??target.state)}${target.error?` · ${e(target.error)}`:''}</li>`).join('')}</ul></details><button data-apply-cancel="${e(op.id)}">${ht('connectionChange.cancelRemaining',{},'取消未完成重连')}</button></div>`).join(''));
  }
  private report(op:Operation) {
    const key=`${op.id}/${op.inputRound}`;
    if(this.reporting.has(key))return this.reporting.get(key)!;
    const job=(async()=>{
      if(!this.reports.has(key)) {
      let error:string|undefined,drafts:CloseDraft[]=[],surfaces:unknown=[];
      try {
        if(!op.decision)surfaces=await this.flush(op.views);
        if(op.target.kind==="application"||op.target.kind==="window")drafts=await this.hostInputs((op.decision??"collect") as "collect"|"save"|"discard",op.id);
      } catch(reason){error=String(reason);}
      const current=this.operations.get(op.id);
      if(this.disposed || current?.inputRound!==op.inputRound || ["completed","aborted"].includes(current?.phase??"") || current?.adoptedBy)return;
      this.reports.set(key,{drafts,error,surfaces});
      this.updateBlock();
      }
      const latest=await this.call<Operation>("close_report_inputs",{operationId:op.id,inputRound:op.inputRound,report:this.reports.get(key)});
      this.receive(latest);
    })().catch(error=>{this.reporting.delete(key);if(!this.disposed)this.notify(String(error));});
    this.reporting.set(key,job);
    return job;
  }
  async request(target:CloseTarget,expectedTab?:ExpectedTab):Promise<boolean> {
    const op=await this.call<Operation>("close_prepare",{requestId:crypto.randomUUID(),target,...(expectedTab?{expectedTab}:{})});this.receive(op);
    while(!this.disposed) {
      const current=await this.call<Operation>("close_status",{operationId:op.id});this.receive(current);
      if(current.phase==="completed")return true;
      if(current.phase==="aborted")return false;
      if(current.adoptedBy)return false;
      await new Promise(resolve=>setTimeout(resolve,200));
    }
    return false;
  }
  private paint(op:Operation) {
    if(op.configurationApply?.saved&&op.phase==='cleaning'){if(this.dialogOperation===op.id)this.dismissDialog();return;}
    // A clean tab close needs no modal: even a brief dialog blurs input inside an iframe.
    if(!this.dialog&&!op.error&&!op.dirty.length&&op.phase!=='failed'&&this.automaticDecisions.get(op.id)!=='failed'&&(op.target.kind==='views'||op.target.kind==='host'||op.target.kind==='connections')) {
      if(op.phase==='deciding'&&!op.decision&&this.automaticDecisions.get(op.id)!==op.decisionRevision){
        this.automaticDecisions.set(op.id,op.decisionRevision);void this.decide(op,'discard');
      }
      return;
    }
    const entering=!this.dialog;
    if(this.dialogOperation && this.dialogOperation!==op.id)return;
    if(!this.dialog) {
      this.dialog=document.createElement("dialog");this.dialog.className="component-close-dialog";this.dialogOperation=op.id;
      this.dialog.addEventListener("cancel",event=>{event.preventDefault();const current=this.operations.get(op.id)!;if(["preparing","deciding"].includes(current.phase))void this.decide(current,"cancel");});
      this.dialog.addEventListener("click",event=>{
        const action=(event.target as Element).closest<HTMLElement>("[data-decision]")?.dataset.decision;
        const current=this.operations.get(op.id)!;
        if(action==="retry")void this.call<Operation>("close_retry",{operationId:op.id}).then(o=>this.receive(o)).catch(e=>this.notify(String(e)));
        else if(action==="exit")void (current.target.kind==="application"?this.call<Operation>("close_exit_after_failure",{operationId:op.id}).then(o=>this.receive(o)):this.request({kind:"application",action:"exit"})).catch(e=>this.notify(String(e)));
        else if(action)void this.decide(current,action);
      });
      document.body.append(this.dialog);this.dialog.showModal();
    }
    const renderKey=JSON.stringify([locale().revision,op.phase,op.failedStage,op.decision,op.decisionRevision,op.error,op.dirty,op.updateSummary]);
    if(this.dialog.dataset.renderKey===renderKey)return;
    this.dialog.dataset.renderKey=renderKey;
    const focus=(document.activeElement as HTMLElement)?.dataset.decision;
    const labels:Record<string,string>={preparing:t("close.synchronizing.input.across.windows",{},"正在同步各窗口的输入…"),deciding:t("close.review.unsaved.changes.and.running.tasks",{},"请确认未保存内容和运行任务。"),cleaning:t("close.stopping.components.and.waiting.for.resources.to.be",{},"正在停止组件并等待资源释放…"),finalizing:t("close.completing.the.window.or.application.action",{},"正在完成窗口或应用操作…"),failed:t("close.closing.is.incomplete.resources.already.stopped.will.remain",{},"关闭尚未完成，已停止的资源将保持停止。")};
    const restarting = op.target.kind === "application" && op.target.action !== "exit";
    const interruption = op.updateSummary?.interrupted.length ? `<p>${ht("close.updates.that.are.not.ready.will.pause.and",{},"尚未准备好的更新将中断，重新打开后继续：")}</p><ul>${op.updateSummary.interrupted.map(name=>`<li>${e(name)}</li>`).join("")}</ul>` : "";
    const prepared = restarting && op.updateSummary?.prepared.length ? `<p>${ht("close.apply.now",{},"本次应用：")}</p><ul>${op.updateSummary.prepared.map(name=>`<li>${e(name)}</li>`).join("")}</ul><p>${ht("close.current.connections.and.tasks.will.end",{},"当前连接和任务会结束。")}</p>` : "";
    const title = op.target.kind === "connections" ? t("connectionChange.title",{},"保存并重新连接") : op.target.kind === "application" ? restarting ? t("close.restart.and.apply",{},"重启并应用") : t("close.close.application",{},"关闭应用") : op.target.kind === "window" ? t("close.close.window",{},"关闭窗口") : op.target.kind === "host" ? t("close.close.server.tab",{},"关闭服务器标签") : op.target.kind === "workspace" ? t("close.close.workspace",{},"关闭工作区") : t("close.close.component.page",{},"关闭组件页面");
    updateDOM(this.dialog,`<h2>${title}</h2><p role="status">${op.configurationApply?(op.configurationApply.saved?t("connectionChange.switching",{},"配置已保存，正在结束旧资源并重新连接…"):t("connectionChange.protect",{},"处理未保存内容后，将结束旧连接；终端、传输和代理会中断。")):labels[op.phase]??t("close.closing",{},"正在关闭…")}</p>${prepared}${interruption}${op.error?`<p class="error-box" role="alert">${e(op.error)}</p>`:""}<ul>${op.dirty.map(v=>`<li>${e(v.title)}${v.busy?t("close.task.running",{}," · 任务运行中"):""}${v.error?` · ${e(v.error)}`:""}</li>`).join("")}</ul><footer>${op.phase==="preparing"||op.phase==="deciding"?`<button data-decision="cancel">${ht("close.cancel",{},"取消")}</button>${op.phase==="deciding"&&!op.decision?`<button data-decision="discard" ${op.configurationApply&&op.error?"disabled":""}>${op.configurationApply?t("connectionChange.discard",{},"放弃修改、停止任务并保存重连"):op.dirty.length ? t("close.discard.and.close",{},"放弃并关闭") : restarting ? t("close.restart.and.apply",{},"重启并应用") : t("close.continue.quitting",{},"继续退出")}</button>${op.dirty.length ? `<button class="primary" data-decision="save" ${op.error?"disabled":""}>${op.configurationApply?ht("connectionChange.saveDrafts",{},"保存到原服务器并重新连接"):ht("close.save.and.close",{},"保存并关闭")}</button>` : ""}`:""}`:op.phase==="failed"?`<button data-decision="retry">${op.configurationApply?ht("connectionChange.continue",{},"继续清理与连接"):ht("close.continue.closing",{},"继续完成关闭")}</button>${!op.configurationApply&&(op.target.kind!=="application"||op.failedStage==="finalizing")?`<button data-decision="exit">${ht("close.quit.application",{},"退出应用")}</button>`:""}`:""}${op.configurationApply?.saved&&!["completed","aborted"].includes(op.phase)?`<button data-decision="cancel">${ht("connectionChange.cancelRemaining",{},"取消未完成重连")}</button>`:""}</footer>`);if(entering)enterMotion(this.dialog);
    if(op.phase==="deciding"&&!op.decision&&!op.error&&!op.dirty.length&&!op.updateSummary?.interrupted.length&&this.automaticDecisions.get(op.id)!=='failed')void this.decide(op,"discard");
    if(focus)this.dialog.querySelector<HTMLButtonElement>(`[data-decision="${CSS.escape(focus)}"]`)?.focus();
  }
  private async decide(op:Operation,decision:string) {
    try {this.receive(await this.call<Operation>("close_decide",{operationId:op.id,decisionRevision:op.decisionRevision,decision}));}
    catch(error){if(this.automaticDecisions.get(op.id)===op.decisionRevision){this.automaticDecisions.set(op.id,'failed');this.paint(op);}this.notify(String(error));}
  }
  private dismissDialog() {
    if(this.dialog){exitMotion(this.dialog);this.dialog.close();this.dialog.remove();}
    this.dialog=undefined;this.dialogOperation=undefined;
  }
  dispose(){this.stopLocale();this.disposed=true;clearInterval(this.timer);this.listeners.forEach(fn=>fn());this.dismissDialog();this.applyProgress?.remove();this.automaticDecisions.clear();this.reporting.clear();this.reports.clear();this.operations.clear();}
}
