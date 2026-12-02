import type {UnlistenFn} from '@tauri-apps/api/event';
import {createLocaleStore, createTranslator, type LocaleState, type LanguagePreference} from '../packages/localization/index.js';
import zh from './locales/zh-CN.json' with {type:'json'};
import en from './locales/en.json' with {type:'json'};
export type {LocaleState, LanguagePreference};
const store = createLocaleStore();
export const locale = () => store.get();
export const t = createTranslator({'zh-CN':zh,en}, () => locale().language);
const escapeText=(value:string)=>value.replace(/[&<>"']/g,char=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[char]!));
/** Only the message's literal text is escaped; args are the existing safe HTML expressions. */
export function ht(key:string,args:Record<string,unknown>={},fallback=''){
  return escapeText(t(key,typeof args.count==='number'?{count:args.count}:{},fallback)).replace(/\{([A-Za-z][A-Za-z0-9_]*)\}/g,(token,name)=>Object.hasOwn(args,name)?String(args[name]):token);
}
export const subscribeLocale = store.subscribe;
export function acceptLocale(state: LocaleState) {
  return store.accept(state,next=>{if(typeof document!=='undefined')document.documentElement.lang=next.language;});
}
export async function startLocalization():Promise<UnlistenFn> {
  const [{invoke},{listen}]=await Promise.all([import('@tauri-apps/api/core'),import('@tauri-apps/api/event')]);
  const unlisten = await listen<LocaleState>('core-locale-changed', event => acceptLocale(event.payload));
  try { acceptLocale(await invoke<LocaleState>('get_locale')); }
  catch(error) { unlisten(); throw error; }
  return unlisten;
}
