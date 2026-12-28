import {t} from './localization.ts';
import {canControlAttempt} from './connection-presentation.ts';
import type {ConnectionView, ConnectionsUi} from './connections';
import {routeTo, type ConnectionNode, type ConnectionTree} from './connection-tree.ts';
import type {Context} from './workspaces';

export type ConnectionActions=Pick<ConnectionsUi,'connect'|'cancelAttempt'|'continueAttempt'|'focusWorkspace'|'showDisconnection'>;
export type ServerCommand=
  | {kind:'new-server'|'new-proxy'|'reload'|'copy-all'|'import-share'}
  | {kind:'new-via';path:string}
  | {kind:'edit'|'copy'|'delete'|'locate-target'|'share';id:string;path?:string}
  | {kind:'connect';id:string;path:string}
  | {kind:'focus';id:string;attempt:string}
  | {kind:'cancel-attempt';attempt:string}
  | {kind:'disconnection';id:string;path:string;context:Context}
  | {kind:'continue-attempt';attempt:string;question:string};
export interface ServerAction {command:ServerCommand;label:string;detailLabel?:string;group:'connection'|'create'|'record'|'delete';disabled?:string;danger?:boolean}
export function serverActions(node:ConnectionNode|undefined,tree:ConnectionTree,connection:ConnectionView|undefined,unavailable=''):ServerAction[]{
  if(!node)return [
    {command:{kind:'new-server'},label:t("server.actions.new.ssh.server",{},"新增 SSH 服务器"),group:'create',disabled:unavailable},
    {command:{kind:'new-proxy'},label:t("server.actions.new.socks5.proxy",{},"新增 SOCKS5 代理"),group:'create',disabled:unavailable},
    {command:{kind:'reload'},label:t("server.actions.refresh.catalog",{},"刷新目录"),group:'record'},
    {command:{kind:'copy-all'},label:t("server.actions.copy.all",{},"复制全部"),group:'record',disabled:unavailable},
  ];
  if(!node.record)return [{command:{kind:'reload'},label:t("server.actions.refresh.catalog",{},"刷新目录"),group:'record'}];
  const id=node.recordId,path=node.key,actions:ServerAction[]=[];
  if(node.kind==='ssh'){
    if(!node.target)actions.push({command:{kind:'locate-target',id,path},label:t("server.actions.view.server.target",{},"查看服务器目标"),group:'connection'});
    else if(connection?.state==='connecting'){
      // The catalog is hosted only in the main window. Other windows use the picker.
      if(canControlAttempt(connection,'main')){
        if(connection.question)actions.push({command:{kind:'continue-attempt',attempt:connection.attemptId,question:connection.question.id},label:t("server.actions.continue.confirmation",{},"继续确认"),group:'connection'});
        actions.push({command:{kind:'cancel-attempt',attempt:connection.attemptId},label:t("server.actions.cancel.connection",{},"取消连接"),group:'connection'});
      }
    }else if(connection?.state==='connected')actions.push({command:{kind:'focus',id,attempt:connection.attemptId},label:t("server.actions.go.to.workbench",{},"前往工作台"),group:'connection'});
    else actions.push({command:{kind:'connect',id,path},label:connection?t("server.actions.reconnect",{},"重新连接"):t("server.actions.connect.to.server",{},"连接服务器"),group:'connection',disabled:unavailable});
    if(node.target&&connection?.lastDisconnection)actions.push({command:{kind:'disconnection',id,path,context:connection.lastDisconnection.context},label:t('connection.end.details',{},'查看原因'),group:'connection'});
  }
  let invalid=unavailable;try{routeTo(tree,path);}catch(error){invalid=String(error).replace(/^Error: /,'');}
  actions.push({command:{kind:'new-via',path},label:t("server.actions.new.server.through.this.node",{},"经此节点新增服务器"),group:'create',disabled:invalid},
    {command:{kind:'edit',id,path},label:connection?.state==='failed'?t("server.actions.edit.connection.details",{},"编辑连接资料"):t("server.actions.edit.details",{},"编辑资料"),detailLabel:connection?.state==='failed'?t("server.actions.edit.connection.details",{},"编辑连接资料"):t("server.views.edit",{},"编辑"),group:'record',disabled:unavailable},
    {command:{kind:'copy',id,path},label:t("server.actions.duplicate.details",{},"复制资料"),group:'record',disabled:unavailable},
    {command:{kind:'delete',id,path},label:t("server.actions.delete.details",{},"删除资料"),group:'delete',danger:true,disabled:unavailable||(connection?.state==='connecting'?t("server.actions.cancel.the.connection.and.wait.for.it.to",{},"请先取消连接并等待结束"):'')});
  if(node.kind==='ssh')actions.splice(actions.length-1,0,{command:{kind:'share',id,path},label:t("server.actions.share.connections",{},"分享连接"),group:'record',disabled:unavailable});
  return actions;
}
// The menu can follow a kind for keyboard navigation. A press belongs to
// the exact command issued by serverActions, including its attempt or question.
export const commandKey=(command:ServerCommand)=>JSON.stringify(command);
