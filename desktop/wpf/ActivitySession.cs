using System;
using System.Threading.Tasks;

namespace Firem {
    public sealed class ActivityEntry {
        public string id,kind,status,operation,directory,scope,label,planId,snapshotId,checkpoint,ruleId,note,trigger;
        public long created;
        public long? jobId,started,finished,expiresAt;
    }
    public sealed class ResourceItem {
        public string directory,scope;
        public long bytes;
        public bool configChanged;
    }
    public sealed class ImageStats {
        public int fileCount,packageCount;
        public bool present;
        public long bytes;
    }
    public sealed class ImageDiff {
        public ImageStats from,to;
        public Diff[] packages,files,config;
    }
    public sealed class OperationPreview {
        public string planId,target,operation,snapshotId,profileId,project;
        public long? expiresAt;
        public ImageDiff diff;
        public ResourceItem[] items;
    }
    public sealed class OperationOutcome {
        public string planId,status,checkpoint,inspectionWarning;
        public Result inspection;
    }

    internal interface IActivityService {
        Task<QueryPage<ActivityEntry>> List(string kind,int offset);
        Task<OperationPreview> Review(ActivityEntry entry);
        Task<OperationOutcome> Decide(ActivityEntry entry,bool approve);
        Task Cancel(ActivityEntry entry);
        Task<OperationOutcome> Reconcile(ActivityEntry entry);
    }
    internal sealed class ActivityService : IActivityService {
        readonly Service service;
        readonly string id;
        public ActivityService(Service service,string id) {this.service=service; this.id=id;}
        public Task<QueryPage<ActivityEntry>> List(string kind,int offset) {
            return service.Query<QueryPage<ActivityEntry>>("activity",new {id,kind,page=new {offset,limit=ActivitySession.Size}});
        }
        public Task<OperationPreview> Review(ActivityEntry entry) {
            return service.Query<OperationPreview>(entry.kind,new {action="review",id,entry.directory,entry.scope,entry.planId});
        }
        public Task<OperationOutcome> Decide(ActivityEntry entry,bool approve) {
            return service.Query<OperationOutcome>(entry.kind,new {action="decide",id,entry.directory,entry.scope,
                entry.planId,approve,includeInspection=true,summaryOnly=true});
        }
        public Task<OperationOutcome> Reconcile(ActivityEntry entry) {
            return service.Query<OperationOutcome>(entry.kind,new {action="reconcile",id,entry.planId,confirm=true});
        }
        public async Task Cancel(ActivityEntry entry) {
            await service.Query<object>("automation",new {action="cancel",id,entry.jobId,entry.ruleId});
        }
    }

    // Read replies are scoped to a single page. Consume authorization before
    // dispatching a write, even if the connection fails after submission.
    internal sealed class ActivitySession : IDisposable {
        public const int Size=20;
        readonly IActivityService service;
        readonly string project;
        int generation;
        bool disposed,confirming;
        public QueryPage<ActivityEntry> Page {get;private set;}
        public ActivityEntry Selected {get;private set;}
        public OperationPreview Preview {get;private set;}
        public string Kind {get;private set;}
        public ActivitySession(string project,IActivityService service) {
            this.service=service; this.project=project;
        }
        void Reset() {generation++; confirming=false; Selected=null; Preview=null;}
        public async Task Load(string kind,int offset) {
            if(disposed) throw new ObjectDisposedException("ActivitySession");
            Reset();
            int ticket=generation;
            var result=await service.List(kind,offset);
            if(generation!=ticket) return;
            Page=result; Kind=kind;
        }
        public async Task Open(ActivityEntry entry) {
            Reset();
            if(disposed || Page==null || entry==null || entry.id!=project || Array.IndexOf(Page.items,entry)<0)
                throw new InvalidOperationException("记录已失效，请刷新。");
            Selected=entry;
            if(entry.status!="pending" || (entry.kind!="snapshot" && entry.kind!="resources")) return;
            int ticket=generation;
            var result=await service.Review(entry);
            if(generation!=ticket) return;
            if(String.IsNullOrEmpty(entry.planId) || result.planId!=entry.planId ||
                (entry.kind=="snapshot" ? result.snapshotId!=entry.snapshotId || result.diff==null :
                  result.operation!=entry.operation || result.items==null || result.items.Length==0))
                throw new InvalidOperationException("计划与当前记录不一致，请刷新。");
            Preview=result;
        }
        public void Confirm(bool value) {
            confirming=value && Preview!=null;
        }
        public async Task<OperationOutcome> Decide(bool approve) {
            var entry=Selected;
            if(entry==null || Preview==null || entry.planId!=Preview.planId || (approve && !confirming))
                throw new InvalidOperationException("请先复核待审批计划。");
            Reset(); Page=null;
            var result=await service.Decide(entry,approve);
            var expected=!approve ? "rejected" : entry.kind=="snapshot" ? "restored" : entry.operation;
            if(result.status!=expected || result.planId!=entry.planId) throw new InvalidOperationException("操作状态需要核对，请刷新记录。");
            return result;
        }
        public async Task Reconcile() {
            var entry=Selected;
            if(entry==null || entry.status!="applying" || String.IsNullOrEmpty(entry.planId) ||
               (entry.kind!="snapshot" && entry.kind!="resources"))
                throw new InvalidOperationException("请先选择执行中的计划。");
            Reset(); Page=null;
            var result=await service.Reconcile(entry);
            if(result.planId!=entry.planId || result.status!="interrupted")
                throw new InvalidOperationException("请刷新并核对操作状态。");
        }
        public Task Cancel() {
            var entry=Selected;
            if(entry==null || entry.kind!="automation" || entry.status!="queued" || !entry.jobId.HasValue)
                throw new InvalidOperationException("仅可取消排队中的任务。");
            Reset(); Page=null;
            return service.Cancel(entry);
        }
        public void Dispose() {disposed=true; Reset(); Page=null;}
    }
}
