using System;
using System.Collections.Generic;
using System.IO;
using System.Threading.Tasks;
using Firem;

internal sealed class AccessSessionTests : IAccessService {
    readonly AccessEntry grant=new AccessEntry {clientId="client",status="active"};
    readonly AccessEntry plan=new AccessEntry {planId="request",status="pending"};
    readonly TaskCompletionSource<WorkspaceStatus> late=new TaskCompletionSource<WorkspaceStatus>();
    int revoked,rejected;
    public Task<WorkspaceStatus> Status(){return late.Task;}
    public Task<QueryPage<AccessEntry>> List(string kind,int offset){
        return Task.FromResult(new QueryPage<AccessEntry>{items=new[]{kind=="ai" ? plan : grant}});
    }
    public Task<Result> Revoke(string client){
        Check(client=="client"); revoked++;
        return Task.FromResult(new Result{status="revoked"});
    }
    public Task<Result> Reject(string id){
        Check(id=="request"); rejected++;
        return Task.FromResult(new Result{status="rejected"});
    }
    public Task<FileReport> InspectFile(string path,bool backup){throw new Exception("Unexpected file read");}
    static void Check(bool ok){if(!ok) throw new Exception("Unexpected access state");}
    static async Task Denied(Func<Task> action){
        try {await action();} catch(InvalidOperationException){return;}
        throw new Exception("Expected denial");
    }
    // Optional isolated portable fixture, using the real RPC adapter without a window.
    public static async Task VerifyFiles(string project,string backup,string package){
        using(var service=new Service())
        using(var session=new AccessSession(new AccessService(service,project))) {
            await session.Load(null,0);
            Check(session.Status.id==project && session.Status.maintenance.canExport);
            var info=await session.InspectFile(backup,true);
            Check(info.projects==1 && info.components==1 && info.requiresPreview);
            var release=await session.InspectFile(package,false);
            Check(release.relation=="same" && release.package=="portable" && release.size>0);
            var dest=Path.Combine(Path.GetDirectoryName(backup),"migration-target");
            Directory.CreateDirectory(dest);
            File.WriteAllText(Path.Combine(dest,"package.json"),"{}");
            service.UseLibrary(dest,false);
            var mapping=new Dictionary<string,string>{{project,"."}};
            var original=new MigrationService(service,backup,mapping,false,false);
            var conflict=await original.Preview();
            Check(conflict.blocked);
            await Denied(()=>original.Bind(conflict).Submit(true));
            var copy=new MigrationService(service,backup,mapping,true,false);
            var preview=await copy.Preview();
            Check(!preview.blocked && preview.rows.Length==1);
            mapping[project]="changed";
            var review=copy.Bind(preview);
            var result=await review.Submit(true);
            Check(!result.blocked && result.rows[0].target==".");
            await Denied(()=>review.Submit(true));
            Check((await service.Call("library")).projects.Length==1);
            Console.WriteLine("Packaged migration conflict, frozen mapping, apply and replay denial passed");
        }
        Console.WriteLine("Packaged status, backup inspection and local update validation passed");
    }
    public async Task Verify(){
        var session=new AccessSession(this);
        var old=session.Load(null,0);
        await session.Load("grants",0);
        late.SetResult(new WorkspaceStatus());
        await old;
        Check(session.Status==null && session.CanChange(grant));
        Check(!session.CanChange(new AccessEntry{status="active",clientId="client"}));
        session.Select(grant);
        session.Cancel();
        await Denied(()=>session.Submit());
        session.Select(grant);
        await session.Load("mcp",0);
        Check(!session.CanChange(grant));
        await Denied(()=>session.Submit());
        await session.Load("grants",0);
        session.Select(grant);
        await session.Submit();
        await Denied(()=>session.Submit());
        await session.Load("ai",0);
        session.Select(plan);
        await session.Submit();
        Check(revoked==1 && rejected==1);
        await session.Load("ai",0);
        session.Select(plan);
        session.Dispose();
        await Denied(()=>session.Submit());
        await Denied(()=>session.InspectFile("x",true));
        Console.WriteLine("Access selection, stale reply, cancellation, single use and disposal passed");
    }
}
