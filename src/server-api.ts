import type { Operation } from './close';
import type { Context } from './workspaces';
import {t,ht} from './localization.ts';
import { invoke } from "@tauri-apps/api/core";

export type RouteStep = { id: string; kind: "ssh"; serverId: string } | { id: string; kind: "socks5"; proxyId: string };
export interface Authentication {
  type: "password" | "privateKey" | "none" | "usernamePassword";
  privateKeyPath?: string | null;
  username?: string;
  hasSavedSecret: boolean;
  hasSessionSecret: boolean;
}
export interface Endpoint {
  id: string; name: string; host: string; port: number;
  authentication: Authentication; createdAt: string; updatedAt: string;
}
export interface Server extends Endpoint { protocol: "ssh"; username: string; tagIds: string[]; route: RouteStep[] }
export interface Proxy extends Endpoint { protocol: "socks5" }
export interface Catalog {
  schemaVersion: 2; revision: number; tags: { id: string; name: string }[];
  servers: Server[]; proxies: Proxy[]; error: string | null; canRecover: boolean;
}
export type SecretChange = { action: "keep"; remember: boolean } | { action: "replace"; value: string; remember: boolean } | { action: "clear" };
export interface Draft {
  id: string | null; name: string; host: string; port: string; username: string;
  tagIds: string[]; newTagNames: string[]; tagInput: string; authType: Authentication["type"]; privateKeyPath: string;
  password: string; remember: boolean; clearSecret: boolean;
  route: RouteStep[]; routed: boolean;
  copySource?: Pick<Server, "id" | "name" | "authentication">;
}
export type Change =
  | { op: "saveServer" | "saveProxy"; draft: Record<string, unknown> }
  | { op: "deleteServer" | "deleteProxy" | "copyProxy" | "deleteTag"; id: string }
  | { op: "saveTag"; id: string | null; name: string };
export interface AffectedConnection {serverId:string;attemptId:string;context:Context|null;windowId:string;endpoint:string;state:string;error?:string}
export interface ChangePreview {revision:number;unchanged:boolean;targets:AffectedConnection[]}
export type ApplyResult = {state:'accepted';operation:Operation} | {state:'requiresReview';preview:ChangePreview};
export function writeRejection(reason:unknown):string|undefined {
  if(reason && typeof reason==='object' && 'kind' in reason && reason.kind==='rejected'
      && 'message' in reason && typeof reason.message==='string')return reason.message;
}
export const serverApi = {
  read: () => invoke<Catalog>("server_catalog"),
  change: (revision: number, change: Change) => invoke<{ catalog: Catalog; selectedId: string | null }>("change_catalog", { revision, change }),
  preview: (revision:number,change:Change) => invoke<ChangePreview>('preview_catalog_change',{revision,change}),
  apply: (requestId:string,revision:number,change:Change,targets:AffectedConnection[]) => invoke<ApplyResult>('apply_connection_configuration',{requestId,revision,change,targets}),
  applyRequest: (requestId:string) => invoke<Operation|null>('connection_configuration_request',{requestId}),
  recover: () => invoke<Catalog>("recover_catalog"),
};
export type ServerApi = typeof serverApi;
export function newDraft(record?: Server | Proxy): Draft {
  return {
    id: record?.id ?? null, name: record?.name ?? "", host: record?.host ?? "",
    port: String(record?.port ?? 22), username: record?.protocol === "ssh" ? record.username : record?.authentication.username ?? "",
    tagIds: record?.protocol === "ssh" ? [...record.tagIds] : [], newTagNames: [], tagInput: "", authType: record?.authentication.type ?? "password",
    privateKeyPath: record?.authentication.privateKeyPath ?? "", password: "",
    remember: record?.authentication.hasSavedSecret ?? true, clearSecret: false,
    route: record?.protocol === "ssh" ? structuredClone(record.route) : [], routed: record?.protocol === "ssh" && record.route.length > 0,
  };
}
export function newCopyDraft(source: Server): Draft {
  const draft = newDraft(source);
  draft.id = null;
  draft.name += t("server.api.copy",{}," 副本");
  draft.copySource = structuredClone({ id: source.id, name: source.name, authentication: source.authentication });
  draft.route.forEach(step => step.id = crypto.randomUUID());
  draft.remember = source.authentication.hasSavedSecret || !source.authentication.hasSessionSecret;
  return draft;
}
export function newViaDraft(route:RouteStep[],tags:string[]):Draft {
  const draft=newDraft();draft.routed=true;draft.tagIds=[...tags];
  draft.route=route.map(step=>({...step,id:crypto.randomUUID()}));return draft;
}
export function canCopySecret(d: Draft) {
  const auth = d.copySource?.authentication;
  return !!auth && (auth.hasSavedSecret || auth.hasSessionSecret) && auth.type === d.authType
    && (d.authType !== "privateKey" || (auth.privateKeyPath ?? "").trim() === d.privateKeyPath.trim());
}
export function toInput(d: Draft, proxy: boolean) {
  const secret: SecretChange = d.password ? { action: "replace", value: d.password, remember: d.remember } : d.clearSecret ? { action: "clear" } : { action: "keep", remember: d.remember };
  const common = { id: d.id, name: d.name, host: d.host, port: Number(d.port), authentication: { type: d.authType, username: d.username, privateKeyPath: d.privateKeyPath || null, secret } };
  return proxy ? common : { ...common, ...(canCopySecret(d) && !d.id && !d.password && !d.clearSecret ? { copyFromId: d.copySource!.id } : {}), username: d.username, tagIds: [...d.tagIds], newTagNames: [...d.newTagNames], route: d.routed ? d.route.map(step => ({ ...step, id: d.id ? step.id : "" })) : [] };
}
export function commitTagInput(d:Draft,c:Catalog) {
  for(const name of d.tagInput.split(/[,，]/).map(name=>name.trim()).filter(Boolean)) {
    const tag=c.tags.find(tag=>tag.name.toLowerCase()===name.toLowerCase());
    if(tag){if(!d.tagIds.includes(tag.id))d.tagIds.push(tag.id);}
    else if(!d.newTagNames.some(value=>value.toLowerCase()===name.toLowerCase()))d.newTagNames.push(name);
  }
  d.tagInput='';
}
export const address = (r: Pick<Endpoint, "host" | "port">) => `${r.host.includes(":") ? `[${r.host}]` : r.host}:${r.port}`;
export const referenced = (catalog: Catalog, id: string) => catalog.servers.filter(s => s.route.some(r => r.kind === "ssh" ? r.serverId === id : r.proxyId === id));
