export type Language = 'zh-CN' | 'en';
export type LanguagePreference = 'system' | Language;
export interface LocaleState {preference:LanguagePreference;language:Language;revision:string;systemFallback?:'unsupported'|'unavailable'}
export type Catalogs = Partial<Record<Language,Record<string,string|{one:string;other:string}>>>;
export type Translator = (key:string,args?:Record<string,unknown>,fallback?:string)=>string;
export const initial: Readonly<LocaleState>;
export function valid(value:unknown): value is LocaleState;
export function createLocaleStore(): {get():Readonly<LocaleState>;accept(value:LocaleState,beforeNotify?:(state:Readonly<LocaleState>)=>void):boolean;subscribe(change:(state:Readonly<LocaleState>)=>void):()=>void};
export function createTranslator(catalogs:Catalogs,language?:Language|(()=>Language)):Translator;
export function localizeDeclaration<T>(declaration:T,catalogs:Catalogs,language:Language,pageId:string):T;
