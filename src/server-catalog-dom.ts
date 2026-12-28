import {updateDOM} from './dom-update';

/** Only the main window's catalog surface. Editors and connection prompts live outside it. */
export class CatalogDom {
  private active=true;
  private linesFrame?:number;
  private linesTree?:HTMLElement;
  private linesObserver = new ResizeObserver(()=>this.scheduleLines());
  private route?:Element;
  private routeObserver = new IntersectionObserver(entries=>{
    if(!this.active)return;
    for(const entry of entries)if(entry.target===this.route)this.host.classList.toggle('route-motion-paused',!entry.isIntersecting);
  });

  constructor(private host:HTMLElement,signal:AbortSignal) {
    this.linesObserver.observe(host);
    this.syncMotion();
    document.addEventListener('visibilitychange',()=>this.syncMotion(),{signal});
  }
  get visible(){return this.active;}
  private syncMotion(){this.host.classList.toggle('route-background',!this.active||document.hidden);}

  setVisible(visible:boolean) {
    this.active=visible;
    this.syncMotion();
    if(visible){
      if(this.route)this.routeObserver.observe(this.route);
      this.scheduleLines();
    }else{
      this.routeObserver.disconnect();
      if(this.linesFrame!==undefined)cancelAnimationFrame(this.linesFrame);
      this.linesFrame=undefined;
    }
  }

  render(html:string,motion:boolean) {
    updateDOM(this.host,html,motion);
    const tree=this.host.querySelector<HTMLElement>('.connection-tree')??undefined;
    if(this.linesTree!==tree){
      if(this.linesTree)this.linesObserver.unobserve(this.linesTree);
      this.linesTree=tree;
      if(tree)this.linesObserver.observe(tree);
    }
    const route=this.host.querySelector('.catalog-detail .route-preview')??undefined;
    if(this.route!==route){
      if(this.route)this.routeObserver.unobserve(this.route);
      this.route=route;
      if(route)this.routeObserver.observe(route);
    }
    this.scheduleLines();
  }

  dispose() {
    this.setVisible(false);
    this.linesObserver.disconnect();
    this.linesTree=undefined;
    this.route=undefined;
  }

  private scheduleLines() {
    if(!this.active||this.linesFrame!==undefined)return;
    this.linesFrame=requestAnimationFrame(()=>{
      this.linesFrame=undefined;
      if(this.active)this.drawLines();
    });
  }
  private drawLines() {
    const tree=this.host.querySelector<HTMLElement>('.connection-tree'),svg=tree?.querySelector<SVGElement>('.tree-lines'),origin=tree?.querySelector<HTMLElement>('.tree-origin');
    if(!tree||!svg||!origin)return;
    const bounds=tree.getBoundingClientRect();
    if(!bounds.width||!bounds.height)return;
    const rows=[...tree.querySelectorAll<HTMLElement>('.connection-node')];
    const index=new Map(rows.map(row=>[row.dataset.path,row]));
    const originBox=origin.querySelector('.tree-origin-symbol')!.getBoundingClientRect();
    svg.setAttribute('viewBox',` 0 0 ${bounds.width} ${bounds.height}`.trim());
    const lines=rows.map(row=>{
      const parent=index.get(row.dataset.parent),anchor=parent?.querySelector('.node-card')!.getBoundingClientRect()??originBox;
      const box=row.querySelector('.node-card')!.getBoundingClientRect();
      const inset=parent?Math.min(originBox.width/2,box.left-anchor.left-4):originBox.width/2;
      const x=Math.round(anchor.left-bounds.left+inset)+.5,py=Math.round(anchor.bottom-bounds.top)+.5,y=Math.round(box.top-bounds.top+box.height/2)+.5;
      return {d:`M ${x} ${py} V ${y-4} Q ${x} ${y} ${x+4} ${y} H ${box.left-bounds.left}`,selected:row.classList.contains('on-route')};
    });
    svg.innerHTML=lines.map(line=>`<path d="${line.d}"/>`).join('')+lines.filter(line=>line.selected).map(line=>`<path class="on-route" d="${line.d}"/>`).join('');
  }
}
