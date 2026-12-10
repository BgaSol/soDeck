import {t,ht,locale} from './localization.ts';
import type { Context, Projection } from './workspaces';

export interface HostTabTarget { context: Context; hostId: string }
export interface TabTarget extends HostTabTarget { groupId: string }
export type TabAction = {kind:'console'} | {kind:'connect'} | {kind:'workspace';context:Context}
  | {kind:'page';target:TabTarget;viewId:string} | {kind:'create';target:TabTarget;actionKey:string};
export interface NavigationItem { id:string;title:string;detail:string;selected:boolean;enabled:boolean;action:TabAction }
export interface PageNavigation { target?:TabTarget;pages:NavigationItem[];liveIds?:string[];create?:{title:string;enabled:boolean;reason:string;busy?:boolean;action:TabAction} }
export interface TabNavigation {
  language?:'zh-CN'|'en';
  enabled:boolean;management:boolean;contextKey:string;workspaceTitle:string;
  servers:NavigationItem[];pages:NavigationItem[];create?:PageNavigation['create'];
  liveIds:string[];
}
export const sameContext=(a:Context,b:Context)=>a.workspaceId===b.workspaceId&&a.serverId===b.serverId&&a.connectionId===b.connectionId&&a.generation===b.generation;
export const sameTarget=(a:TabTarget,b:TabTarget)=>sameContext(a.context,b.context)&&a.hostId===b.hostId&&a.groupId===b.groupId;
export function sameAction(a:TabAction,b:TabAction):boolean{
  if(a.kind!==b.kind)return false;
  switch(a.kind){
    case 'console':case 'connect':return true;
    case 'workspace':return b.kind==='workspace'&&sameContext(a.context,b.context);
    case 'page':return b.kind==='page'&&sameTarget(a.target,b.target)&&a.viewId===b.viewId;
    case 'create':return b.kind==='create'&&sameTarget(a.target,b.target)&&a.actionKey===b.actionKey;
  }
}

export function projectTabs(state:Projection|undefined,management:boolean,enabled:boolean,pages:PageNavigation):TabNavigation {
  const current=state?.workspaces.find(w=>w.context.workspaceId===state.window.activeWorkspace);
  const servers:NavigationItem[]=[];
  if(state?.window.role==='main')servers.push({id:'console',title:'SoDeck',detail:t("tab.navigation.sodeck.console",{},"SoDeck 管理台"),selected:management,enabled:true,action:{kind:'console'}});
  for(const w of state?.workspaces??[])servers.push({id:w.context.workspaceId,title:w.name,detail:`${w.endpoint} · ${w.connected?t("tab.navigation.connected",{},"已连接"):t("tab.navigation.disconnected",{},"已断开")}`,selected:!management&&w===current,enabled:true,action:{kind:'workspace',context:w.context}});
  return {language:locale().language,enabled:enabled&&Boolean(state),management:management||!current,contextKey:JSON.stringify([state?.window.id,management,current?.context,pages.target?.hostId,pages.target?.groupId]),workspaceTitle:current?.name??t("tab.navigation.server",{},"服务器"),servers,pages:management?[]:pages.pages,create:management?undefined:pages.create,liveIds:pages.liveIds??[]};
}
