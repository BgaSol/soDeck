import type {WeatherSnapshot} from './core';

/** One shell's decoration. Detection and freshness belong to the application core. */
export class WeatherAmbience {
  private layer: HTMLDivElement;
  private motion=matchMedia('(prefers-reduced-motion: reduce)');
  private view?:WeatherSnapshot;
  private visible=false;
  private disposed=false;
  private key='';
  private expiry?:ReturnType<typeof setTimeout>;
  constructor(root:HTMLElement) {
    this.layer=document.createElement('div');this.layer.className='weather-ambience';
    this.layer.setAttribute('aria-hidden','true');this.layer.hidden=true;root.append(this.layer);
    document.addEventListener('visibilitychange',this.update);this.motion.addEventListener('change',this.update);
  }
  configure(view:WeatherSnapshot|undefined,visible:boolean) {
    if(view && (!this.view || view.revision>=this.view.revision))this.view=view;
    this.visible=visible;this.update();
  }
  private update=()=>{
    const v=this.view,weather=v?.visual;
    const active=!this.disposed&&this.visible&&!document.hidden&&!!v?.enabled&&!!weather&&!!v.expiresAt&&v.expiresAt>Date.now();
    this.layer.hidden=!active;
    if(!active){this.layer.replaceChildren();this.key='';clearTimeout(this.expiry);this.expiry=undefined;return;}
    this.layer.dataset.kind=weather!.kind;this.layer.dataset.day=String(weather!.isDay);
    this.layer.classList.toggle('is-still',this.motion.matches);
    this.layer.style.setProperty('--weather-wind',`${Math.max(-1,Math.min(1,weather!.wind))*12+5}px`);
    const key=[weather!.kind,weather!.intensity,weather!.mixed,this.motion.matches].join(':');
    if(key!==this.key){this.key=key;this.populate(weather!,this.motion.matches);}
    const expiry=String(v!.expiresAt);
    if(this.layer.dataset.expiry!==expiry||!this.expiry){
      clearTimeout(this.expiry);this.layer.dataset.expiry=expiry;
      this.expiry=setTimeout(()=>{this.expiry=undefined;this.update();},Math.max(0,v!.expiresAt!-Date.now()));
    }
  };
  private populate(weather:NonNullable<WeatherSnapshot['visual']>,still:boolean) {
    const fragment=document.createDocumentFragment();
    const decoration=(className:string)=>{const node=document.createElement('span');node.className=className;fragment.append(node);return node;};
    if(['clear','cloudy'].includes(weather.kind)){decoration('weather-light');decoration('weather-orb');}
    if(['cloudy','overcast'].includes(weather.kind)){decoration('weather-cloud');decoration('weather-cloud second');}
    if(weather.kind==='fog')decoration('weather-fog');
    const snow=weather.kind==='snow',rain=['rain','storm'].includes(weather.kind);
    if(snow)decoration('weather-snow-edge');
    if(rain)decoration('weather-rain-shade');
    if(!still&&(rain||snow)){
      const strength=Math.max(1,Math.min(3,weather.intensity));
      const count=(snow?[12,22,32]:[16,30,48])[strength-1];
      for(let i=0;i<count;i++){
        const flake=weather.mixed?(snow?i%3!==0:i%3===0):snow;
        const node=decoration(`weather-particle ${flake?'weather-flake':'weather-drop'}`);
        const seed=(salt:number)=>{const value=Math.sin(i*127.1+salt*311.7)*43758.5453;return value-Math.floor(value);};
        const depth=seed(1),duration=flake?10+depth*8:1+depth*.8;
        node.style.setProperty('--x',`${seed(3)*100}%`);node.style.setProperty('--size',`${flake?1.2+depth*1.5:.45+depth*.45}px`);
        node.style.setProperty('--length',`${3+depth*4}px`);node.style.setProperty('--duration',`${duration}s`);
        node.style.setProperty('--delay',`${-seed(2)*duration}s`);node.style.setProperty('--alpha',String(flake?.28+depth*.35:.12+depth*.23));
      }
      if(rain)for(let i=0;i<3;i++){const node=decoration('weather-splash');node.style.setProperty('--x',`${20+i*29}%`);node.style.setProperty('--delay',`${-i*.83}s`);}
    }
    this.layer.replaceChildren(fragment);
  }
  dispose(){this.disposed=true;clearTimeout(this.expiry);document.removeEventListener('visibilitychange',this.update);this.motion.removeEventListener('change',this.update);this.layer.remove();}
}
