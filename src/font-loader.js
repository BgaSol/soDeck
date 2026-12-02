// Used by core previews and plugin-owned terminal/editor UIs. Assets stay in plugin packages.
const copy={'zh-CN':{preset:'预置字体不存在',timeout:'字体加载超过 2.5 秒',local:'找不到本机字体“{family}”',load:'无法加载 {name}：{error}'},en:{preset:'Font preset does not exist',timeout:'Font loading exceeded 2.5 seconds',local:'Local font “{family}” was not found',load:'Unable to load {name}: {error}'}};
const text=(key,args={})=>copy[typeof document!=='undefined'&&document.documentElement.lang.startsWith('zh')?'zh-CN':'en'][key].replace(/\{(\w+)\}/g,(token,name)=>Object.hasOwn(args,name)?String(args[name]):token);
const cache = new Map();
let sequence = 0;
const quote = text => JSON.stringify(String(text));
export async function loadFont(value, presets, resolve) {
  const preset = value?.source === 'preset' ? presets.find(p => p.id === value.id) : undefined;
  if (value?.source !== 'local' && !preset) throw new Error(text('preset'));
  const sources = value.source === 'local'
    ? [`local(${quote(value.family)})`, `local(${quote(value.family)})`]
    : [preset.regular, preset.bold].map(path => `url(${quote(resolve(path))}) format("woff2")`);
  const key = JSON.stringify(sources);
  if (cache.has(key)) return cache.get(key);
  const promise = (async () => {
    const family = 'SoDeckFont' + ++sequence;
    const faces = [400, 700].map((weight, i) => new FontFace(family, sources[i], { weight: String(weight), style: 'normal' }));
    let timer;
    try {
      await Promise.race([Promise.all(faces.map(face => face.load())), new Promise((_, reject) => { timer = setTimeout(() => reject(new Error(text('timeout'))), 2500); })]);
      faces.forEach(face => document.fonts.add(face));
      return `"${family}", monospace`;
    } catch (error) { cache.delete(key); throw new Error(value.source === 'local' ? text('local',{family:value.family}) : text('load',{name:preset.title,error:error.message})); }
    finally { clearTimeout(timer); }
  })();
  cache.set(key, promise);
  return promise;
}
