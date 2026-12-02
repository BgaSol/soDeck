import chineseMessages from 'sodeck-monaco-nls';
import {language} from './localization.js';

// Monaco reads this table at each localize call; model and undo history stay in place.
export function updateMonacoLanguage() {
  globalThis._VSCODE_NLS_LANGUAGE=language()==='zh-CN'?'zh-cn':'en';
  globalThis._VSCODE_NLS_MESSAGES=language()==='zh-CN'?chineseMessages:undefined;
}
updateMonacoLanguage();
