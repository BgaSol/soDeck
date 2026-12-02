import {createTranslator} from '../../localization/index.js';
import chinese from '../locales/zh-CN.json' with {type:'json'};
import english from '../locales/en.json' with {type:'json'};

export const language = () => globalThis.sodeck?.locale?.language ?? (typeof document !== 'undefined' && document.documentElement.lang === 'en' ? 'en' : 'zh-CN');
const translate = createTranslator({'zh-CN':chinese,en:english},language);
export const t = (key,args={}) => translate(key,args,'Text unavailable');
