const translate=globalThis.sodeck?.createTranslator?.(globalThis.sodeckTranslations||{})||((_key,args,fallback)=>String(fallback).replace(/\{([A-Za-z][A-Za-z0-9_]*)\}/g,(token,name)=>Object.hasOwn(args,name)?String(args[name]):token));
export const t=(key,args={},fallback='')=>translate(key,args,fallback);
export const htmlT=(key,args={},fallback='')=>t(key,args,fallback).replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
export const language=()=>globalThis.sodeck?.locale?.language||'zh-CN';
export const number=value=>new Intl.NumberFormat(language(),{maximumFractionDigits:1}).format(value);
export const time=value=>new Date(value).toLocaleString(language(),{hour12:false});
export function localizeStatic(){
 for(const node of document.querySelectorAll('[data-i18n]'))node.textContent=t(node.dataset.i18n,{},node.textContent);
 for(const attribute of ['title','aria-label','placeholder'])for(const node of document.querySelectorAll('[data-i18n-'+attribute+']'))node.setAttribute(attribute,t(node.getAttribute('data-i18n-'+attribute),{},node.getAttribute(attribute)));
}
if(typeof document!=='undefined'){localizeStatic();addEventListener('sodeck:mount',localizeStatic);addEventListener('sodeck:localeChanged',localizeStatic);
}
