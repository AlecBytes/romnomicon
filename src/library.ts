import { ChangeDetectorRef, Component, EventEmitter, inject, Input, OnInit, Output } from '@angular/core';
import { Channel, invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
interface RecordRow { files:{path:string;hashes:{size:number;sha256:string}}[]; id:string; path:string; sources:string[]; available:boolean; status:string; evidence:string; hashes:{size:number; sha256:string; sha1:string; md5:string; crc:string}; }
interface Status { recoverable:boolean; retry:string[]; binding:{root:string;id:string}|null; online:boolean; message:string; records:RecordRow[]; scanned:number; }
interface Item { source:string; path:string; system:string; status:string; duplicate:boolean; parts:{path:string;hashes:{size:number};existing:boolean}[]; artwork:{source:string;kind:string;size:number}[]; }
interface Plan { id:string; items:Item[]; issues:string[]; unmapped:string[]; bytes:number; largest:number; free:number; }
@Component({selector:'managed-library',templateUrl:'./library.html'})
export class ManagedLibrary implements OnInit {
  @Input() systems:[string,string,string[]][]=[];
  @Input() preferred:string|null=null;
  @Input() source:string|null=null;
  @Output() changed=new EventEmitter<void>();
  @Output() activity=new EventEmitter<string>();
  private cd=inject(ChangeDetectorRef);
  status:Status|null=null;
  selection=new Set<number>();
  roots:string[]=[];
  plan:Plan|null=null;
  location:{folder:string;create:boolean}|null=null;
  busy=''; current=''; error=''; notes:string[]=[]; art=false;
  query=''; system=''; identification=''; datSystem=''; rebuildReview=false;
  get groups(){return [...new Set(this.plan?.items.map(i=>i.system))];}
  get visible(){return (this.status?.records??[]).filter(r=>(!this.system||r.path.startsWith(this.system+'/'))&&(!this.identification||r.status===this.identification)&&r.path.toLowerCase().includes(this.query.toLowerCase()));}
  get identifiers(){return [...new Set(this.status?.records.map(r=>r.status))];}
  get required(){const unique=new Map<string,number>();for(const i of this.selection){for(const f of this.plan!.items[i].parts){if(!f.existing)unique.set(f.path,f.hashes.size)}}return [...unique.values()].reduce((a,b)=>a+b,0)+[...this.selection].reduce((sum,i)=>sum+this.plan!.items[i].artwork.reduce((n,a)=>n+a.size,0),0);}
  size(n:number){return n.toLocaleString()+' bytes';}
  date(n:number){return n?new Date(n*1000).toLocaleString():'Never';}
  async ngOnInit(){if(this.source)this.roots=[this.source];await this.run('Opening library',()=>this.refresh());}
  async refresh(){this.status=await invoke<Status>('library_status');}
  async run(label:string,task:()=>Promise<void>){
    if(this.busy)return;this.busy=label;this.current='';this.error='';this.notes=[];this.activity.emit(label);
    try{await task();}catch(e){this.error=String(e);}finally{this.busy='';this.activity.emit('');this.cd.markForCheck();}
  }
  channel(){const c=new Channel<string>();c.onmessage=p=>{this.current=p;this.cd.markForCheck();};return c;}
  async choose(create:boolean){await this.run('Choosing library',async()=>{const folder=await open({directory:true,multiple:false,title:create?'Select an empty library directory':'Open an existing managed library'});if(folder)this.location={folder,create};});}
  activate(){const location=this.location;if(!location)return;return this.run('Opening library',async()=>{await invoke('activate_library',location);this.location=null;this.plan=null;this.roots=[];await this.refresh();this.changed.emit();});}
  addSources(){return this.run('Choosing source folders',async()=>{const roots=await open({directory:true,multiple:true,title:'Choose ROM source folders'});if(roots){this.roots=[...new Set([...this.roots,...roots])];this.plan=null;}});}
  preview(){return this.run('Scanning and identifying',async()=>{this.plan=null;this.selection.clear();this.plan=await invoke<Plan>('preview_library_import',{roots:this.roots,art:this.art,progress:this.channel()});const preferred=this.preferred?.replaceAll('\\','/').toLowerCase();
    this.plan.items.forEach((v,i)=>{if(preferred?v.source.replaceAll('\\','/').toLowerCase().endsWith('/'+preferred):v.status==='identified')this.selection.add(i);});});}
  select(i:number,on:boolean){if(on)this.selection.add(i);else this.selection.delete(i);}
  group(system:string,on:boolean){this.plan?.items.forEach((v,i)=>{if(v.system===system)this.select(i,on);});}
  commit(){return this.run('Importing reviewed files',async()=>{try{const r=await invoke<{imported:number;duplicates:number;issues:string[]}>('execute_library_import',{id:this.plan!.id,selected:[...this.selection],progress:this.channel()});this.notes=[r.imported+' imported, '+r.duplicates+' duplicates.',...r.issues];this.plan=null;this.selection.clear();}finally{await this.refresh();this.changed.emit();}});}
  async mapping(folder:string,value:string){if(!value)return;await this.run('Saving system mapping',async()=>{await invoke('save_folder_mapping',{folder,system:value==='ignore'?null:value});this.plan=null;this.notes=['Mapping saved. Scan the sources again.'];});}
  maintenance(action:string){return this.run('Library '+action,async()=>{let file:string|null=null;if(action==='dat'){file=await open({multiple:false,filters:[{name:'ROM metadata',extensions:['dat','xml']}]});if(!file)return;}
    this.plan=null;this.rebuildReview=false;this.notes=await invoke<string[]>('library_maintenance',{action,system:this.datSystem,file,progress:this.channel()});await this.refresh();this.changed.emit();if(!this.notes.length)this.notes=['Completed.'];});}
  cancel(){void invoke('cancel_library_job');}
}

