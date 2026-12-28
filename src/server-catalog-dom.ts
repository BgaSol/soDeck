import type {Catalog} from './server-api';
import type {ConnectionView} from './connections';
import type {ConnectionNode, ConnectionTree} from './connection-tree';
import {detailCard, detailRoute, rowDescription, sameRouteProgress, targetStatus} from './server-views';
import {updateDOM} from './dom-update';

/** Only the main window's catalog surface. Editors and connection prompts live outside it. */
export class CatalogDom {
  private active=true;
  private displayed:ReadonlyMap<string,ConnectionView>=new Map();
  private targets=new Map<string,{node:ConnectionNode;row:HTMLElement}>();
  private detail?:HTMLElement;
  private linesFrame?:number;
  private linesTree?:HTMLElement;
  private linesLayout?:string;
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

  render(html:string,motion:boolean,full:ConnectionTree|undefined,views:ReadonlyMap<string,ConnectionView>) {
    updateDOM(this.host,html,motion);
    this.linesLayout=undefined;
    this.targets.clear();
    if(full)for(const row of this.host.querySelectorAll<HTMLElement>('.connection-node:not(.path-node)')){
      const node=full.index.get(row.dataset.path!);
      if(node?.kind==='ssh'&&node.target)this.targets.set(node.recordId,{node,row});
    }
    this.detail=this.host.querySelector<HTMLElement>('.catalog-detail')??undefined;
    this.displayed=views;
    const tree=this.host.querySelector<HTMLElement>('.connection-tree')??undefined;
    if(this.linesTree!==tree){
      if(this.linesTree)this.linesObserver.unobserve(this.linesTree);
      this.linesTree=tree;
      if(tree)this.linesObserver.observe(tree);
    }
    this.observeRoute();
    this.scheduleLines();
  }

  // Compare with the last painted snapshot, including removals during a hidden interval.
  sync(catalog:Catalog,tree:ConnectionTree,selected:string,views:ReadonlyMap<string,ConnectionView>,error:string) {
    for(const [id,view] of views)if(!this.syncTarget(catalog,id,view))return false;
    for(const id of this.displayed.keys())if(!views.has(id)&&!this.syncTarget(catalog,id,undefined))return false;

    const node=tree.index.get(selected);
    if(node?.record?.protocol==='ssh'){
      const before=this.displayed.get(node.recordId),after=views.get(node.recordId);
      if(before!==after){
        const html=detailCard(node,tree,after,error);
        if(html!==detailCard(node,tree,before,error)){
          const card=this.detail?.querySelector<HTMLElement>('.connection-card,.catalog-object-actions');
          if(!card||!this.host.contains(card))return false;
          this.updateCard(card,html);
        }
        if(node.target&&!sameRouteProgress(before,after)){
          const route=this.detail?.querySelector<HTMLElement>('.detail-route');
          if(!route||!this.host.contains(route))return false;
          updateDOM(route,detailRoute(catalog,node.record,true,after),false);
          this.observeRoute();
        }
      }
    }
    this.displayed=views;
    return true;
  }

  private syncTarget(catalog:Catalog,id:string,view:ConnectionView|undefined) {
    const entry=this.targets.get(id);
    if(!entry)return true; // Filtered, collapsed or no longer in this catalog.
    const before=this.displayed.get(id);
    const status=targetStatus(view),good=view?.state==='connected';
    if(status===targetStatus(before)&&good===(before?.state==='connected'))return true;
    const {row,node}=entry;
    if(!this.host.contains(row)||row.dataset.path!==node.key||row.dataset.id!==id||row.classList.contains('path-node'))return false;
    const label=row.querySelector<HTMLElement>('.node-state');
    if(!label)return false;
    if(label.textContent!==status)label.textContent=status;
    label.classList.toggle('good',good);
    const {title}=rowDescription(node,catalog,status);
    if(row.title!==title)row.title=title;
    return true;
  }

  private updateCard(card:HTMLElement,html:string) {
    const focused=document.activeElement;
    const index=focused&&card.contains(focused)?Array.from(card.querySelectorAll('button')).indexOf(focused as HTMLButtonElement):-1;
    updateDOM(card,html,false);
    if(index<0||!focused||focused.isConnected&&!focused.matches(':disabled'))return;
    if(document.activeElement!==document.body&&document.activeElement!==focused)return;
    const buttons=[...card.querySelectorAll('button')];
    const next=buttons.slice(index).find(button=>!button.disabled)??buttons.find(button=>!button.disabled);
    next?.focus({preventScroll:true});
  }

  private observeRoute() {
    const route=this.detail?.querySelector('.route-preview')??undefined;
    if(this.route!==route){
      if(this.route)this.routeObserver.unobserve(this.route);
      this.route=route;
      if(route)this.routeObserver.observe(route);
    }
  }

  dispose() {
    this.setVisible(false);
    this.linesObserver.disconnect();
    this.targets.clear();
    this.displayed=new Map();
    this.detail=undefined;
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
    // Full renders invalidate the SVG. A resume or resize can leave the layout unchanged.
    const originBox=origin.querySelector('.tree-origin-symbol')!.getBoundingClientRect();
    const indent=getComputedStyle(tree).getPropertyValue('--sd-connection-indent');
    const layout=[bounds.width,bounds.height,originBox.width,originBox.left-bounds.left,originBox.bottom-bounds.top,indent].join(' ');
    if(this.linesLayout===layout)return;
    const rows=[...tree.querySelectorAll<HTMLElement>('.connection-node')];
    const index=new Map(rows.map(row=>[row.dataset.path,row]));
    svg.setAttribute('viewBox',` 0 0 ${bounds.width} ${bounds.height}`.trim());
    const lines=rows.map(row=>{
      const parent=index.get(row.dataset.parent),anchor=parent?.querySelector('.node-card')!.getBoundingClientRect()??originBox;
      const box=row.querySelector('.node-card')!.getBoundingClientRect();
      const inset=parent?Math.min(originBox.width/2,box.left-anchor.left-4):originBox.width/2;
      const x=Math.round(anchor.left-bounds.left+inset)+.5,py=Math.round(anchor.bottom-bounds.top)+.5,y=Math.round(box.top-bounds.top+box.height/2)+.5;
      return {d:`M ${x} ${py} V ${y-4} Q ${x} ${y} ${x+4} ${y} H ${box.left-bounds.left}`,selected:row.classList.contains('on-route')};
    });
    svg.innerHTML=lines.map(line=>`<path d="${line.d}"/>`).join('')+lines.filter(line=>line.selected).map(line=>`<path class="on-route" d="${line.d}"/>`).join('');
    this.linesLayout=layout;
  }
}
