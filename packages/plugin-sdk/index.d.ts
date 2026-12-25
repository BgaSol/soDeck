export type Language = 'zh-CN'|'en';
export interface LocaleState {preference:'system'|Language;language:Language;revision:string;systemFallback?:'unsupported'|'unavailable'}
export type Catalogs=Partial<Record<Language,Record<string,string|{one:string;other:string}>>>;
export type Translator=(key:string,args?:Record<string,unknown>,fallback?:string)=>string;
export interface Context {workspaceId:string;serverId:string;connectionId:string;generation:number}
export interface ApiError extends Error {code:string|number;data?:{code?:string;dispatch?:'notSent'|'unknown';[key:string]:unknown}}
export interface Mount {locale?:LocaleState;surfaceId:string;viewId:string;viewType:string;context:Context;readOnly:boolean;connected:boolean;connectionEnded?:boolean;workspaceConnected?:boolean;visible:boolean;data:unknown;tokens:Record<string,string>;settings:unknown;capabilities?:{viewRead?:boolean;viewChanged?:boolean}}
export interface ViewChanged {viewId:string;context:Context;revision:string}
export type PageMethod='read'|'data'|'event'|'state'|'clipboard'|'settings'|'localFiles'|'openView'|'closeView';
export interface PageClient {
  readonly channel:string;
  readonly locale:LocaleState;
  createTranslator(catalogs:Catalogs):Translator;
  request<T=unknown>(method:PageMethod,params:Record<string,unknown>):Promise<T>;
  prepared(flush?:boolean,localFiles?:boolean):void;
  flushed(id:string,error?:Error|string):void;
  interaction():void;
}
declare global {
  interface Window {sodeck:PageClient}
  interface WindowEventMap {
    'sodeck:viewChanged':CustomEvent<ViewChanged>;
    'sodeck:resumed':CustomEvent;
  }
  const sodeck:PageClient
}
