using System;
using System.Threading.Tasks;

namespace Firem {
    public sealed class AccessEntry {
        public string clientId,label,operation,planId,model,status;
        public long created;
        public long? expiresAt,tokens;
        public bool source,dependencies;
        public int level;
    }
    public sealed class AIUsage {
        public string provider,model;
        public int level,dailyLimit,used,remaining,pending;
    }
    public sealed class Grants { public int active,diagnostics; }
    public sealed class BackgroundStatus {
        public string mode,state,warning;
        public long? heartbeat,nextDue;
        public bool configured,watching;
        public int queued,running,failed;
    }
    public sealed class MaintenanceStatus {
        public string version,platform;
        public int projects,sleeping;
        public bool canExport,emptyTarget,canImportRules,testKey,verificationConfigured;
    }
    public sealed class WorkspaceStatus {
        public string id;
        public AIUsage ai;
        public Grants mcp;
        public BackgroundStatus background;
        public MaintenanceStatus maintenance;
    }
    public sealed class FileReport {
        public string version,relation,platform,filename,package;
        public long size;
        public bool testKey,requiresPreview;
        public int projects,components,rules;
    }

    internal interface IAccessService {
        Task<WorkspaceStatus> Status();
        Task<QueryPage<AccessEntry>> List(string kind,int offset);
        Task<Result> Revoke(string client);
        Task<Result> Reject(string plan);
        Task<FileReport> InspectFile(string path,bool backup);
    }

    internal sealed class AccessService : IAccessService {
        readonly Service service;
        readonly string id;
        public AccessService(Service service,string id) {this.service=service; this.id=id;}
        public Task<WorkspaceStatus> Status() {
            return service.Query<WorkspaceStatus>("workspaceStatus",new {id});
        }
        public Task<QueryPage<AccessEntry>> List(string kind,int offset) {
            return service.Query<QueryPage<AccessEntry>>("accessLog",new {kind,id,page=new {offset,limit=AccessSession.Size}});
        }
        public Task<Result> Revoke(string client) {
            return service.Call("mcp",new {action="revokeProject",id,clientId=client,confirm=true});
        }
        public Task<Result> Reject(string plan) {
            return service.Call("ai",new {action="decide",id,planId=plan,approve=false});
        }
        public Task<FileReport> InspectFile(string path,bool backup) {
            return service.Query<FileReport>("maintenance",new {op=backup ? "inspectBackup" : "verify",path});
        }
    }

    internal sealed class AccessSession : IDisposable {
        public const int Size=20;
        readonly IAccessService service;
        int generation;
        bool closed;
        string pending;
        public WorkspaceStatus Status {get;private set;}
        public string Kind {get;private set;}
        public QueryPage<AccessEntry> Page {get;private set;}
        public AccessSession(IAccessService service) {this.service=service;}
        void Reset() {
            generation++;
            pending=null; Page=null; Status=null;
        }
        public async Task Load(string kind,int offset) {
            if(closed) throw new ObjectDisposedException("AccessSession");
            Reset();
            int ticket=generation;
            Kind=kind;
            if(kind==null) {
                var result=await service.Status();
                if(ticket==generation) Status=result;
            } else {
                var result=await service.List(kind,offset);
                if(ticket==generation) Page=result;
            }
        }
        public bool CanChange(AccessEntry entry) {
            return Page!=null && entry!=null && Array.IndexOf(Page.items,entry)>=0 &&
                ((Kind=="ai" && entry.status=="pending" && !String.IsNullOrEmpty(entry.planId)) ||
                 (Kind=="grants" && entry.status=="active" && !String.IsNullOrEmpty(entry.clientId)));
        }
        public void Select(AccessEntry entry) {
            pending=null;
            if(!CanChange(entry)) throw new InvalidOperationException("此记录无法操作，请刷新。");
            pending=Kind=="ai" ? entry.planId : entry.clientId;
        }
        public void Cancel() {pending=null;}
        public async Task Submit() {
            if(pending==null) throw new InvalidOperationException("请先选择当前项目的记录。");
            var selected=pending;
            bool reject=Kind=="ai";
            Reset();
            var result=reject ? await service.Reject(selected) : await service.Revoke(selected);
            if(result.status!=(reject ? "rejected" : "revoked"))
                throw new InvalidOperationException("返回状态异常，请刷新核对。");
        }
        public Task<FileReport> InspectFile(string path,bool backup) {
            if(Status==null) throw new InvalidOperationException("请刷新工作区状态。");
            return service.InspectFile(path,backup);
        }
        public void Dispose() {closed=true; Reset();}
    }
}
