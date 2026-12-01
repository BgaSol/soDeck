import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {createRequire} from 'node:module';
import {build} from 'vite';

const repository = fileURLToPath(new URL('../../', import.meta.url));
const require = createRequire(import.meta.url);

export async function buildLogRange(directory) {
  const output = path.resolve(directory, 'ui');
  await build({root:repository,configFile:false,logLevel:'warn',build:{
    outDir:output,emptyOutDir:false,sourcemap:false,
    lib:{entry:fileURLToPath(new URL('ui/logs-range.js',import.meta.url)),formats:['es'],fileName:()=>'logs-range.js'}
  }});
  const licenses = path.join(output, 'licenses');
  fs.mkdirSync(licenses, {recursive:true});
  fs.copyFileSync(path.join(path.dirname(require.resolve('date-fns/package.json')), 'LICENSE.md'), path.join(licenses, 'date-fns.LICENSE.md'));
}
