/* Only explicitly registered labels change; business values stay untouched. */
(() => {
 const translate=sodeck.createTranslator(sodeckTranslations),bindings=new Map();
 globalThis.pluginT=(key,args={},fallback='')=>translate(key,args,fallback);
 const apply=binding=>{const value=translate(binding.key,binding.args);if(binding.property.startsWith('@'))binding.node.setAttribute(binding.property.slice(1),value);else binding.node[binding.property]=value;};
 globalThis.pluginBind=(node,key,property='textContent',args={})=>{const values=bindings.get(node)||new Map(),binding={node,key,property,args};values.set(property,binding);bindings.set(node,values);apply(binding);return node;};
 const update=()=>{for(const [node,values]of bindings){if(!node.isConnected){bindings.delete(node);continue;}for(const binding of values.values())apply(binding);}};
 addEventListener('sodeck:localeChanged',update);addEventListener('sodeck:mount',update);
})();
