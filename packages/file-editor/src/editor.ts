import {t, language} from './localization.js';
import {updateMonacoLanguage} from './monaco-nls.js';
import { enterMotion, exitMotion, setMotionText } from '../../../src/motion.js';
import * as monaco from 'monaco-editor/editor/editor.api.js';
import EditorWorker from 'monaco-editor/editor/editor.worker.js?worker';
import {detectLanguage,languages} from './languages';
import type {MenuPosition} from '../../../src/menu-position';
import {resolveScrollRailMode} from '../../ui/scroll-rail.js';

const workers=new Set<Worker>();
(globalThis as typeof globalThis & {MonacoEnvironment:monaco.Environment}).MonacoEnvironment={getWorker(){const worker=new EditorWorker();workers.add(worker);return worker;}};
const LIMIT=1048576,CAP=1000,encoder=new TextEncoder();
export interface EditorState {version:1;anchor:number;active:number;topLine:number;topOffset:number;left:number;search:{open:boolean;query:string;matchCase:boolean};language:string}
interface Options {host:HTMLElement;footer:HTMLElement;path:string;text:string;bom:boolean;eol:string;state?:EditorState;cursor?:number;scroll?:number;notify:(message:string,error?:boolean)=>void;change:()=>void;position:()=>void;save:()=>void}
interface Preferences {fontSize:number;lineHeight:number;tabSize:number;wordWrap:boolean;minimap?:boolean}

export class FileEditor {
  readonly model:monaco.editor.ITextModel;
  readonly editor:monaco.editor.IStandaloneCodeEditor;
  private options:Options;
  private observer:ResizeObserver;
  private disposables:monaco.IDisposable[]=[];
  private decorations:monaco.editor.IEditorDecorationsCollection;
  private timer:ReturnType<typeof setTimeout>|undefined;
  private find:HTMLElement;
  private query:HTMLInputElement;
  private count:HTMLElement;
  private caseButton:HTMLButtonElement;
  private language:HTMLSelectElement;
  private location:HTMLElement;
  private matches:monaco.editor.FindMatch[]=[];
  private current:monaco.Range|null=null;
  private capped=false;
  private searchPending=false;
  private matchCase=false;
  private override='auto';
  private reverting=false;
  private visible=true;
  private disposed=false;
  private compositionChanged=false;
  private pendingState:EditorState|undefined;
  private pendingViewState:monaco.editor.ICodeEditorViewState|undefined;
  private preferences:Preferences={fontSize:14,lineHeight:1.5,tabSize:4,wordWrap:false,minimap:true};
  private contrast=matchMedia('(forced-colors: active)');
  composing=false;
  constructor(options:Options){
    this.options=options;
    const {host,footer,text}=options;
    host.classList.add('code-editor');host.dataset.textMenu='custom';
    this.model=monaco.editor.createModel(text,detectLanguage(options.path,text));
    this.model.setEOL(monaco.editor.EndOfLineSequence.LF);
    this.model.updateOptions({insertSpaces:false,trimAutoWhitespace:false});
    this.editor=monaco.editor.create(host,{model:this.model,readOnly:true,ariaLabel:t('editor.label'),fontSize:14,lineHeight:21,tabIndex:0,lineNumbers:'on',glyphMargin:false,folding:false,contextmenu:false,wordBasedSuggestions:'off',quickSuggestions:false,suggestOnTriggerCharacters:false,parameterHints:{enabled:false},autoClosingBrackets:'never',autoClosingQuotes:'never',autoIndent:'none',formatOnPaste:false,formatOnType:false,detectIndentation:false,trimAutoWhitespace:false,renderValidationDecorations:'off',links:false,unicodeHighlight:{ambiguousCharacters:false,invisibleCharacters:false},stickyScroll:{enabled:false},occurrencesHighlight:'off',selectionHighlight:false,dragAndDrop:false,dropIntoEditor:{enabled:false},minimap:{enabled:true,size:'fit',renderCharacters:false,showSlider:'always',maxColumn:100},scrollbar:{verticalScrollbarSize:8,horizontalScrollbarSize:8},scrollBeyondLastLine:false,overviewRulerLanes:0,padding:{top:10,bottom:10},renderLineHighlight:'gutter',maxTokenizationLineLength:10000});
    this.decorations=this.editor.createDecorationsCollection();
    this.find=document.createElement('div');this.find.className='editor-find';this.find.dataset.textMenu='default';this.find.hidden=true;this.find.setAttribute('role','search');
    this.query=document.createElement('input');this.query.type='text';this.query.maxLength=1024;this.query.placeholder=t('search.query');this.query.setAttribute('aria-label',t('search.query'));this.query.autocomplete='off';this.query.spellcheck=false;
    this.count=document.createElement('span');this.count.className='editor-find-count';this.count.setAttribute('role','status');
    this.caseButton=this.button('search.case',()=>{this.matchCase=!this.matchCase;this.caseButton.setAttribute('aria-pressed',String(this.matchCase));this.search();this.options.position();},'Aa');this.caseButton.setAttribute('aria-pressed','false');
    this.find.append(this.query,this.caseButton,this.button('search.previous',()=>this.navigate(-1)),this.button('search.next',()=>this.navigate(1)),this.button('search.close',()=>this.closeSearch(),'action.close'),this.count);host.append(this.find);
    this.location=document.createElement('span');this.location.className='editor-location';
    this.language=document.createElement('select');this.language.className='editor-language sd-control';this.language.setAttribute('aria-label',t('language.label'));
    for(const [value,label]of Object.entries({auto:t('language.auto'),...languages})){const option=document.createElement('option');option.value=value;option.textContent=label;this.language.append(option);}
    footer.append(this.location,this.language);
    this.language.addEventListener('change',()=>{this.override=this.language.value;this.applyLanguage();this.options.position();});
    this.query.addEventListener('input',()=>{if(!this.composing){this.scheduleSearch();this.options.position();}});
    this.query.addEventListener('compositionstart',()=>{this.composing=true;clearTimeout(this.timer);});
    this.query.addEventListener('compositionend',()=>{this.composing=false;this.scheduleSearch();this.options.position();});
    this.disposables.push(this.model.onDidChangeContent(()=>{if(this.reverting)return;if(this.composing){this.compositionChanged=true;return;}this.acceptChange();}),this.editor.onDidChangeCursorSelection(()=>{this.updateLocation();this.options.position();}),this.editor.onDidScrollChange(event=>{if(event.scrollTopChanged||event.scrollLeftChanged)this.closeMenu();this.options.position();}),this.editor.onDidCompositionStart(()=>{this.composing=true;this.compositionChanged=false;this.editor.pushUndoStop();}),this.editor.onDidCompositionEnd(()=>{this.composing=false;if(this.compositionChanged){this.compositionChanged=false;this.acceptChange();}}));
    host.addEventListener('keydown',this.key,true);host.addEventListener('contextmenu',this.menu);host.addEventListener('paste',this.paste,true);host.addEventListener('copy',this.copy,true);host.addEventListener('cut',this.cut,true);document.addEventListener('pointerdown',this.outside,true);window.addEventListener('blur',this.closeMenu);
    this.observer=new ResizeObserver(()=>this.layout());this.observer.observe(host);
    this.contrast.addEventListener('change',this.contrastChanged);
    this.editor.setPosition(this.model.getPositionAt(options.cursor||0));this.editor.setScrollTop(options.scroll||0);
    if(options.state?.version===1){this.pendingState=options.state;this.restore(options.state);}
    this.languageChanged();
    (host as HTMLElement & {sodeckEditor:FileEditor}).sodeckEditor=this;
  }
  private button(key:string,action:()=>void,text=key){const button=document.createElement('button');button.type='button';button.className='sd-control';button.dataset.editorLabel=key;button.dataset.editorText=text;button.setAttribute('aria-label',t(key));button.textContent=text==='Aa'?'Aa':t(text);button.addEventListener('click',action);return button;}
  languageChanged(){
    if(this.disposed)return;
    updateMonacoLanguage();
    this.editor.updateOptions({ariaLabel:t('editor.label')});this.options.host.setAttribute('aria-label',t('editor.label'));
    this.query.placeholder=t('search.query');this.query.setAttribute('aria-label',t('search.query'));this.language.setAttribute('aria-label',t('language.label'));
    for(const region of [this.find,this.contextMenu])if(region)for(const node of region.querySelectorAll<HTMLButtonElement>('[data-editor-label]')){node.setAttribute('aria-label',t(node.dataset.editorLabel!));node.textContent=node.dataset.editorText==='Aa'?'Aa':t(node.dataset.editorText!);}
    if(this.contextMenu)this.contextMenu.setAttribute('aria-label',t('menu.label'));
    for(const option of this.language.options)if(option.value!=='auto')option.textContent=this.languageName(option.value);
    this.applyLanguage();this.updateLocation();this.renderMatches();
  }
  private languageName(id:string){return id==='plaintext'?t('language.plaintext'):id==='dotenv'?t('language.dotenv'):languages[id];}
  value(){return this.model.getValue(monaco.editor.EndOfLinePreference.LF);}
  bytes(text=this.value()){return encoder.encode((this.options.bom?'\uFEFF':'')+(this.options.eol==='\r\n'?text.replaceAll('\n','\r\n'):text));}
  private acceptChange(){
    if(this.bytes().length>LIMIT){this.reverting=true;this.model.undo();this.reverting=false;this.options.notify(t('edit.limit'),true);return;}
    // Keep an over-limit native input undoable without reverting preceding valid input.
    this.model.pushStackElement();this.options.change();this.applyLanguage();if(this.query.value)this.scheduleSearch();
  }
  setText(text:string){
    if(this.isReadOnly())return false;
    if(this.bytes(text).length>LIMIT){this.options.notify(t('edit.limit'),true);return false;}
    this.editor.pushUndoStop();this.editor.executeEdits('sodeck',[{range:this.model.getFullModelRange(),text}]);this.editor.pushUndoStop();return true;
  }
  selection(){const s=this.editor.getSelection()!;return {anchor:this.model.getOffsetAt(s.getSelectionStart()),active:this.model.getOffsetAt(s.getPosition())};}
  setSelection(anchor:number,active:number){const a=this.model.getPositionAt(anchor),b=this.model.getPositionAt(active);this.editor.setSelection(new monaco.Selection(a.lineNumber,a.column,b.lineNumber,b.column));}
  state():EditorState {if(this.pendingState)return this.pendingState;const range=this.editor.getVisibleRanges()[0];const topLine=range?.startLineNumber||1;return {version:1,...this.selection(),topLine,topOffset:this.editor.getScrollTop()-this.editor.getTopForLineNumber(topLine),left:this.editor.getScrollLeft(),search:{open:!this.find.hidden,query:this.query.value,matchCase:this.matchCase},language:this.override};}
  private restore(state:EditorState){this.setSelection(state.anchor,state.active);const line=Math.max(1,Math.min(this.model.getLineCount(),state.topLine));this.editor.setScrollPosition({scrollTop:this.editor.getTopForLineNumber(line)+state.topOffset,scrollLeft:state.left});this.override=state.language==='auto'||languages[state.language]?state.language:'auto';this.language.value=this.override;this.query.value=state.search.query.slice(0,1024);this.matchCase=state.search.matchCase;this.caseButton.setAttribute('aria-pressed',String(this.matchCase));if(state.search.open){this.find.hidden=false;this.search(false);}}
  private applyLanguage(){const id=this.override==='auto'?detectLanguage(this.options.path,this.value()):this.override;if(this.model.getLanguageId()!==id)monaco.editor.setModelLanguage(this.model,id);this.language.title=t('language.current',{name:this.languageName(id)});this.language.options[0].textContent=t('language.detected',{name:this.languageName(id)});}
  preferencesChanged(values:Preferences,family:string){if(this.disposed)return;if(!this.pendingState){this.pendingState=this.state();this.pendingViewState=this.editor.saveViewState()??undefined;}this.preferences=values;this.model.updateOptions({tabSize:values.tabSize});this.editor.updateOptions({fontFamily:family,fontSize:values.fontSize,lineHeight:Math.round(values.fontSize*values.lineHeight),wordWrap:values.wordWrap?'on':'off'});this.layout();}
  theme(tokens:Record<string,string>){tokens=Object.fromEntries(Object.entries(tokens).map(([key,value])=>[key,/^#[0-9a-f]{3,4}$/i.test(value)?'#'+[...value.slice(1)].map(c=>c+c).join(''):value]));const dark=tokens['color-scheme']==='dark';monaco.editor.defineTheme('sodeck-files',{base:dark?'vs-dark':'vs',inherit:true,rules:[{token:'comment',foreground:dark?'9AAE9B':'526D55'},{token:'key',foreground:dark?'9CCBFF':'175C9E'},{token:'string.key.json',foreground:dark?'9CCBFF':'175C9E'},{token:'keyword',foreground:dark?'CFB7FF':'6840A3'},{token:'keyword.json',foreground:dark?'CFB7FF':'6840A3'},{token:'type',foreground:dark?'9CCBFF':'175C9E'},{token:'string',foreground:dark?'E2B990':'995126'},{token:'string.value.json',foreground:dark?'E2B990':'995126'},{token:'number',foreground:dark?'AAD8BB':'24633E'},{token:'variable',foreground:dark?'E5CE8C':'765500'}],colors:{'editor.background':tokens.panel||'#ffffff','editor.foreground':tokens.text||'#263044','editorLineNumber.foreground':tokens.muted||'#64748b','editorGutter.background':tokens.panel||'#ffffff','editorCursor.foreground':tokens.text||'#263044','editor.selectionBackground':dark?'#385372':'#C7DDF5','editor.inactiveSelectionBackground':dark?'#334155':'#DAE5F1','editorWidget.background':tokens.panel||'#ffffff','minimap.background':tokens.panel||'#ffffff'}});monaco.editor.setTheme('sodeck-files');}
  private syncScrollRail(){
    const {host}=this.options,info=this.editor.getLayoutInfo();
    const mode=resolveScrollRailMode({preferred:this.preferences.minimap!==false,mounted:!this.disposed&&host.isConnected,usable:this.visible&&host.clientHeight>0&&info.minimap.minimapWidth>0&&info.minimap.renderMinimap!==0,forcedColors:this.contrast.matches,narrow:host.clientWidth<360});
    host.dataset.scrollRail=mode;
  }
  private contrastChanged=()=>this.layout();
  private layout(){
    if(this.disposed)return;
    const width=this.options.host.clientWidth,height=this.options.host.clientHeight;
    if(!this.visible||width<=0||height<=0){this.syncScrollRail();return;}
    this.editor.updateOptions({minimap:{enabled:this.preferences.minimap!==false&&width>=360,size:'fit',renderCharacters:false,showSlider:'always',maxColumn:100},overviewRulerLanes:width<360?1:0});
    this.editor.layout();this.syncScrollRail();
    if(this.pendingState){const state=this.pendingState,viewState=this.pendingViewState;this.pendingState=undefined;this.pendingViewState=undefined;if(viewState)this.editor.restoreViewState(viewState);else this.restore(state);}
  }
  visibility(visible:boolean){this.visible=visible;this.layout();if(!visible)this.closeMenu();}
  readOnly(value:boolean){if(!value)this.layout();this.editor.updateOptions({readOnly:value});if(value)this.closeMenu();}
  isReadOnly(){return this.editor.getOption(monaco.editor.EditorOption.readOnly);}
  focus(){this.editor.focus();}
  private updateLocation(){const p=this.editor.getPosition();this.location.textContent=p?t('location',{line:new Intl.NumberFormat(language(),{useGrouping:false}).format(p.lineNumber),column:new Intl.NumberFormat(language(),{useGrouping:false}).format(p.column)}):'';}
  openSearch(){const s=this.editor.getSelection();const selected=s?this.model.getValueInRange(s):'';if(selected&&!selected.includes('\n')&&selected.length<=256)this.query.value=selected;const opening=this.find.hidden;this.find.hidden=false;if(opening)enterMotion(this.find);this.search();this.query.focus();this.query.select();this.options.position();}
  closeSearch(){clearTimeout(this.timer);exitMotion(this.find);this.find.hidden=true;this.decorations.clear();this.focus();this.options.position();}
  private scheduleSearch(){clearTimeout(this.timer);this.searchPending=true;this.matches=[];this.current=null;this.decorations.clear();setMotionText(this.count,this.query.value?t('search.pending'):'');this.timer=setTimeout(()=>this.search(),120);}
  private search(reveal=true){
    clearTimeout(this.timer);this.searchPending=false;const query=this.query.value;
    this.matches=query?this.model.findMatches(query,false,false,this.matchCase,null,false,CAP+1):[];
    this.capped=this.matches.length>CAP;this.matches=this.matches.slice(0,CAP);this.current=null;
    if(reveal&&this.matches.length){const start=this.editor.getSelection()!.getStartPosition();const next=this.model.findNextMatch(query,start,false,this.matchCase,null,false);if(next){this.current=next.range;this.editor.setSelection(next.range);this.editor.revealRangeInCenterIfOutsideViewport(next.range);}}
    this.renderMatches();
  }
  navigate(direction:number){if(!this.query.value)return;this.search(false);const p=this.editor.getSelection();if(!p)return;const start=direction>0?p.getEndPosition():p.getStartPosition();const match=direction>0?this.model.findNextMatch(this.query.value,start,false,this.matchCase,null,false):this.model.findPreviousMatch(this.query.value,start,false,this.matchCase,null,false);if(!match)return;this.current=match.range;this.editor.setSelection(match.range);this.editor.revealRangeInCenterIfOutsideViewport(match.range);this.renderMatches();const wrapped=direction>0?match.range.getStartPosition().isBefore(start):start.isBefore(match.range.getEndPosition());if(wrapped)this.count.textContent+=direction>0?t('search.start'):t('search.end');this.options.position();}
  private renderMatches(){const items=this.find.hidden?[]:this.matches.map(match=>({range:match.range,options:{className:'file-search-match',minimap:{color:'#B28B36',position:monaco.editor.MinimapPosition.Inline},overviewRuler:{color:'#B28B36',position:monaco.editor.OverviewRulerLane.Center}}}));if(this.current&&!this.find.hidden)items.push({range:this.current,options:{className:'file-search-current',minimap:{color:'#D06B18',position:monaco.editor.MinimapPosition.Inline},overviewRuler:{color:'#D06B18',position:monaco.editor.OverviewRulerLane.Center}}});this.decorations.set(items);setMotionText(this.count,!this.query.value?'':this.searchPending?t('search.pending'):!this.matches.length?t('search.none'):this.capped?t('search.capped',{location:this.current?t('search.line',{line:this.current.startLineNumber}):''}):t('search.matches',{current:this.current?this.matches.findIndex(m=>m.range.equalsRange(this.current!))+1+' / ':'',count:this.matches.length}));this.count.title=this.capped?t('search.limit'):'';}
  private key=(event:KeyboardEvent)=>{if(this.contextMenu){if(event.key==='Escape'||event.key==='Tab'){event.preventDefault();event.stopImmediatePropagation();this.closeMenu();this.focus();return;}if(['ArrowUp','ArrowDown','Home','End'].includes(event.key)){event.preventDefault();event.stopImmediatePropagation();const buttons=[...this.contextMenu.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')],index=buttons.indexOf(document.activeElement as HTMLButtonElement);buttons[event.key==='Home'?0:event.key==='End'?buttons.length-1:(index+(event.key==='ArrowUp'?buttons.length-1:1))%buttons.length]?.focus();return;}}if(event.isComposing||this.composing)return;const mod=event.ctrlKey||event.metaKey;let action:(()=>void)|undefined;if(mod&&event.key.toLowerCase()==='f')action=()=>this.openSearch();else if(mod&&event.key.toLowerCase()==='s')action=this.options.save;else if(event.key==='F3'||(event.target===this.query&&event.key==='Enter'))action=()=>this.navigate(event.shiftKey?-1:1);else if(event.key==='Escape'&&!this.find.hidden)action=()=>this.closeSearch();else if(event.target!==this.query&&mod&&!event.altKey&&['c','x','v'].includes(event.key.toLowerCase()))action=()=>void this.clipboard(event.key.toLowerCase());else if(event.key==='ContextMenu'||(event.shiftKey&&event.key==='F10'))action=()=>this.showMenu();if(action){event.preventDefault();event.stopImmediatePropagation();action();}};
  private paste=(event:ClipboardEvent)=>{if(this.find.contains(event.target as Node))return;event.preventDefault();event.stopImmediatePropagation();const text=event.clipboardData?.getData('text/plain');if(text!==undefined)this.insert(text);};
  private copy=(event:ClipboardEvent)=>{if(this.find.contains(event.target as Node))return;event.preventDefault();event.stopImmediatePropagation();void this.clipboard('c');};
  private cut=(event:ClipboardEvent)=>{if(this.find.contains(event.target as Node))return;event.preventDefault();event.stopImmediatePropagation();void this.clipboard('x');};
  private insert(text:string){if(this.editor.getOption(monaco.editor.EditorOption.readOnly))return;const range=this.editor.getSelection()!;text=text.replaceAll('\r\n','\n');if(text.includes('\0')||text.includes('\r')){this.options.notify(t('paste.invalid'),true);return;}const value=this.value(),start=this.model.getOffsetAt(range.getStartPosition()),end=this.model.getOffsetAt(range.getEndPosition());if(this.bytes(value.slice(0,start)+text+value.slice(end)).length>LIMIT){this.options.notify(t('edit.limit'),true);return;}this.editor.pushUndoStop();this.editor.executeEdits('clipboard',[{range,text,forceMoveMarkers:true}]);this.editor.pushUndoStop();}
  private async clipboard(key:string){const bridge=(window as unknown as {sodeckClipboard?:{readText:(valid:()=>boolean)=>Promise<string|null>;writeText:(text:string,valid:()=>boolean)=>Promise<boolean>}}).sodeckClipboard;if(!bridge)return;const version=this.model.getVersionId(),selection=this.selection(),active=document.activeElement;const valid=()=>!this.disposed&&!this.isReadOnly()&&document.hasFocus()&&active===document.activeElement&&version===this.model.getVersionId()&&JSON.stringify(selection)===JSON.stringify(this.selection());try{if(key==='v'){if(this.editor.getOption(monaco.editor.EditorOption.readOnly))return;const text=await bridge.readText(valid);if(text!==null&&valid())this.insert(text);}else{const text=this.model.getValueInRange(this.editor.getSelection()!);if(!text)return;const success=await bridge.writeText(text,valid);if(success!==false&&valid()&&key==='x')this.insert('');}}catch(error){if(valid())this.options.notify(String(error),true);}}
  private contextMenu:HTMLElement|undefined;
  private menuPosition:MenuPosition|undefined;
  private outside=(event:PointerEvent)=>{if(!this.contextMenu?.contains(event.target as Node))this.closeMenu();};
  private menu=(event:MouseEvent)=>{if(this.find.contains(event.target as Node))return;event.preventDefault();event.stopPropagation();this.showMenu(event.clientX,event.clientY);};
  private closeMenu=()=>{const menu=this.contextMenu,position=this.menuPosition;this.contextMenu=undefined;this.menuPosition=undefined;position?.dispose();menu?.removeEventListener('keydown',this.key,true);menu?.remove();};
  private showMenu(x?:number,y?:number){
    this.closeMenu();if(this.disposed||!this.visible)return;this.focus();
    const host=this.options.host,bounds=host.getBoundingClientRect(),menu=document.createElement('div');
    menu.className='sd-menu file-editor-menu';menu.dataset.textMenu='custom';menu.setAttribute('role','menu');menu.setAttribute('aria-label',t('menu.label'));
    const list=document.createElement('div');list.className='sd-menu-list';menu.append(list);
    for(const [label,key]of [['action.cut','x'],['action.copy','c'],['action.paste','v'],['action.all','all']]){const button=this.button(label,()=>{this.closeMenu();this.focus();if(key==='all')this.editor.setSelection(this.model.getFullModelRange());else void this.clipboard(key);});button.setAttribute('role','menuitem');button.disabled=(key==='x'||key==='v')&&this.editor.getOption(monaco.editor.EditorOption.readOnly);list.append(button);}
    menu.addEventListener('keydown',this.key,true);document.body.append(menu);this.contextMenu=menu;
    const position=window.SoDeckMenuPosition.attachMenuPosition(menu,{x:x??bounds.left+40,y:y??bounds.top+40,contextElement:host},{isValid:()=>this.contextMenu===menu&&!this.disposed&&this.visible,onInvalid:()=>{if(this.contextMenu===menu)this.closeMenu();}});
    if(this.contextMenu!==menu){position.dispose();return;}this.menuPosition=position;
    void position.ready.then(ready=>{if(ready&&this.contextMenu===menu&&this.menuPosition===position&&!this.disposed&&this.visible)menu.querySelector<HTMLButtonElement>('button:not(:disabled)')?.focus();});
  }
  dispose(){if(this.disposed)return;this.disposed=true;this.pendingState=undefined;this.pendingViewState=undefined;clearTimeout(this.timer);this.observer.disconnect();this.contrast.removeEventListener('change',this.contrastChanged);delete this.options.host.dataset.scrollRail;this.closeMenu();document.removeEventListener('pointerdown',this.outside,true);window.removeEventListener('blur',this.closeMenu);this.options.host.removeEventListener('keydown',this.key,true);this.options.host.removeEventListener('contextmenu',this.menu);this.options.host.removeEventListener('paste',this.paste,true);this.options.host.removeEventListener('copy',this.copy,true);this.options.host.removeEventListener('cut',this.cut,true);this.disposables.forEach(d=>d.dispose());this.decorations.clear();this.editor.dispose();this.model.dispose();workers.forEach(worker=>worker.terminate());workers.clear();}
}
