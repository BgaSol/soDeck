const containerCollections = ['ports', 'mounts', 'networks'];
const sameResource = (a, b) => a?.kind === b?.kind && a?.id === b?.id;

// One observation and one cached page per collection, owned by this mounted object.
export class ResourceDetailsData {
  constructor(request, changed) {
    this.request = request;
    this.changed = changed;
    this.epoch = 0;
    this.pages = new Map();
    this.errors = new Map();
  }

  mount(node, snapshot, navigation = {}) {
    this.dispose();
    this.node = node;
    this.snapshot = snapshot;
    this.observation = null;
    this.error = '';
    this.tab = ['overview', ...containerCollections].includes(navigation.tab) ? navigation.tab : 'overview';
    this.offsets = { ...navigation.offsets };
    this.previousOffsets = Object.fromEntries(Object.entries(navigation.previousOffsets || {}).map(([name, offsets]) => [name, [...offsets]]));
    this.pages.clear();
    this.errors.clear();
  }

  update(node, snapshot) { this.node = node; this.snapshot = snapshot; }
  enabled(value) {
    if (this.active && !value) {
      this.epoch++;
      this.wanted=false;
      if(this.running)this.readKey=null;
      this.running=null;
    }
    this.active=value;
  }
  offset(name) { return this.offsets[name] || 0; }
  previous(name) { return this.previousOffsets[name]?.at(-1) ?? (this.offset(name) ? 0 : null); }
  page(name) {
    const page = this.pages.get(name);
    return page && page.offset === this.offset(name) ? page : null;
  }
  pageCurrent(name) {
    const page=this.page(name),marker=this.snapshot?.detail;
    return !!page && page.observationRevision===this.observation?.observationRevision
      && (!marker || marker.revision===page.observationRevision) && !this.errors.has(name);
  }
  sync() {
    if(!this.active || !this.node || this.snapshot?.detail?.gone)return Promise.resolve();
    const marker=this.snapshot?.detail;
    if(marker&&!sameResource(marker.resource,this.node.resource))return Promise.resolve();
    const key=JSON.stringify(marker?[marker.resource,marker.revision]:[this.node.revision,this.snapshot?.stats]);
    const retry=marker?.phase==='ready' && marker.generation!==this.lastGeneration && (this.error||this.errors.size);
    if(key===this.readKey && !retry)return Promise.resolve();
    this.readKey=key;this.lastGeneration=marker?.generation;
    return this.refresh();
  }
  navigation() {
    return this.node?.resource.kind === 'container' ? { tab: this.tab, offsets: { ...this.offsets }, previousOffsets: structuredClone(this.previousOffsets) } : {};
  }
  select(tab) {
    if (!['overview', ...containerCollections].includes(tab) || tab === this.tab) return false;
    this.tab = tab;
    return true;
  }
  navigate(name, direction) {
    const page = this.pageCurrent(name) && this.page(name);
    if (!page) return false;
    const history = this.previousOffsets[name] ||= [];
    if (direction === 'next') {
      if (!Number.isSafeInteger(page.nextOffset) || page.nextOffset <= this.offset(name) || page.nextOffset >= page.total) return false;
      history.push(this.offset(name));
      this.offsets[name] = page.nextOffset;
    } else {
      if (!this.offset(name)) return false;
      this.offsets[name] = history.pop() ?? 0;
    }
    this.errors.delete(name);
    return true;
  }
  collections(observation=this.observation) {
    if (this.node.resource.kind === 'container') return containerCollections.includes(this.tab) ? [this.tab] : [];
    return [...Object.keys(observation?.info?.counts || {}), 'references'];
  }
  valid(epoch, scope, resource) {
    return this.active && epoch === this.epoch && scope === this.snapshot?.scopeEpoch && sameResource(resource, this.node?.resource);
  }
  refresh() {
    if (!this.active || !this.node) return Promise.resolve();
    this.wanted = true;
    if (this.running) return this.running;
    const epoch = this.epoch;
    const run = this.read(epoch).finally(() => { if (this.running === run) this.running = null; });
    this.running = run;
    return run;
  }
  async read(epoch) {
    while (this.wanted && this.active && epoch === this.epoch) {
      this.wanted = false;
      const resource = { ...this.node.resource }, scope = this.snapshot.scopeEpoch,tab=this.tab;
      try {
        const observation = await this.request({ action: 'browser.object', resource, scopeEpoch: scope });
        if (!this.valid(epoch, scope, resource) || !observation || observation.scopeEpoch !== scope || !sameResource(observation.resource, resource)) continue;
        const revision = observation.observationRevision;
        const expected=this.snapshot?.detail?.revision;
        if(expected&&revision&&BigInt(revision)<BigInt(expected)){this.readKey=null;continue;}
        if (this.observation?.observationRevision != null && revision != null && BigInt(revision) < BigInt(this.observation.observationRevision)) continue;
        if (!observation.info || !revision) {
          if(!this.observation){this.observation=observation;this.changed();}
          continue;
        }
        const pages=new Map(this.pages),offsets={...this.offsets},previousOffsets=structuredClone(this.previousOffsets);
        let failed=false;
        for (const name of this.collections(observation)) {
          if (!this.valid(epoch, scope, resource)) break;
          if (resource.kind === 'container' && name !== this.tab) break;
          const count=name==='references'?observation.relation?.count:observation.info.counts?.[name];
          const offset=Number.isSafeInteger(count)?Math.min(this.offset(name),Math.max(0,count-1)):this.offset(name);
          offsets[name]=offset;
          if(offset!==this.offset(name))previousOffsets[name]=(previousOffsets[name]||[]).filter(value=>value<offset);
          const cached=pages.get(name);
          if (cached?.observationRevision===revision && cached.offset===offset && !this.errors.has(name)) continue;
          try {
            const page = await this.request({ action: 'browser.collection', resource, scopeEpoch: scope, observationRevision: revision, collection: name, offset });
            if (!this.valid(epoch, scope, resource) || !page || page.scopeEpoch !== scope || !sameResource(page.resource, resource) || page.observationRevision !== revision || page.offset !== offset) { if(page?.stale)this.readKey=null;failed=true;continue; }
            pages.set(name, {...page,observation});
            this.errors.delete(name);
          } catch (error) {
            failed=true;
            if (this.valid(epoch, scope, resource)) this.errors.set(name, error.message || String(error));
          }
        }
        if(!this.valid(epoch,scope,resource)||tab!==this.tab)continue;
        if(!failed || !this.observation?.info){
          this.observation=observation;this.pages=pages;this.offsets=offsets;this.previousOffsets=previousOffsets;this.error='';
        }
        this.changed();
      } catch (error) {
        if (this.valid(epoch, scope, resource)) { this.error = error.message || String(error); this.changed(); }
      }
    }
  }
  dispose() { this.epoch++; this.active = false; this.wanted = false; this.running = null; this.node = null; this.readKey=null;this.lastGeneration=null;this.pages.clear(); this.errors.clear(); }
}
