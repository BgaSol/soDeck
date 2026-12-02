import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

export function readCatalogs(root) {
  return Object.fromEntries(['zh-CN','en'].map(language=>{
    const file=path.join(root,'locales',language+'.json');
    return [language,fs.existsSync(file)?JSON.parse(fs.readFileSync(file,'utf8')):{}];
  }));
}
export function packageLocalizationAssets(pluginRoot,directory,metadata={}) {
  const catalogs=readCatalogs(pluginRoot);
  const localizations={};
  for(const language of ['zh-CN','en']){
    localizations[language]=Object.fromEntries(Object.entries(catalogs[language]).filter(([key])=>/^(plugin\.(name|description)$|views\.|actions\.|settings\.|titles\.)/.test(key)));
    Object.assign(localizations[language],metadata.localizations?.[language]??{});
  }
  if(metadata.build?.fileEditor){
    const editor=readCatalogs(fileURLToPath(new URL('../packages/file-editor/',import.meta.url)));
    for(const language of ['zh-CN','en'])for(const [key,value]of Object.entries(editor[language]))if(key.startsWith('settings.editor.'))localizations[language][key]=value;
  }
  fs.mkdirSync(path.join(directory,'ui'),{recursive:true});
  fs.writeFileSync(path.join(directory,'ui/locales.js'),'globalThis.sodeckTranslations = '+JSON.stringify(catalogs)+';\n');
  return localizations;
}
