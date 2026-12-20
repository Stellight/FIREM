using System;
using System.Threading.Tasks;
using Firem;

internal sealed class ActivitySessionTests : IActivityService {
    readonly ActivityEntry plan=new ActivityEntry{id="A",kind="resources",operation="clean",planId="P",status="pending"};
    readonly ActivityEntry job=new ActivityEntry{id="A",kind="automation",jobId=3,status="queued"};
    TaskCompletionSource<OperationPreview> response;
    int commands;
    public Task<QueryPage<ActivityEntry>> List(string kind,int offset) {
        return Task.FromResult(new QueryPage<ActivityEntry>{items=new[]{plan,job}});
    }
    public Task<OperationPreview> Review(ActivityEntry entry) {
        response=new TaskCompletionSource<OperationPreview>();
        return response.Task;
    }
    public Task<OperationOutcome> Decide(ActivityEntry entry,bool approve) {
        commands++;
        return Task.FromResult(new OperationOutcome{status="clean",planId=entry.planId});
    }
    public Task<OperationOutcome> Reconcile(ActivityEntry entry) {
        commands++;
        return Task.FromResult(new OperationOutcome{planId=entry.planId,status="interrupted"});
    }
    public Task Cancel(ActivityEntry entry) {commands++; return Task.FromResult(true);}
    static void Check(bool ok) {if(!ok) throw new Exception("Activity state error");}
    static async Task Denied(Func<Task> action) {
        try {await action();} catch(InvalidOperationException) {return;}
        throw new Exception("Expected denial");
    }
    public async Task Verify() {
        var session=new ActivitySession("A",this);
        await session.Load(null,0);
        await Denied(()=>session.Open(new ActivityEntry{id="B",kind="snapshot"}));
        await Denied(()=>session.Decide(true));
        var stale=session.Open(plan);
        await session.Load(null,0);
        response.SetResult(new OperationPreview{planId="P",operation="clean",items=new[]{new ResourceItem()}});
        await stale;
        Check(session.Preview==null);
        await Denied(()=>session.Decide(true));
        var mismatch=session.Open(plan);
        response.SetResult(new OperationPreview{planId="wrong",operation="clean",items=new[]{new ResourceItem()}});
        await Denied(()=>mismatch);
        await Denied(()=>session.Decide(true));
        var valid=session.Open(plan);
        response.SetResult(new OperationPreview{planId="P",operation="clean",items=new[]{new ResourceItem()}});
        await valid;
        await Denied(()=>session.Decide(true));
        session.Confirm(true);
        session.Confirm(false);
        await Denied(()=>session.Decide(true));
        session.Confirm(true);
        await session.Decide(true);
        await Denied(()=>session.Decide(true));
        await session.Load("automation",0);
        await session.Open(job);
        await Denied(()=>session.Decide(false));
        await session.Cancel();
        await Denied(()=>session.Cancel());
        await session.Load("resources",0);
        await Denied(()=>session.Reconcile());
        plan.status="applying";
        await session.Open(plan);
        await Denied(()=>session.Decide(true));
        await session.Reconcile();
        await Denied(()=>session.Reconcile());
        Check(commands==3);
        session.Dispose();
        Console.WriteLine("Activity project scope, stale reply, token binding, single submission and job cancellation passed");
    }
}
