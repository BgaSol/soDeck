/* Navigation belongs to the file plugin; only directory pages cross the data bridge. */
(() => {
 const t=(key,args={},fallback='')=>globalThis.pluginT?.(key,args,fallback)??fallback.replace(/\{([A-Za-z][A-Za-z0-9_]*)\}/g,(token,name)=>Object.hasOwn(args,name)?String(args[name]):token);
  const join = (parent, name) => parent.replace(/\/$/, '') + '/' + name;
  const parentOf = path => path.replace(/\/$/, '').slice(0, path.replace(/\/$/, '').lastIndexOf('/')) || '/';
  const bytes = value => {
    if (value == null) return '';
    const n = Number(value);
    for (const [unit, scale] of [['GiB', 1073741824], ['MiB', 1048576], ['KiB', 1024]]) if (n >= scale) return (n / scale).toFixed(1) + ' ' + unit;
    return n + ' B';
  };
  const shapes = {
    folder: '<path d="M3 6h6l2 2h10v11H3z"/>',
    file: '<path d="M6 3h8l4 4v14H6zM14 3v5h4M9 12h6M9 16h6"/>',
    link: '<path d="M10 14l4-4M8 16l-1 1a4 4 0 0 1-6-6l4-4a4 4 0 0 1 6 0M16 8l1-1a4 4 0 0 1 6 6l-4 4a4 4 0 0 1-6 0"/>',
    chevron: '<path d="m9 5 7 7-7 7"/>',
    upload: '<path d="M12 3v12m-5-7 5-5 5 5M4 16v5h16v-5"/>',
    up: '<path d="m6 10 6-6 6 6M12 4v16"/>',
    home: '<path d="m3 10 9-7 9 7M5 9v12h14V9M9 21v-8h6v8"/>',
    refresh: '<path d="M20 7v5h-5M4 17v-5h5M6 6a8 8 0 0 1 14 6M4 12a8 8 0 0 0 14 6"/>',
    collapse: '<path d="M4 5h16M4 19h16m5-10 3 3 3-3m-6 6 3-3 3 3"/>',
    download: '<path d="M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5"/>',
    copy: '<path d="M8 8h13v13H8zM16 8V3H3v13h5"/>',
    cut: '<circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="m8 8 12 12M8 16 20 4"/>',
    paste: '<path d="M8 5H5v16h14V5h-3M8 3h8v5H8z"/>',
    rename: '<path d="m4 16 12-12 4 4L8 20H4z"/>',
    delete: '<path d="M4 6h16M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7"/>',
  };
  function icon(name) {
    const span = document.createElement('span');
    span.className = 'glyph ' + name;
    span.innerHTML = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${shapes[name] || shapes.file}</svg>`;
    return span;
  }
  window.FileTree = class FileTree {
    constructor(host, { data, event, request, openFile, download, message, state, transfers }) {
      Object.assign(this, { data, event, request, openFile, download, message, transfers });
      this.selection = new Set(); this.anchor = ''; this.dropPath = '';
      this.nodes = new Map(); this.expanded = new Set(); this.selected = ''; this.rootPath = '/';
      this.persistQueue = Promise.resolve(); this.pending = new Set(); this.counter = 0; this.restoring = true;
      this.saved = state; this.home = '';
      this.showHidden = true;
      this.navigationEpoch=0;this.mounts=new Map();this.disposed=false;
      host.className = 'file-browser';
      const pathbar = document.createElement('div'); pathbar.className = 'pathbar sd-control';
      this.input = document.createElement('input'); this.input.setAttribute('aria-label', t("browser.path", {}, "远端路径")); this.input.placeholder = t("browser.pathPlaceholder", {}, "输入路径并回车定位"); this.input.disabled = true;
      this.input.addEventListener('keydown', e => { if (e.key === 'Enter') { e.preventDefault(); void this.run(() => this.locate(this.input.value)); } });
      pathbar.append(icon('folder'), this.input);
      const toolbar = document.createElement('div'); toolbar.className = 'tree-toolbar';
      this.caption = document.createElement('span'); this.caption.textContent = t("browser.title", {}, "服务器文件"); this.caption.title = t("browser.loadedHint", {}, "当前已展开并加载的条目数");
      toolbar.append(this.caption, this.tool('home', 'browser.home', () => this.locate(this.home)), this.tool('up', 'browser.parent', () => this.locate(this.selected === this.rootPath ? this.rootPath : parentOf(this.selected))), this.tool('refresh', 'browser.refreshSelected', () => this.refresh()), this.tool('collapse', 'browser.collapse', () => this.collapseAll()));
      this.toolbar=toolbar;
      if (transfers) {
        const upload = this.tool('upload', 'browser.upload', () => transfers.upload());
        toolbar.append(upload, this.tool('download', 'browser.download', () => transfers.download(this.selectedPaths())));
        upload.addEventListener('contextmenu', e => { e.preventDefault(); void this.run(() => transfers.upload(true)); });
      }
      const columns = document.createElement('div'); columns.className = 'tree-columns';
      const nameHeading=document.createElement('span'),sizeHeading=document.createElement('span');globalThis.pluginBind?.(nameHeading,'field.name');globalThis.pluginBind?.(sizeHeading,'browser.size');columns.append(nameHeading,sizeHeading);
      this.tree = document.createElement('div'); this.tree.className = 'file-tree'; this.tree.tabIndex = 0; this.tree.setAttribute('role', 'tree'); this.tree.setAttribute('aria-label', t("browser.title", {}, "服务器文件"));
      this.tree.addEventListener('keydown', e => this.key(e));
      this.tree.addEventListener('scroll', () => { if (!this.restoring) this.persist(); });
      this.tree.addEventListener('pointerdown',e=>this.pointerStart(e));
      this.tree.addEventListener('contextmenu',e=>{if(!e.target.closest('.tree-row')){e.preventDefault();this.showMenu(null,e.clientX,e.clientY);}});
      this.tree.addEventListener('click',e=>{if(Date.now()<(this.suppressClick||0)){e.preventDefault();e.stopImmediatePropagation();}},true);
      this.listeners = new AbortController();
      const {signal} = this.listeners;
      document.addEventListener('pointermove',e=>this.pointerMove(e),{signal});
      document.addEventListener('pointerup',e=>this.pointerEnd(e),{signal});
      document.addEventListener('pointercancel',()=>this.pointerEnd(null),{signal});
      addEventListener('blur',()=>this.pointerEnd(null),{signal});
      this.resize = new ResizeObserver(() => this.indent());
      this.resize.observe(this.tree);
      host.append(pathbar, toolbar, columns, this.tree);
      document.addEventListener('pointerdown', e => { if (!this.menu?.contains(e.target)) this.closeMenu(); },{signal});
      document.addEventListener('keydown', e => { if (e.key === 'Escape') {this.closeMenu(!!this.menu);this.pointerEnd(null);} },{signal});
      globalThis.pluginBind?.(this.input,'browser.path','@aria-label');globalThis.pluginBind?.(this.input,'browser.pathPlaceholder','placeholder');globalThis.pluginBind?.(this.caption,'browser.loadedHint','title');globalThis.pluginBind?.(this.tree,'browser.title','@aria-label');
      addEventListener('sodeck:localeChanged',()=>{for(const node of this.nodes.values())this.sort(node);this.render(false);this.localizeMenu?.();},{signal});
    }
    tool(name, label, fn) {
      const b = document.createElement('button'); b.className='sd-icon'; b.type = 'button'; globalThis.pluginBind?.(b,label,'title');globalThis.pluginBind?.(b,label,'@aria-label'); b.append(icon(name)); b.addEventListener('click', () => void this.run(fn)); return b;
    }
    async run(fn) { try { await fn(); } catch (error) { if(error.code!=='cancelled')this.message(error.message, true); } }
    cancelNavigation(manual=false){++this.navigationEpoch;if(manual)this.onManualNavigation?.();}
    navigation(){const navigation=this.navigationEpoch;return()=>{if(this.disposed||navigation!==this.navigationEpoch)throw Object.assign(new Error(t("navigation.cancelled", {}, "定位已取消")),{code:'cancelled'});};}
    node(path, attrs = { kind: 'directory' }, name = path.split('/').pop() || path) {
      let n = this.nodes.get(path);
      if (!n) { n = { path, name, attrs, children: [], pages: 0, loaded: false, more: false, cursor: null, error: '', loading: null, key: 'node-' + ++this.counter }; this.nodes.set(path, n); }
      else { n.attrs = attrs; n.name = name; }
      return n;
    }
    sort(n) {
      n.children.sort((a, b) => {
        const x = this.nodes.get(a), y = this.nodes.get(b);
        return Number(y.attrs.kind === 'directory') - Number(x.attrs.kind === 'directory') || new Intl.Collator(globalThis.sodeck?.locale?.language==='zh-CN'?'zh-CN':'en',{numeric:true}).compare(x.name,y.name);
      });
    }
    expand(path) {
      if (this.expanded.size >= 128 && !this.expanded.has(path)) throw new Error(t("browser.expandedLimit", {}, "已保留 128 个展开目录，请先收起部分目录"));
      this.expanded.add(path);
    }
    async start() {
      try {
        this.home = (await this.data('home')).path;
        const target = this.saved?.selected || this.home;
        const info = await this.data('stat', { path: this.saved?.root || (/^\/[A-Za-z]:\//.exec(target)?.[0] || '/') });
        this.rootPath = info.path.replace(/\/$/, '') || '/';
        this.node(this.rootPath, { kind: 'directory' }, this.rootPath);
        this.expanded.add(this.rootPath);
        this.render();
        await this.load(this.nodes.get(this.rootPath));
        if (this.saved) {
          for (const path of [...this.saved.expanded].sort((a, b) => a.length - b.length)) {
            // Restore navigation only. No recursive crawl of unopened directories.
            try {
              const n = await this.reveal(path, true), pages = this.saved.pages?.[path] || 1;
              while (n.more && !n.error && n.pages < pages) await this.load(n, true);
            } catch { /* Deleted branches do not prevent opening the browser. */ }
          }
        }
        await this.locate(target, false);
        if(this.saved?.selection){this.selection=new Set(this.saved.selection.filter(path=>this.nodes.has(path)));this.render();}
        if (this.saved) this.tree.scrollTop = this.saved.scroll || 0;
      } catch (error) {
        this.message(error.message, true);
        if (!this.nodes.size) { this.node(this.rootPath, { kind: 'directory' }, this.rootPath); this.expanded.add(this.rootPath); }
        const root = this.nodes.get(this.rootPath); root.error = error.message; this.render();
      } finally { this.input.disabled = false; this.restoring = false; this.persist(); }
    }
    retireBranch(path) {
      const pending = [path];
      while (pending.length) {
        const node = this.nodes.get(pending.pop());
        if (!node) continue;
        this.nodes.delete(node.path);
        this.expanded.delete(node.path);
        for (const child of node.children) pending.push(child);
        // A pending list owns its cursor until it completes. Its result is
        // discarded even if a new directory appears at the same path.
        if (node.cursor && !node.loading) void this.data('closeDirectory', {cursor:node.cursor}).catch(()=>{});
      }
    }
    load(n, next = false, motion = false, current) {
      if (n.loading) return n.loading;
      n.error = '';
      const valid=()=>!this.disposed && this.nodes.get(n.path)===n && (!current || current());
      const work = (async () => {
        let cursor = n.cursor;
        try {
          // A background refresh retains the already opened pages. Stage the
          // replacement so an interrupted read cannot discard rows or focus.
          const entries = [];
          let pages = 0, result;
          do {
            result = await this.data('list', {path:n.path,next:next || pages > 0,...(cursor ? {cursor} : {})});
            cursor = result.cursor;
            if (!valid()) {if(cursor)void this.data('closeDirectory',{cursor}).catch(()=>{});return;}
            entries.push(...result.entries);
            pages++;
          } while (current && result.more && pages < n.pages);
          const children = new Set(next ? n.children : []);
          for (const entry of entries) {
            const path = join(n.path, entry.name);
            if (this.nodes.get(path)?.attrs.kind === 'directory' && entry.attrs.kind !== 'directory') this.retireBranch(path);
            this.node(path, entry.attrs, entry.name);
            children.add(path);
          }
          for (const path of n.children) if (!children.has(path)) this.retireBranch(path);
          n.children = [...children];
          this.sort(n);
          n.loaded = true; n.pages = next ? n.pages + 1 : pages; n.more = result.more; n.cursor = cursor;
        } catch (error) {
          if (cursor) void this.data('closeDirectory',{cursor}).catch(()=>{});
          if (valid()) {n.error = error.message; n.cursor = null; if(!current)this.message(error.message, true);}
        }
        finally { n.loading = null; this.pending.delete(work); if(valid())this.render(motion); }
      })();
      n.loading = work; this.pending.add(work); if(!current)this.render(); return work;
    }
    async toggle(n) {
      const positions=SoDeckMotion.captureMotion(this.tree,'.tree-row');
      this.cancelNavigation(true);
      if (this.expanded.has(n.path)) {
        this.expanded.delete(n.path);
        if (this.selected.startsWith(n.path.replace(/\/$/, '') + '/')) this.select(n, false);
      }
      else {
        this.expand(n.path);
      }
      this.render(true,positions);
      if(this.expanded.has(n.path)&&!n.loaded&&!n.loading)await this.load(n,false,true);
      this.persist();
    }
    async reveal(path, expandTarget = false, check=()=>{}) {
      check();
      if (path !== this.rootPath && !path.startsWith(this.rootPath.replace(/\/$/, '') + '/')) throw new Error(t("browser.outsideRoot", {}, "路径不在当前根目录中"));
      const relative = path.slice(this.rootPath === '/' ? 1 : this.rootPath.length + 1);
      let current = this.nodes.get(this.rootPath);
      const parts = path === this.rootPath ? [] : relative.split('/').filter(Boolean);
      for (const part of parts) {
        check();
        this.expand(current.path);
        if (!current.loaded) await this.load(current);
        check();
        if (current.error) throw new Error(current.error);
        const child = join(current.path, part);
        // A located entry may live on a later page; stat it without reading all pages.
        if (!this.nodes.has(child)) { const info = await this.data('stat', { path: child });check();this.node(child, info.attrs, part); }
        if (!current.children.includes(child)) { current.children.push(child); this.sort(current); }
        current = this.nodes.get(child);
      }
      if (expandTarget && current.attrs.kind === 'directory') { this.expand(path); if (!current.loaded) await this.load(current); }
      check();
      if(current.error)throw new Error(current.error);
      return current;
    }
    async locate(target, focus = true) {
      this.cancelNavigation(!this.restoring);const check=this.navigation();
      const info=await this.data('stat',{path:target});check();
      await this.locateResolved(info,{check,focus});
    }
    async locateResolved(info,{check=this.navigation(),focus=false}={}) {
      check();const path=info.path.replace(/\/$/,'')||'/',volume=/^\/[A-Za-z]:/.exec(path)?.[0]||'/';
      if(volume!==this.rootPath){
        const prepared=[],opened=[];let committed=false;
        try{
          let next=volume;const paths=[volume];for(const part of path.slice(volume.length).split('/').filter(Boolean)){next=next.replace(/\/$/,'')+'/'+part;paths.push(next);}
          for(const target of paths){const item=target===path?info:await this.data('stat',{path:target});check();const page=item.attrs.kind==='directory'?await this.data('list',{path:target}):null;if(page?.cursor)opened.push(page.cursor);check();prepared.push({info:item,page});}
          for(const n of this.nodes.values())if(n.cursor){await this.data('closeDirectory',{cursor:n.cursor});check();n.cursor=null;}
          check();this.nodes.clear();this.expanded.clear();this.rootPath=volume;
          for(const {info:item,page}of prepared){const n=this.node(item.path.replace(/\/$/,'')||'/',item.attrs);if(page){n.loaded=true;n.pages=1;n.more=page.more;n.cursor=page.cursor;for(const entry of page.entries){const child=join(n.path,entry.name);this.node(child,entry.attrs,entry.name);n.children.push(child);}this.sort(n);}}
          committed=true;
        }finally{if(!committed)await Promise.all(opened.map(cursor=>this.data('closeDirectory',{cursor}).catch(()=>{})));}
      }
      check();this.navigationPath=path;
      const n=await this.reveal(path,info.attrs.kind==='directory',check);check();
      this.select(n,false,null,true);this.render();this.row(path)?.scrollIntoView({block:'nearest'});
      if(focus)this.tree.focus();this.persist();
    }
    select(n, scroll = true, modifiers = null, automatic=false) {
      if(!automatic&&!this.restoring)this.cancelNavigation(true);
      if (modifiers?.shiftKey && this.anchor && this.visible) {
        const from = this.visible.findIndex(v => v.path === this.anchor), to = this.visible.indexOf(n);
        if (!modifiers.ctrlKey && !modifiers.metaKey) this.selection.clear();
        for (const node of this.visible.slice(Math.min(from, to), Math.max(from, to) + 1)) this.selection.add(node.path);
      } else if (modifiers?.ctrlKey || modifiers?.metaKey) {
        if (this.selection.has(n.path)) this.selection.delete(n.path); else this.selection.add(n.path);
        this.anchor = n.path;
      } else { this.selection = new Set([n.path]); this.anchor = n.path; }
      this.selected = n.path; this.input.value = n.path; this.input.title = n.path;
      this.message(n.attrs.kind === 'directory' ? n.path : `${n.path} · ${bytes(n.attrs.size)}`);
      for (const row of this.tree.querySelectorAll('[role="treeitem"]')) row.setAttribute('aria-selected', String(this.selection.has(row.dataset.path)));
      this.tree.setAttribute('aria-activedescendant', n.key);
      if (scroll) this.row(n.path)?.scrollIntoView({ block: 'nearest' }); this.persist();
    }
    selectedPaths() { const visible=new Set((this.visible||[]).map(n=>n.path)); return [...this.selection].filter(path => this.nodes.has(path)&&visible.has(path)); }
    children(n) { return n.children.filter(path=>this.showHidden||!this.nodes.get(path)?.name.startsWith('.')||this.navigationPath===path||this.navigationPath?.startsWith(path+'/')); }
    preferences(values) {
      const key=JSON.stringify([values.showHidden!==false,values.density,values.fontSize]);
      if(this.preferenceKey===key)return;this.preferenceKey=key;
      this.showHidden=values.showHidden!==false;
      this.tree.style.setProperty('--file-row-height',values.density==='comfortable'?'28px':'24px');
      this.tree.style.setProperty('--file-name-size',(values.fontSize||12)+'px');
      this.suspendInteractions();this.render();
    }
    ambiguousTarget() {return new Set(this.selectedPaths().map(path=>this.nodes.get(path).attrs.kind==='directory'?path:parentOf(path))).size>1;}
    targetDirectory() {
      const node = this.nodes.get(this.selected) || this.nodes.get(this.rootPath);
      return node?.attrs.kind === 'directory' ? node.path : parentOf(node?.path || this.rootPath);
    }
    suspendInteractions() {
      this.closeMenu();
      this.pointerEnd(null);
    }
    clearDrop() {
      clearTimeout(this.dropTimer);this.dropTimer=null;
      clearInterval(this.dropScroll);this.dropScroll=null;this.dropPath='';
      this.tree.querySelectorAll('.drop-target').forEach(row => row.classList.remove('drop-target'));
      this.tree.classList.remove('drop-target');
    }
    markDrop(event) {
      if (this.disposed || !this.transfers?.active) {this.clearDrop();return null;}
      this.tree.querySelectorAll('.drop-target').forEach(row=>row.classList.remove('drop-target'));this.tree.classList.remove('drop-target');
      const hit = document.elementFromPoint(event.x, event.y), row = hit?.closest('.tree-row');
      const rect = this.tree.getBoundingClientRect();
      if (!hit || !this.tree.contains(hit) || (row && row.dataset.kind !== 'directory')) {this.clearDrop();return null;}
      const path = row?.dataset.path || this.targetDirectory();
      (row||this.tree).classList.add('drop-target');
      this.dropStep = event.y < rect.top + 25 ? -15 : event.y > rect.bottom - 25 ? 15 : 0;
      if (!this.dropStep) {
        clearInterval(this.dropScroll);this.dropScroll=null;
      } else if (!this.dropScroll) {
        this.dropScroll=setInterval(()=>{
          const top=this.tree.scrollTop;
          this.tree.scrollTop+=this.dropStep;
          if(this.tree.scrollTop===top){clearInterval(this.dropScroll);this.dropScroll=null;}
        },40);
      }
      const node = this.nodes.get(path);
      if(this.dropPath!==path){
        clearTimeout(this.dropTimer);
        if(node&&!this.expanded.has(path))this.dropTimer=setTimeout(()=>{
          this.dropTimer=null;
          if(this.dropPath===path&&this.nodes.get(path)===node&&!this.expanded.has(path))void this.run(()=>this.toggle(node));
        },650);
      }
      this.dropPath=path;return path;
    }
    nativeDrop(event) {
      if (event.dropType === 'leave') {this.clearDrop();return;}
      const path=this.markDrop(event);if(!path)return;
      this.message(t('browser.uploadTo',{path}, "上传到 {path}"));
      if (event.dropType === 'drop') void this.run(async () => {
        this.clearDrop();
        const input = await this.transfers.input('input.drop', { dropId: event.dropId });
        await this.transfers.upload(false, input, path);
      });
    }
    pointerStart(e) {
      const row=e.target.closest('.tree-row');
      if(this.disposed || !this.transfers?.active || e.button!==0 || !row || e.target.closest('button') || row.dataset.path===this.rootPath)return;
      this.drag={x:e.clientX,y:e.clientY,path:row.dataset.path,active:false};
    }
    pointerMove(e) {
      const drag=this.drag;if(!drag)return;
      if(!drag.active){if(Math.hypot(e.clientX-drag.x,e.clientY-drag.y)<7)return;drag.active=true;if(!this.selection.has(drag.path))this.select(this.nodes.get(drag.path),false);drag.roots=this.selectedPaths();}
      e.preventDefault();this.suppressClick=Date.now()+300;
      const path=this.markDrop({x:e.clientX,y:e.clientY});
      const copy=/Mac/.test(navigator.platform)?e.altKey:e.ctrlKey;
      this.message(path?t(copy?'browser.copyTo':'browser.moveTo',{count:drag.roots.length,path}):t("browser.chooseDestination", {}, "请选择目标文件夹"));
    }
    pointerEnd(e) {
      const drag=this.drag;this.drag=null;
      if(drag?.active){const targetPath=e?this.markDrop({x:e.clientX,y:e.clientY}):null;this.suppressClick=Date.now()+300;if(targetPath){const copy=/Mac/.test(navigator.platform)?e.altKey:e.ctrlKey;void this.run(()=>this.transfers.start({kind:copy?'copy':'move',roots:drag.roots,targetPath}));}}
      this.clearDrop();
    }
    row(path) { return document.getElementById(this.nodes.get(path)?.key); }
    async open(n) {
      if (n.attrs.kind === 'directory') return this.toggle(n);
      const check=this.navigation();
      const info = await this.data('stat', { path: n.path });
      check();
      if (info.attrs.kind === 'directory') {
        // Keep a symlink's logical path so its place in the tree stays predictable.
        n.attrs = info.attrs; return this.toggle(n);
      }
      if (info.attrs.kind !== 'file') throw new Error(t("browser.unsupportedEntry", {}, "此条目不是普通文件或目录"));
      if (Number(info.attrs.size)>1048576) throw new Error(t("browser.editorLimit", {}, "文件超过 1 MiB，无法编辑，请下载后查看"));
      await this.openFile(info.path);
    }
    async refresh(path = this.selected) {
      let n = this.nodes.get(path) || this.nodes.get(this.rootPath);
      if (!n) return;
      if (n.attrs.kind !== 'directory') n = this.nodes.get(parentOf(n.path));
      if (!n || n.loading) return;
      this.expand(n.path); await this.load(n); this.persist();
    }
    async refreshChanged(paths, current) {
      // A missing set means the saved watermark predates the retained list.
      // Recursive deletes invalidate the parent and its former descendants
      // in arbitrary order. Reconcile parents before looking up children.
      const directories = [...(paths ?? this.nodes.keys())].filter(path => this.nodes.get(path)?.attrs.kind === 'directory');
      for (const path of directories.sort((a,b) => a.length - b.length)) {
        if (!current()) return;
        const node = this.nodes.get(path);
        if (node?.attrs.kind !== 'directory') continue;
        if (node.loading) await node.loading;
        if (!current()) return;
        if (this.nodes.get(path) !== node || !node.loaded) continue;
        // Descendants can still carry an expansion flag under a collapsed
        // parent. Defer those reads until the branch is explicitly reopened.
        if (!this.expanded.has(path) || !this.visible.includes(node)) {
          node.loaded = false;
          this.expanded.delete(path);
          continue;
        }
        await this.load(node, false, false, current);
        if (current() && node.error) throw new Error(node.error);
      }
    }
    collapseAll() {
      this.cancelNavigation(true);
      this.expanded.clear(); this.selected = this.rootPath; this.input.value = this.rootPath; this.render(true); this.persist();
    }
    render(motion = false, previous) {
      const scroll = this.tree.scrollTop;
      const positions=previous||(motion?SoDeckMotion.captureMotion(this.tree,'.tree-row'):new Map());
      const rows=new Map([...this.tree.querySelectorAll('.tree-row')].map(row=>[row.dataset.path,row]));
      const before=new Map([...this.tree.querySelectorAll('.tree-row')].map(row=>[row.dataset.path,row.getAttribute('aria-expanded')]));
      const ordered = []; this.visible = []; this.maxDepth = 1;
      const visit = (n, level, pos, count) => {
        this.maxDepth = Math.max(this.maxDepth, level);
        const row = rows.get(n.path)||document.createElement('div');
        const directory = n.attrs.kind === 'directory', expanded = this.expanded.has(n.path);
        const shape=JSON.stringify([n.attrs.kind,n.attrs.size,n.name,level,pos,count,expanded,!!n.loading,this.selection.has(n.path)]);
        if(row.id!==n.key || row.sodeckShape!==shape){
          row.sodeckShape=shape;row.replaceChildren();row.removeAttribute('aria-expanded');row.removeAttribute('aria-busy');row.className='tree-row';row.id=n.key;row.dataset.path=n.path;row.dataset.kind=n.attrs.kind;
          row.setAttribute('role','treeitem');row.setAttribute('aria-level',level);row.setAttribute('aria-posinset',pos);row.setAttribute('aria-setsize',count);row.setAttribute('aria-label',n.name);
          row.setAttribute('aria-selected',String(this.selection.has(n.path)));row.style.setProperty('--depth',level-1);row.title=n.path;
          if(directory)row.setAttribute('aria-expanded',String(expanded));if(n.loading)row.setAttribute('aria-busy','true');
          const arrow=document.createElement('span');arrow.className='tree-arrow'+(expanded?' expanded':'');
          if(directory){arrow.append(icon('chevron'));arrow.addEventListener('click',e=>{e.stopPropagation();this.tree.focus();void this.run(()=>this.toggle(n));});}
          const name=document.createElement('span');name.className='tree-name';name.textContent=n.name;
          const size=document.createElement('span');size.className='tree-size';size.textContent=directory?'':bytes(n.attrs.size);
          row.append(arrow,icon(directory?'folder':n.attrs.kind==='link'?'link':'file'),name,size);
          row.onclick=e=>{this.tree.focus();this.select(n,false,e);};
          row.ondblclick=e=>{if(!e.target.closest('.tree-arrow'))void this.run(()=>this.open(n));};
          row.oncontextmenu=e=>{e.preventDefault();if(!this.selection.has(n.path))this.select(n,false);this.showMenu(n,e.clientX,e.clientY);};
          if(this.mounts.has(n.path))this.decorateMount(row);
        }
        this.visible.push(n); ordered.push(row);

        if (!directory || !expanded) return;
        const children=this.children(n);
        for (const [index, child] of children.entries()) visit(this.nodes.get(child), level + 1, index + 1, children.length);
        if (n.loading || n.error || n.more || !children.length) {
          const item = document.createElement('div'); item.className = 'branch-state'; item.style.setProperty('--depth', level);
          if (n.loading) item.textContent = t("browser.loading", {}, "读取目录…");
          else if (n.error || n.more) {
            const b = document.createElement('button'); b.dataset.directory = n.path; b.textContent = n.error ? t("browser.retry", {}, "读取失败 · 重试") : !children.length?t("browser.hiddenMore", {}, "暂无可见条目 · 加载更多"):t("action.more", {}, "加载更多"); b.title = n.error || t("browser.continue", {}, "继续读取此目录");
            b.addEventListener('click', () => void this.run(() => this.load(n, !n.error))); item.append(b);
          } else item.textContent = n.children.length?t("browser.noVisible", {}, "暂无可见条目"):t("browser.empty", {}, "空目录");
          ordered.push(item);
        }
      };
      const root = this.nodes.get(this.rootPath); if (root) visit(root, 1, 1, 1);
      // Leave unchanged rows attached: selection, focus and layout survive refresh.
      let cursor=this.tree.firstChild;
      for(const node of ordered){if(node===cursor)cursor=cursor.nextSibling;else this.tree.insertBefore(node,cursor);}
      while(cursor){const next=cursor.nextSibling;cursor.remove();cursor=next;}
      this.tree.scrollTop = scroll;
      const visible=new Set(this.visible.map(n=>n.path));this.selection=new Set([...this.selection].filter(path=>visible.has(path)));if(!visible.has(this.anchor))this.anchor='';
      this.indent();
      if(motion)SoDeckMotion.settleMotion(this.tree,positions,'.tree-row',false);
      for(const row of motion?SoDeckMotion.captureMotion(this.tree,'.tree-row').keys():[]){
        if(!before.has(row.dataset.path))SoDeckMotion.revealMotion(row);
        else if(before.get(row.dataset.path)!==row.getAttribute('aria-expanded')){const icon=row.querySelector('.tree-arrow .glyph');if(icon)SoDeckMotion.animateMotion(icon,[{transform:before.get(row.dataset.path)==='true'?'rotate(90deg)':'rotate(0deg)'},{transform:row.getAttribute('aria-expanded')==='true'?'rotate(90deg)':'rotate(0deg)'}]);}
      }
      if (this.selected && !this.visible.some(n => n.path === this.selected)) {
        let path = parentOf(this.selected);
        while (path !== this.rootPath && path !== '/' && !this.visible.some(n => n.path === path)) path = parentOf(path);
        this.select(this.visible.find(n => n.path === path) || root, false,null,true);
      }
      if (this.nodes.has(this.selected)) this.tree.setAttribute('aria-activedescendant', this.nodes.get(this.selected).key);
      this.caption.textContent = t('browser.count',{count:this.visible.length}, "{count} 项");
      if(this.menu?.dataset.path&&!visible.has(this.menu.dataset.path))this.closeMenu(this.menu.contains(document.activeElement));
    }
    indent() {
      // Preserve every nesting level even for a deep Windows home path in a narrow sidebar.
      const width = this.tree.clientWidth, room = Math.max(0, width - (width < 230 ? 80 : 145));
      this.tree.style.setProperty('--tree-indent', Math.min(15, room / Math.max(1, this.maxDepth - 1)) + 'px');
    }
    key(e) {
      if (e.target !== this.tree) return;
      const n = this.nodes.get(this.selected) || this.nodes.get(this.rootPath), index = this.visible.indexOf(n);
      if (!n) return;
      if (this.transfers && !e.isComposing && (e.ctrlKey || e.metaKey)) {
        if (['c','x'].includes(e.key.toLowerCase())) { e.preventDefault(); void this.run(() => this.transfers.copy(this.selectedPaths(),e.key.toLowerCase()==='x')); return; }
        if (e.key.toLowerCase() === 'v') { e.preventDefault(); void this.run(() => this.transfers.paste()); return; }
        if (e.key.toLowerCase() === 'a') { e.preventDefault(); this.selection = new Set(this.visible.filter(v=>v.path!==this.rootPath).map(v => v.path)); this.render(); this.message(t('browser.selected',{count:this.selection.size}, "已选择当前已加载可见的 {count} 项")); return; }
      }
      if (this.transfers && e.key === 'Delete') { e.preventDefault(); void this.run(() => this.transfers.mutate('delete', this.selectedPaths())); return; }
      if (this.transfers && e.key === 'F2') { e.preventDefault(); void this.run(() => this.transfers.mutate('rename', [n.path])); return; }
      const choose = i => { const target = this.visible[Math.max(0, Math.min(this.visible.length - 1, i))]; if (target) this.select(target, true, e); };
      if (e.key === 'ArrowDown') choose(index + 1);
      else if (e.key === 'ArrowUp') choose(index - 1);
      else if (e.key === 'Home') choose(0);
      else if (e.key === 'End') choose(this.visible.length - 1);
      else if (e.key === 'ArrowRight' && n.attrs.kind === 'directory') { if (!this.expanded.has(n.path)) void this.run(() => this.toggle(n)); else if (this.children(n).length) this.select(this.nodes.get(this.children(n)[0])); }
      else if (e.key === 'ArrowLeft') { if (this.expanded.has(n.path)) void this.run(() => this.toggle(n)); else if (n.path !== this.rootPath) this.select(this.nodes.get(parentOf(n.path))); }
      else if (e.key === 'Enter') void this.run(() => this.open(n));
      else if (e.key === 'F5') void this.run(() => this.refresh());
      else if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) { const r = this.row(n.path).getBoundingClientRect(); this.showMenu(n, r.x + 30, r.bottom, true); }
      else return;
      e.preventDefault();
    }
    closeMenu(focus = false) { this.menuCleanup?.();this.menuCleanup=null;this.menu?.remove();this.menu = null;this.localizeMenu=null; if (focus) this.tree.focus(); }
    showMenu(n, x, y, keyboard = false) {
      this.closeMenu();
      if (this.disposed || this.transfers?.frozen || this.transfers?.visible === false) return;
      const paths=n?[...this.selectedPaths()]:[],multiple=paths.length>1,directory=n?.attrs.kind==='directory';
      const target=!n?this.rootPath:directory&&!multiple?n.path:null;
      const mutable=paths.length>0&&paths.every(path=>path!=='/'&&path!==this.rootPath);
      const menu = document.createElement('div'); menu.className = 'tree-menu sd-menu'+(keyboard?'':' pointer-pending'); menu.setAttribute('role', 'menu');menu.setAttribute('aria-label',t('browser.actions'));
      const labels=[];const labelText=(node,key)=>{const text=document.createTextNode(t(key));node.append(text);labels.push(()=>{text.textContent=t(key);});};menu.tabIndex=-1;
      if(n)menu.dataset.path=n.path;
      const list=document.createElement('div');list.className='tree-menu-list sd-menu-list';menu.append(list);
      let submenu,submenuAnchor,subPosition,hoverTimer,paste,pasteState;
      const cancelHover=()=>clearTimeout(hoverTimer);
      const hideSub=()=>{cancelHover();subPosition?.dispose();subPosition=null;if(submenu){submenu.hidden=true;submenuAnchor.setAttribute('aria-expanded','false');submenu=null;submenuAnchor=null;}};
      const later=action=>{cancelHover();hoverTimer=setTimeout(()=>{if(this.menu===menu)action();},180);};
      const add=(name,label,action,parent=list)=>{
        const b=document.createElement('button');b.type='button';b.setAttribute('role','menuitem');b.append(icon(name));labelText(b,label);
        b.addEventListener('click',()=>{if(b.disabled||this.menu!==menu)return;this.closeMenu(true);void this.run(action);});
        b.addEventListener('pointerenter',e=>{if(e.pointerType==='mouse'&&parent===list)later(hideSub);});parent.append(b);return b;
      };
      const separator=()=>{if(list.childNodes.length&&list.lastChild.tagName!=='HR')list.append(document.createElement('hr'));};
      const addSub=(name,label,entries)=>{
        const b=document.createElement('button');b.type='button';b.setAttribute('role','menuitem');b.setAttribute('aria-haspopup','menu');b.setAttribute('aria-expanded','false');b.append(icon(name));labelText(b,label);
        const arrow=icon('chevron');arrow.classList.add('submenu-arrow');b.append(arrow);list.append(b);
        const sub=document.createElement('div');sub.className='tree-submenu sd-menu';sub.setAttribute('role','menu');sub.setAttribute('aria-label',t(label));labels.push(()=>sub.setAttribute('aria-label',t(label)));sub.hidden=true;
        const subList=document.createElement('div');subList.className='tree-menu-list sd-menu-list';sub.append(subList);menu.append(sub);
        for(const [glyph,text,action]of entries)add(glyph,text,action,subList);
        const open=()=>{cancelHover();if(submenu===sub)return subPosition;hideSub();submenu=sub;submenuAnchor=b;sub.hidden=false;b.setAttribute('aria-expanded','true');subPosition=window.SoDeckMenuPosition.attachMenuPosition(sub,b,{kind:'submenu',isValid:()=>this.menu===menu&&submenu===sub,onInvalid:hideSub});return subPosition;};
        b.addEventListener('click',open);
        b.addEventListener('pointerenter',e=>{if(e.pointerType==='mouse'){if(submenu&&submenu!==sub)later(open);else open();}});
        b.addEventListener('pointerleave',e=>{if(e.pointerType==='mouse')later(hideSub);});
        sub.addEventListener('pointerenter',cancelHover);sub.addEventListener('pointerleave',e=>{if(e.pointerType==='mouse')later(hideSub);});
        b.addEventListener('keydown',e=>{if(e.key==='ArrowRight'){e.preventDefault();e.stopPropagation();const position=open();void position.ready.then(ready=>{if(ready&&this.menu===menu&&submenu===sub)sub.querySelector('button:not(:disabled)')?.focus();});}});
      };
      if(n&&!multiple&&!directory)add('file',"action.open",()=>this.open(n));
      if(n&&(this.transfers||!directory))add('download',"action.download",()=>this.transfers?this.transfers.download(paths):this.download(n.path));
      separator();
      if(this.transfers&&mutable){const cut=add('cut',"action.cutUnavailable",()=>{});cut.disabled=true;add('copy',"action.copy",()=>this.transfers.copy(paths));}
      if(this.transfers&&target){paste=add('paste',"action.paste",()=>this.transfers.paste(target,pasteState));paste.disabled=true;paste.title=t("clipboard.reading");}
      if(n)add('copy',"browser.copyPath",async()=>{if(await sodeckClipboard.writeText(paths.join('\n'))===false)return;this.message(t("browser.pathCopied"));dispatchEvent(new Event('sodeck:fileClipboardChanged'));});
      separator();
      if(this.transfers&&target){
        addSub('file',"action.new",[['file',"action.file",()=>this.transfers.mutate('createEmpty',[],target)],['folder',"action.folder",()=>this.transfers.mutate('mkdir',[],target)]]);
        addSub('upload',"action.upload",[['file',"action.file",()=>this.transfers.upload(false,null,target)],['folder',"action.folder",()=>this.transfers.upload(true,null,target)]]);
      }
      if(!multiple)add('refresh',"action.refresh",()=>this.refresh(n?(directory?n.path:parentOf(n.path)):this.rootPath));
      if(this.transfers&&mutable){separator();if(!multiple){const rename=add('rename',"action.renameUnavailable",()=>{});rename.disabled=true;}add('delete',"action.delete",()=>this.transfers.mutate('delete',paths)).classList.add('danger');}
      menu.addEventListener('keydown', e => {
        if(e.key==='Escape'||e.key==='ArrowLeft'){
          if(submenu){e.preventDefault();e.stopPropagation();const anchor=submenuAnchor;hideSub();anchor.focus();}
          else if(e.key==='Escape'){e.preventDefault();e.stopPropagation();this.closeMenu(true);}return;
        }
        if(e.key==='Tab'){e.preventDefault();this.closeMenu(true);return;}
        if(!['ArrowDown','ArrowUp','Home','End'].includes(e.key))return;
        e.preventDefault();const scope=e.target.closest('.tree-submenu')?.querySelector('.tree-menu-list')||list;
        const buttons=[...scope.querySelectorAll('button:not(:disabled)')],i=buttons.indexOf(document.activeElement);
        buttons[e.key==='Home'?0:e.key==='End'?buttons.length-1:i<0?(e.key==='ArrowUp'?buttons.length-1:0):(i+(e.key==='ArrowUp'?-1:1)+buttons.length)%buttons.length]?.focus();
      });
      menu.addEventListener('pointermove',()=>menu.classList.remove('pointer-pending'));
      document.body.append(menu); this.menu = menu;
      const rootPath=this.rootPath;
      const position=window.SoDeckMenuPosition.attachMenuPosition(menu,keyboard?this.row(n.path):{x,y,contextElement:this.tree},{isValid:()=>this.menu===menu&&this.rootPath===rootPath,onInvalid:()=>{if(this.menu===menu)this.closeMenu();}});
      const listeners = new AbortController();
      this.menuCleanup=()=>{listeners.abort();position.dispose();hideSub();};
      this.localizeMenu=()=>{menu.setAttribute('aria-label',t('browser.actions'));for(const update of labels)update();if(paste&&!pasteState)paste.title=t('clipboard.reading');void position.update();void subPosition?.update();};
      void position.ready.then(ready=>{if(ready&&this.menu===menu)(keyboard?list.querySelector('button:not(:disabled)'):menu)?.focus({preventScroll:true});});
      if(paste){
        let reading=false,queued=false,validateTarget=true;
        const {signal}=listeners;
        const current=()=>!signal.aborted && !queued;
        const read=async()=>{
          if(signal.aborted)return;
          if(reading){queued=true;return;}
          pasteState=null;paste.disabled=true;paste.title=t('clipboard.reading');
          reading=true;
          do {
            queued=false;
            try{
              const state=await this.transfers.pasteState(target,validateTarget,current);
              if(current()){
                validateTarget=false;pasteState=state;
                paste.disabled=!state.canPaste;paste.title=state.canPaste?'':state.reason;
              }
            }catch(error){
              if(current())paste.title=error.message||t("clipboard.unavailable");
            }
          }while(queued&&!signal.aborted);
          reading=false;
        };
        // Older webviews do not expose clipboardchange. Focus, resume and
        // in-app copy still refresh the menu. Paste always verifies again.
        for(const type of ['focus','sodeck:resumed','sodeck:fileClipboardChanged'])addEventListener(type,read,{signal});
        navigator.clipboard?.addEventListener?.('clipboardchange',read,{signal});
        void read();
      }
    }
    snapshot() {
      const state = { root: this.rootPath, selected: this.selected || this.rootPath, expanded: [], pages: {}, scroll: Math.round(this.tree.scrollTop) };
      // Control frames are small. Never send directory entries or unbounded path arrays.
      for (const path of [...this.expanded].sort((a, b) => a.length - b.length)) {
        state.expanded.push(path);
        if (this.nodes.get(path)?.pages > 1) state.pages[path] = this.nodes.get(path).pages;
        if (state.expanded.length > 128 || new TextEncoder().encode(JSON.stringify(state)).length > 10600) { state.expanded.pop(); delete state.pages[path]; break; }
      }
      state.selection=[];
      for(const path of this.selectedPaths()){state.selection.push(path);if(new TextEncoder().encode(JSON.stringify(state)).length>10600){state.selection.pop();break;}}
      return state;
    }
    persist(){if(!this.restoring)this.onNavigationChanged?.();}
    async flush(){await Promise.all([...this.pending]);}
    focus() { this.tree.focus(); }
    setMounts(mounts){
      const previous=this.mounts;
      this.mounts=mounts;
      for(const path of new Set([...previous.keys(),...mounts.keys()])){
        const old=previous.get(path), next=mounts.get(path);
        if(!this.nodes.has(path) || (old?.label===next?.label && old?.detail===next?.detail))continue;
        const row=this.row(path);
        if(row && this.tree.contains(row))this.decorateMount(row);
      }
    }
    decorateMount(row){
      let detail=row.querySelector('.mount-detail');
      const mount=this.mounts.get(row.dataset.path);
      if(!mount){detail?.remove();row.classList.remove('mount-row');row.title=row.dataset.path;return;}
      if(!detail){detail=document.createElement('span');detail.className='mount-detail';row.append(detail);row.classList.add('mount-row');}
      if(detail.textContent!==mount.label)detail.textContent=mount.label;
      const title=row.dataset.path+' · '+mount.detail;
      if(row.title!==title)row.title=title;
    }
    dispose(){
      this.disposed=true;this.cancelNavigation();
      this.suspendInteractions();this.listeners.abort();this.resize.disconnect();
    }
  };
})();
