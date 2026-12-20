using System;
using System.Threading.Tasks;

namespace Firem {
    public sealed class QueryPage<T> {
        public int total, offset;
        public int? nextOffset;
        public T[] items;
    }
    public sealed class Introduction {
        public string[] path;
        public bool truncated;
    }

    internal interface IDependencyQueries {
        Task<QueryPage<Package>> Packages(string query,string mode,int offset);
        Task<QueryPage<Diagnostic>> Diagnostics(int offset);
        Task<Introduction> Path(string name);
    }

    // Capture the project and environment together. Never use a selection that
    // may have changed between a keystroke and a delayed RPC.
    internal sealed class DependencyQueries : IDependencyQueries {
        readonly Service service;
        readonly string id,directory,scope;
        public DependencyQueries(Service service,string id,RuntimeIndex env) {
            this.service=service;
            this.id=id;
            directory=env.directory;
            scope=env.runtime.scope ?? "";
        }
        public Task<QueryPage<Package>> Packages(string query,string mode,int offset) {
            return service.Query<QueryPage<Package>>("dependencySearch",new {
                id, query,filter=new {directory,scope,mode},page=new {offset,limit=DependencyBrowser.Size}
            });
        }
        public Task<QueryPage<Diagnostic>> Diagnostics(int offset) {
            return service.Query<QueryPage<Diagnostic>>("diagnostics",new {
                target=new {id,directory,scope},page=new {offset,limit=DependencyBrowser.Size}
            });
        }
        public Task<Introduction> Path(string name) {
            return service.Query<Introduction>("dependencyPath",new {target=new {id,directory,scope},name});
        }
    }

    // UI-independent state for one active environment. Each request channel
    // invalidates only its own earlier replies, including late errors.
    internal sealed class DependencyBrowser : IDisposable {
        internal const int Size=60;
        static readonly string[] modes={"all","different","direct","installed","unknown"};
        readonly IDependencyQueries queries;
        readonly Action<QueryPage<Package>> packages;
        readonly Action<QueryPage<Diagnostic>> diagnostics;
        readonly Action<Introduction> path;
        readonly Action<string> error;
        int pageTicket,diagnosticTicket,pathTicket;
        string query="";
        int mode;
        public int PackageOffset {get;private set;}
        public int DiagnosticOffset {get;private set;}

        public DependencyBrowser(IDependencyQueries queries,Action<QueryPage<Package>> packages,
            Action<QueryPage<Diagnostic>> diagnostics,Action<Introduction> path,Action<string> error) {
            this.queries=queries;
            this.packages=packages;
            this.diagnostics=diagnostics;
            this.path=path;
            this.error=error;
        }
        public Task Filter(string text,int filter,bool delay) {
            query=text.Trim();
            mode=filter;
            return LoadPackages(0,delay);
        }
        public async Task LoadPackages(int offset,bool delay=false) {
            int ticket=++pageTicket;
            pathTicket++;
            try {
                if(delay) await Task.Delay(160);
                if(ticket!=pageTicket) return;
                var page=await queries.Packages(query,modes[mode],offset);
                if(ticket!=pageTicket) return;
                PackageOffset=page.offset;
                packages(page);
            } catch(Exception e) {if(ticket==pageTicket) error(e.Message);}
        }
        public async Task LoadDiagnostics(int offset) {
            int ticket=++diagnosticTicket;
            try {
                var page=await queries.Diagnostics(offset);
                if(ticket!=diagnosticTicket) return;
                DiagnosticOffset=page.offset;
                diagnostics(page);
            } catch(Exception e) {if(ticket==diagnosticTicket) error(e.Message);}
        }
        public async Task Select(Package package) {
            int ticket=++pathTicket;
            if(package==null || package.declared!=null) return;
            try {
                await Task.Delay(90);
                if(ticket!=pathTicket) return;
                var result=await queries.Path(package.name);
                if(ticket==pathTicket) path(result);
            } catch(Exception e) {if(ticket==pathTicket) error(e.Message);}
        }
        public void Dispose() {
            pageTicket++; diagnosticTicket++; pathTicket++;
        }
    }
}
