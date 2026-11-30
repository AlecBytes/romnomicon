import { ChangeDetectorRef, Component, EventEmitter, inject, Input, OnInit, Output } from '@angular/core';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import {
  LibraryProgress, LibraryStatus, ProgressTracker, STATUS, SystemOption,
  formatDate, gigabytes, statusHelp, statusLabel, systemName,
} from './library-shared';

interface Item { source:string; path:string; system:string; status:string; duplicate:boolean; detected:string; parts:{path:string;hashes:{size:number};existing:boolean}[]; artwork:{source:string;kind:string;size:number}[]; }
interface Plan { id:string; items:Item[]; issues:string[]; unmapped:string[]; bytes:number; largest:number; free:number; datasets:Record<string,string>; }
interface DeletePreview { root:string; rom_files:number; metadata_files:number; bytes:number; kept:string[]; token:string; }
interface ReviewGroup { id:string; name:string; dat:string|null; indices:number[]; counts:Partial<Record<string,number>>; duplicates:number; }
interface ResultRow { id:string; name:string; selected:number; copied:number; duplicates:number; failed:number; }
interface ImportResults { imported:number; duplicates:number; failed:string[]; notes:string[]; systems:ResultRow[]; }
interface LibraryLocation { root: string; volume: string; }
interface CreateLocation {
  kind: 'create';
  parent: string;
  name: string;
  preview: LibraryLocation | null;
  error: string;
}
const DEFAULT_LIBRARY_FOLDER = 'ROMnomicon-Library';

/** Setup page: library location, the reviewed import flow and its results. */
@Component({selector:'managed-library',imports:[LibraryProgress],templateUrl:'./library.html'})
export class ManagedLibrary implements OnInit {
  @Input() systems:SystemOption[]=[];
  @Input() preferred:string|null=null;
  @Input() source:string|null=null;
  @Output() changed=new EventEmitter<void>();
  @Output() activity=new EventEmitter<string>();
  /** Open the Library page, optionally on a system. */
  @Output() openLibrary=new EventEmitter<string|null>();
  private cd=inject(ChangeDetectorRef);
  readonly tracker=new ProgressTracker();
  status:LibraryStatus|null=null;
  selection=new Set<number>();
  roots:string[]=[];
  plan:Plan|null=null;
  results:ImportResults|null=null;
  location: CreateLocation | { kind: 'open'; folder: string } | null = null;
  busy=''; error=''; notes:string[]=[]; art=false; rebuildReview=false;
  review:ReviewGroup[]=[];
  /** Import stepper position; `view` falls back when the step's data is gone. */
  stage:'sources'|'review'|'done'='sources';
  get view(){return this.stage==='done'&&this.results?'done':this.stage==='review'&&this.plan?'review':'sources';}
  get importBusy(){return this.busy==='Scanning and identifying'||this.busy==='Importing reviewed files'||this.busy==='Saving system mapping';}
  adjusting:string|null=null; adjustQuery=''; adjustStatus='';
  get adjustGroup(){return this.review.find(g=>g.id===this.adjusting)??null;}
  adjustItems(g:ReviewGroup){const q=this.adjustQuery.trim().toLowerCase();return g.indices.filter(i=>{const item=this.plan!.items[i];return (!q||item.path.toLowerCase().includes(q))&&(!this.adjustStatus||item.status===this.adjustStatus);});}
  toggleAdjust(id:string){this.adjusting=this.adjusting===id?null:id;this.adjustQuery='';this.adjustStatus='';
    // Put the keyboard in the opened list's search box once it renders.
    if(this.adjusting)setTimeout(()=>document.getElementById('adjust-search-'+id)?.focus());}
  selectShown(on:boolean){const g=this.adjustGroup;if(g)this.adjustItems(g).forEach(i=>this.select(i,on));}
  removeSource(i:number){this.roots.splice(i,1);this.plan=null;}
  setArt(on:boolean){this.art=on;this.plan=null;}
  readonly statuses=Object.entries(STATUS).map(([id,s])=>({id,...s}));
  statusLabel=statusLabel; statusHelp=statusHelp; gigabytes=gigabytes; date=formatDate;
  name(id:string){return systemName(this.systems,id);}
  buildReview(p:Plan){
    const groups=new Map<string,ReviewGroup>();
    p.items.forEach((item,i)=>{let g=groups.get(item.system);if(!g){g={id:item.system,name:this.name(item.system),dat:p.datasets?.[item.system]??null,indices:[],counts:{},duplicates:0};groups.set(item.system,g);}
      g.indices.push(i);g.counts[item.status]=(g.counts[item.status]??0)+1;if(item.duplicate)g.duplicates++;});
    this.review=[...groups.values()].sort((a,b)=>a.name.localeCompare(b.name));
  }
  picked(g:ReviewGroup){return g.indices.filter(i=>this.selection.has(i)).length;}
  count(g:ReviewGroup,status:string){return g.counts[status]??0;}
  get selectedTotal(){return this.selection.size;}
  get required(){const unique=new Map<string,number>();for(const i of this.selection){for(const f of this.plan!.items[i].parts){if(!f.existing)unique.set(f.path,f.hashes.size)}}return [...unique.values()].reduce((a,b)=>a+b,0)+[...this.selection].reduce((sum,i)=>sum+this.plan!.items[i].artwork.reduce((n,a)=>n+a.size,0),0);}
  size(n:number){return n.toLocaleString()+' bytes';}
  get hasRoms(){return !!this.status?.records.length;}
  async ngOnInit(){if(this.source)this.roots=[this.source];await this.run('Opening library',()=>this.refresh());}
  async refresh(){this.status=await invoke<LibraryStatus>('library_status');}
  async run(label:string,task:()=>Promise<void>){
    if(this.busy)return;this.busy=label;this.tracker.reset();this.error='';this.notes=[];this.activity.emit(label);
    try{await task();}catch(e){this.error=String(e);}finally{this.busy='';this.activity.emit('');this.cd.markForCheck();}
  }
  channel(){return this.tracker.channel(()=>this.cd.markForCheck());}
  async choose(create: boolean) {
    await this.run('Choosing library', async () => {
      const folder = await open({
        directory: true,
        multiple: false,
        title: create ? 'Choose where to create the library' : 'Open an existing managed library',
      });
      if (!folder) return;
      if (create) {
        const name = this.location?.kind === 'create' ? this.location.name : DEFAULT_LIBRARY_FOLDER;
        void this.updateLibraryLocation(folder, name);
      } else {
        this.location = { kind: 'open', folder };
      }
    });
  }
  async updateLibraryLocation(parent: string, name: string) {
    const location: CreateLocation = { kind: 'create', parent, name, preview: null, error: '' };
    this.location = location;
    this.error = '';
    try {
      const preview = await invoke<LibraryLocation>('preview_library_creation', { parent, name });
      if (this.location === location) location.preview = preview;
    } catch (e) {
      if (this.location === location) location.error = String(e);
    } finally {
      this.cd.markForCheck();
    }
  }
  cancelLocation() {
    this.location = null;
    this.error = '';
  }
  activate() {
    const location = this.location;
    if (!location || (location.kind === 'create' && (!location.preview || location.error))) return;
    return this.run(location.kind === 'create' ? 'Creating library' : 'Opening library', async () => {
      if (location.kind === 'create') {
        const { parent, name, preview } = location;
        try {
          await invoke('create_library', { parent, name, expected: preview });
        } catch (e) {
          location.error = String(e);
          return;
        }
      } else {
        await invoke('activate_library', { folder: location.folder });
      }
      this.location = null;
      this.plan = null;
      this.results = null;
      this.roots = [];
      await this.refresh();
      this.changed.emit();
    });
  }
  addSources(){return this.run('Choosing source folders',async()=>{const roots=await open({directory:true,multiple:true,title:'Choose ROM source folders'});if(roots){this.roots=[...new Set([...this.roots,...roots])];this.plan=null;}});}
  preview(){return this.run('Scanning and identifying',async()=>{this.plan=null;this.results=null;this.adjusting=null;this.selection.clear();this.plan=await invoke<Plan>('preview_library_import',{roots:this.roots,art:this.art,progress:this.channel()});this.buildReview(this.plan);const preferred=this.preferred?.replaceAll('\\','/').toLowerCase();
    this.plan.items.forEach((v,i)=>{if(preferred?v.source.replaceAll('\\','/').toLowerCase().endsWith('/'+preferred):v.status==='identified')this.selection.add(i);});this.stage='review';});}
  select(i:number,on:boolean){if(on)this.selection.add(i);else this.selection.delete(i);}
  group(g:ReviewGroup,on:boolean){g.indices.forEach(i=>this.select(i,on));}
  everything(on:boolean){this.review.forEach(g=>this.group(g,on));}
  commit(){
    const plan=this.plan;if(!plan)return;
    const chosen=[...this.selection].sort((a,b)=>a-b).map(i=>plan.items[i]);
    return this.run('Importing reviewed files',async()=>{try{
      const r=await invoke<{imported:number;duplicates:number;issues:string[]}>('execute_library_import',{id:plan.id,selected:[...this.selection],progress:this.channel()});
      this.results=this.summarize(chosen,r);this.plan=null;this.selection.clear();this.adjusting=null;this.stage='done';
    }finally{await this.refresh();this.changed.emit();}});
  }
  /** Per-system results. Item failures are reported as "<system>/<file>: reason";
   * other issues (for example artwork notes) are listed separately. */
  private summarize(chosen:Item[],r:{imported:number;duplicates:number;issues:string[]}):ImportResults{
    const paths=new Set(chosen.map(i=>i.path));
    const failed=r.issues.filter(x=>paths.has(x.slice(0,x.indexOf(': '))));
    const failedPaths=new Set(failed.map(x=>x.slice(0,x.indexOf(': '))));
    const rows=new Map<string,ResultRow>();
    for(const item of chosen){
      let row=rows.get(item.system);if(!row){row={id:item.system,name:this.name(item.system),selected:0,copied:0,duplicates:0,failed:0};rows.set(item.system,row);}
      row.selected++;
      if(failedPaths.has(item.path))row.failed++;else if(item.duplicate)row.duplicates++;else row.copied++;
    }
    return {imported:r.imported,duplicates:r.duplicates,failed,notes:r.issues.filter(x=>!failed.includes(x)),systems:[...rows.values()].sort((a,b)=>a.name.localeCompare(b.name))};
  }
  goToLibrary(){const first=this.results?.systems.find(s=>s.copied||s.duplicates);this.openLibrary.emit(first?.id??null);}
  importMore(){this.results=null;this.stage='sources';}
  /** Save a folder mapping, then rescan so the review reflects it. */
  async mapping(folder:string,value:string){if(!value)return;await this.run('Saving system mapping',async()=>{await invoke('save_folder_mapping',{folder,system:value==='ignore'?null:value});});if(!this.error)await this.preview();}
  rebuild(){return this.run('Rebuilding index',async()=>{
    this.plan=null;this.rebuildReview=false;this.notes=await invoke<string[]>('library_maintenance',{action:'rebuild',progress:this.channel()});await this.refresh();this.changed.emit();});}
  deletion:DeletePreview|null=null; deleteAcknowledged=false;
  reviewDelete(){return this.run('Checking what would be deleted',async()=>{this.deleteAcknowledged=false;this.plan=null;this.results=null;this.deletion=await invoke<DeletePreview>('library_delete_preview');});}
  confirmDelete(){const d=this.deletion;if(!d||!this.deleteAcknowledged)return;return this.run('Deleting library',async()=>{try{await invoke('delete_library',{token:d.token});this.notes=['Library deleted from '+d.root+'. Create or open a library to continue.'];this.roots=[];}finally{this.deletion=null;this.deleteAcknowledged=false;await this.refresh();this.changed.emit();}});}
  cancel(){void invoke('cancel_library_job');}
}
