using System;
using System.Collections.Generic;
using System.Threading.Tasks;
using Firem;

internal sealed class DependencyBrowserTests : IDependencyQueries {
    readonly List<TaskCompletionSource<QueryPage<Package>>> pages=new List<TaskCompletionSource<QueryPage<Package>>>();
    readonly TaskCompletionSource<QueryPage<Diagnostic>> diagnostics=new TaskCompletionSource<QueryPage<Diagnostic>>();
    readonly TaskCompletionSource<Introduction> path=new TaskCompletionSource<Introduction>();
    readonly TaskCompletionSource<bool> started=new TaskCompletionSource<bool>();
    public Task<QueryPage<Package>> Packages(string query,string mode,int offset) {
        var t=new TaskCompletionSource<QueryPage<Package>>();
        pages.Add(t);
        return t.Task;
    }
    public Task<QueryPage<Diagnostic>> Diagnostics(int offset) {return diagnostics.Task;}
    public Task<Introduction> Path(string name) {started.SetResult(true); return path.Task;}
    static void Check(bool ok) {
        if(!ok) throw new Exception("Unexpected dependency browser update");
    }
    async Task Verify() {
        int changes=0, errors=0, paths=0, reports=0;
        var browser=new DependencyBrowser(this,p=>changes++,d=>reports++,p=>paths++,e=>errors++);
        var old=browser.Filter("a",0,false);
        var superseded=browser.Filter("ab",0,true);
        var current=browser.Filter("abc",1,false);
        pages[1].SetResult(new QueryPage<Package>());
        pages[0].SetException(new InvalidOperationException("stale"));
        await Task.WhenAll(old,current,superseded);
        Check(changes==1 && pages.Count==2 && errors==0);

        var previous=browser.LoadPackages(60);
        var latest=browser.LoadPackages(120);
        pages[3].SetResult(new QueryPage<Package>{offset=120});
        pages[2].SetResult(new QueryPage<Package>{offset=60});
        await Task.WhenAll(previous,latest);
        Check(browser.PackageOffset==120 && changes==2);
        var selected=browser.Select(new Package{name="leaf"});
        await started.Task;
        await browser.Select(null);
        path.SetResult(new Introduction());
        await selected;
        Check(paths==0);

        var failed=browser.LoadPackages(180);
        pages[4].SetException(new InvalidOperationException("active"));
        await failed;
        Check(errors==1 && browser.PackageOffset==120);
        var loading=browser.LoadDiagnostics(0);
        var pending=browser.Filter("",0,false);
        browser.Dispose();
        diagnostics.SetResult(new QueryPage<Diagnostic>());
        pages[5].SetResult(new QueryPage<Package>());
        await Task.WhenAll(loading,pending);
        Check(changes==2 && errors==1 && reports==0);
    }
    public static void Main(string[] args) {
        ReviewSessionTests.Verify();
        if(args.Length==3) AccessSessionTests.VerifyFiles(args[0],args[1],args[2]).GetAwaiter().GetResult();
        if(!new AccessSessionTests().Verify().Wait(5000)) throw new TimeoutException();
        if(!new ActivitySessionTests().Verify().Wait(5000)) throw new TimeoutException();
        if(!new DependencyBrowserTests().Verify().Wait(5000)) throw new TimeoutException();
        Console.WriteLine("Dependency browser debounce, paging, stale success/error, path and disposal passed");
    }
}
