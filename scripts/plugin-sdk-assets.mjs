import fs from 'node:fs';
import path from 'node:path';

export function packageSdkAssets(directory) {
  const target = path.join(directory, 'ui/sdk');
  fs.mkdirSync(target, {recursive: true});
  fs.copyFileSync(new URL('../packages/plugin-sdk/index.d.ts',import.meta.url),path.join(target,'index.d.ts'));
  for (const file of ['index.js', 'state.js', 'clipboard.js']) {
    const source=fs.readFileSync(new URL('../packages/plugin-sdk/src/'+file,import.meta.url),'utf8');
    const runtime=file==='index.js'?fs.readFileSync(new URL('../packages/localization/runtime.js',import.meta.url),'utf8')+'\n':'';
    fs.writeFileSync(path.join(target,file),runtime+source);
  }
}
