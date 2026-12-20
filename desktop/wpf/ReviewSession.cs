using System;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;

namespace Firem {
    // Bind approval to the exact preview. A lost reply must never enable a second dispatch.
    internal sealed class ReviewSession<T> where T:class {
        Func<bool,Task<T>> dispatch;
        readonly bool source;
        internal ReviewSession(Func<bool,Task<T>> send,bool source=false) {
            dispatch=send; this.source=source;
        }
        public void Invalidate() { Interlocked.Exchange(ref dispatch,null); }
        public Task<T> Submit(bool approve,bool consent=false) {
            if(approve && source && !consent) throw new InvalidOperationException("请先核对源码并明确授权");
            var send=Interlocked.Exchange(ref dispatch,null);
            if(send==null) throw new InvalidOperationException("请重新预览并核对内容");
            return send(approve);
        }
    }
    internal sealed class MigrationService {
        readonly Service service;
        readonly string path;
        readonly Dictionary<string,string> mapping;
        readonly bool copy,rules;
        internal MigrationService(Service service,string path,Dictionary<string,string> mapping,bool copy,bool rules) {
            this.service=service; this.path=path; this.copy=copy; this.rules=rules;
            this.mapping=new Dictionary<string,string>(mapping);
        }
        public Task<Migration> Preview() {
            return service.Query<Migration>("maintenance",new {op="preview",path,mapping,copy,rules});
        }
        public ReviewSession<Migration> Bind(Migration result) {
            return new ReviewSession<Migration>(approve=>{
                if(!approve || result.blocked || String.IsNullOrEmpty(result.token)) throw new InvalidOperationException("请重新预览");
                return service.Query<Migration>("maintenance",new {op="apply",path,mapping,copy,rules,result.token,confirm=true});
            });
        }
    }
    public sealed class MigrationRow { public string source,target,id; public string[] errors,components; }
    public sealed class Migration { public MigrationRow[] rows; public string token; public bool blocked; public int rules; }
}
