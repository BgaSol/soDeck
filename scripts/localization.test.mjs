import assert from 'node:assert/strict';
import {test} from 'node:test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import vm from 'node:vm';
import {createTranslator,createLocaleStore,localizeDeclaration} from '../packages/localization/index.js';
import {packageLocalizationAssets} from './plugin-localization-assets.mjs';
import {packageSdkAssets} from './plugin-sdk-assets.mjs';

test('translation is source-keyed, counts whole sentences, and interpolates once',()=>{
  const catalogs={'zh-CN':{count:'{count} 项',fallback:'源文案'},en:{count:{one:'{count} item',other:'{count} items'},name:'Hello {name}'}};
  const t=createTranslator(catalogs,'en');
  for(const count of [0,1,2])assert.equal(t('count',{count}),`${count} item${count===1?'':'s'}`);
  assert.equal(t('name',{name:'<script>{count}'}),'Hello <script>{count}');
  assert.equal(t('fallback'),'源文案');assert.equal(t('missing',{},'Readable'),'Readable');
});
test('locale updates preserve monotonic order and do not re-notify equal revisions',()=>{
  const store=createLocaleStore(),updates=[];store.subscribe(state=>updates.push(state));
  assert(store.accept({preference:'system',language:'en',revision:'3'}));
  assert(!store.accept({preference:'zh-CN',language:'zh-CN',revision:'2'}));
  assert(!store.accept({preference:'system',language:'en',revision:'3'}));
  assert.equal(updates.length,1);assert.equal(store.get().language,'en');
});
test('locale effects run before display subscribers',()=>{
  const store=createLocaleStore();let documentLanguage='';store.subscribe(state=>assert.equal(documentLanguage,state.language));
  store.accept({preference:'en',language:'en',revision:'1'},state=>{documentLanguage=state.language;});
});
test('declaration projection leaves source constraints and identities intact',()=>{
  const source={title:'终端',groups:[{id:'text',title:'文字',fields:[{key:'size',title:'字号',default:14,options:[{value:14,title:'小'}]}]}]};
  const catalogs={en:{'settings.appearance.title':'Terminal','settings.appearance.fields.size.title':'Font size','settings.appearance.fields.size.options.0.title':'Small'}};
  const result=localizeDeclaration(source,catalogs,'en','appearance');
  assert.equal(source.title,'终端');assert.equal(result.title,'Terminal');assert.equal(result.groups[0].fields[0].default,14);assert.equal(result.groups[0].fields[0].options[0].value,14);
});
test('standalone plugin package owns dictionaries and SDK runtime',()=>{
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-localization-'));
  try{
    fs.mkdirSync(path.join(root,'locales'));for(const language of ['zh-CN','en'])fs.writeFileSync(path.join(root,'locales',language+'.json'),JSON.stringify({'plugin.name':'Test','ui.run':'Run'}));
    const output=path.join(root,'package'),metadata=packageLocalizationAssets(root,output);packageSdkAssets(output);
    assert.equal(metadata.en['plugin.name'],'Test');assert(!Object.hasOwn(metadata.en,'ui.run'));
    const context={globalThis:{}};vm.runInNewContext(fs.readFileSync(path.join(output,'ui/locales.js'),'utf8'),context);assert.equal(context.globalThis.sodeckTranslations.en['ui.run'],'Run');
    assert.match(fs.readFileSync(path.join(output,'ui/sdk/index.js'),'utf8'),/createLocaleStore/);
  }finally{fs.rmSync(root,{recursive:true,force:true});}
});

for(const root of ['src','crates/plugin-client','src-tauri/src/updates','src-tauri/src/servers','src-tauri/src/plugins','src-tauri/src/login_startup','src-tauri/src/connections','src-tauri/src/terminal','src-tauri/src/remote_files','packages/file-editor',...['terminal','files','network-proxy','system-status','docker','mcp'].map(name=>'plugins/'+name)])test(`${root}: actual Chinese/English catalogs have matching keys and named parameters`,()=>{
  const read=language=>JSON.parse(fs.readFileSync(path.join(root,'locales',language+'.json'),'utf8'));
  const zh=read('zh-CN'),en=read('en');
  assert(Object.keys(zh).length>0,'Catalog is not empty');assert.deepEqual(Object.keys(zh).sort(),Object.keys(en).sort(),'Both languages cover the same semantic keys');
  const placeholders=text=>[...new Set([...text.matchAll(/\{([A-Za-z][A-Za-z0-9_]*)\}/g)].map(match=>match[1]))].sort();
  const messages=(entry,key)=>{
    if(typeof entry==='string'){assert(entry.trim(),`${key}: readable nonempty text`);return [entry];}
    assert(entry&&typeof entry==='object'&&!Array.isArray(entry),`${key}: string or one/other object`);
    assert.deepEqual(Object.keys(entry).sort(),['one','other'],`${key}: complete English count forms`);
    for(const text of Object.values(entry))assert(typeof text==='string'&&text.trim(),`${key}: readable count form`);
    return Object.values(entry);
  };
  for(const key of Object.keys(zh)){
    assert(key.trim(), 'Semantic keys are nonempty');const source=messages(zh[key],key),target=messages(en[key],key);
    const expected=[...new Set(source.flatMap(placeholders))].sort();
    for(const message of target)assert.deepEqual(placeholders(message),expected,`${key}: translated branches keep named parameters`);
  }
});
