using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace Firem {
    internal sealed partial class Shell {
        static readonly string[] filters={"全部依赖","仅看差异","直接声明","已安装","未验证"};
        static readonly Dictionary<string,string> reasons=new Dictionary<string,string> {
            {"runtime","运行时不符"},{"conflict","引入约束冲突"},{"lockConflict","锁定与声明冲突"},
            {"missing","本地缺失"},{"mismatch","声明不符"},{"lockMismatch","锁定不符"},{"unknown","未验证"}
        };
        sealed class Row {
            public string Name {get;set;}
            public Package Value;
            public string Declared {get{return Value.declared ?? "–";}}
            public string Locked {get{return Value.locked ?? "–";}}
            public string Installed {get{return Value.installed ?? "–";}}
            public string Label {get{string s; return states.TryGetValue(Value.status ?? "",out s) ? s : "未验证";}}
            public int Rank {get{return Different(Value) ? 0 : Value.status=="unknown" ? 1 : Value.declared!=null ? 2 : 3;}}
            public Brush Tone {get{return Rank==0 ? warning : normal;}}
            static readonly Brush warning=Art.Ink(Palette.Warning), normal=Art.Ink(Palette.Muted);
        }
        RuntimeIndex[] indexes;
        RuntimeIndex current;
        DependencyBrowser browser;
        bool indexActive;
        int mode;
        static bool Different(Package p) {
            return p.status=="missing" || p.status=="lockMismatch" || p.status=="mismatch";
        }
        static string Title(RuntimeIndex env) {
            return env.directory+"    /    "+(env.runtime.kind=="JS/TS" ? "Node.js" : env.runtime.kind)+"    "+env.runtime.scope;
        }
        bool Writable(RuntimeIndex env) {
            if(env==null || detail.sleeping) return false;
            var r=env.runtime;
            return ((r.kind=="Python" && (r.scope==".venv" || r.scope=="venv")) ||
                (r.kind=="JS/TS" && r.scope=="node_modules")) &&
                !(r.notes ?? new string[0]).Any(n=>n.Contains("pnpm") || n.Contains("允许使用系统包"));
        }
        void PickOne(Button button,IEnumerable<string> options,Action<int> select) {
            var menu=new ContextMenu {Style=Style("Menu"),PlacementTarget=button,Placement=System.Windows.Controls.Primitives.PlacementMode.Bottom,
                Background=Art.Ink(Palette.Paper),Foreground=Art.Ink(Palette.Text),BorderBrush=Art.Ink(Palette.Edge)};
            foreach(string text in options) {
                int i=menu.Items.Count;
                var item=new MenuItem {Header=new TextBlock{Text=text},Padding=new Thickness(10,6,10,6)};
                System.Windows.Automation.AutomationProperties.SetName(item,text);
                item.Click+=delegate {select(i);};
                menu.Items.Add(item);
            }
            menu.IsOpen=true;
        }
        void WireIndex() {
            Click("OverviewTab",()=>Section("Overview"));
            Click("IndexTab",()=>Section("Index"));
            Click("Pick",()=>PickOne(Btn("Pick"),indexes.Select(Title),i=>SelectIndex(indexes[i])));
            Click("Filter",()=>PickOne(Btn("Filter"),filters,i=>{mode=i; FilterRows(false);}));
            Get<TextBox>("Query").TextChanged+=delegate {FilterRows(true);};
            Click("PrevPackage",()=>PagePackages(-1));
            Click("NextPackage",()=>PagePackages(1));
            Click("PrevDiagnostic",()=>PageDiagnostics(-1));
            Click("NextDiagnostic",()=>PageDiagnostics(1));
            Get<ListBox>("Packages").SelectionChanged+=async delegate {
                var row=Get<ListBox>("Packages").SelectedItem as Row;
                Txt("Introduction").Text=row==null ? "" : Explain(row);
                if(browser!=null) await browser.Select(row==null ? null : row.Value);
            };
        }
        void StopBrowser() {
            if(browser!=null) browser.Dispose();
            browser=null;
            Get<ListBox>("Packages").ItemsSource=null;
            Show("PackagePager",false);
            Show("DiagnosticPager",false);
            Txt("Diagnostics").Text=Txt("Introduction").Text="";
        }
        void SetIndexActive(bool active) {
            indexActive=active;
            StopBrowser();
            if(!active || current==null) return;
            browser=new DependencyBrowser(new DependencyQueries(service,detail.id,current),
                RenderPackages,RenderDiagnostics,RenderPath,msg=>Txt("Feedback").Text=msg);
            FilterRows(false);
            if(current.runtime.diagnosticCount>0) PageDiagnostics(0);
        }
        void ClearIndex() {
            SetIndexActive(false);
            current=null; indexes=null; mode=0;
            Get<ListBox>("Packages").ItemsSource=null;
            Get<TextBox>("Query").Clear();
            Txt("Diagnostics").Text=Txt("Runtime").Text=Txt("Introduction").Text="";
        }
        void Dependencies(Result report) {
            indexes=report.environments ?? new RuntimeIndex[0];
            int diff=indexes.Sum(e=>e.differences);
            Txt("Counts").Text=indexes.Length+" 个环境    ·    "+diff+" 项差异    ·    "+
                (detail.sleeping ? "休眠中" : report.checkedAt.HasValue ? "最近检查 "+When(report.checkedAt.Value) : "请重新识别环境");
            RenderMembers(report.components);
            SelectIndex(indexes.FirstOrDefault(e=>current!=null && e.directory==current.directory && e.runtime.scope==current.runtime.scope)
                ?? indexes.FirstOrDefault());
        }
        void SelectIndex(RuntimeIndex env) {
            current=env;
            StopBrowser();
            mode=0;
            Get<TextBox>("Query").Clear();
            Get<ScrollViewer>("InfoView").ScrollToTop();
            Btn("Pick").IsEnabled=indexes.Length>1;
            System.Windows.Automation.AutomationProperties.SetName(Btn("Pick"),"选择环境");
            Txt("EnvTitle").Text=env==null ? "暂无环境索引" : Title(env)+(indexes.Length>1 ? "    ▾" : "");
            Btn("Pick").ToolTip=Txt("EnvTitle").Text;
            Btn("Draft").IsEnabled=Writable(env);
            Txt("Runtime").Text=detail.sleeping ? "项目休眠中，请先唤醒。" : "点击「重新识别环境」进行静态检查。";
            Txt("Diagnostics").Text="";
            if(env!=null) {
                var r=env.runtime;
                Txt("Runtime").Text="版本 "+(r.version ?? "未知")+"    ·    要求 "+(r.requirement ?? "未指定")+
                    (r.compatible==null ? "" : r.compatible.Value ? "（符合）" : "（不符）")+
                    (r.complete ? "" : "    ·    索引不完整")+(Writable(env) ? "" : "    ·    只读")+
                    (r.executable==null ? "" : "\n"+r.executable)+
                    String.Concat((r.notes ?? new string[0]).Select(n=>"\n"+n));
            }
            Btn("Filter").IsEnabled=env!=null;
            Btn("Filter").Content=filters[mode]+"    ▾";
            Txt("Found").Text="依赖名称  ("+(env==null ? 0 : env.packageCount)+")";
            SetIndexActive(indexActive);
        }
        async void FilterRows(bool delay) {
            if(browser==null) return;
            Btn("Filter").Content=filters[mode]+"    ▾";
            Get<ListBox>("Packages").ItemsSource=null;
            Show("PackagePager",false);
            Txt("Found").Text="正在查询…";
            await browser.Filter(Get<TextBox>("Query").Text,mode,delay);
        }
        async void PagePackages(int delta) {
            if(browser==null) return;
            await browser.LoadPackages(browser.PackageOffset+delta*DependencyBrowser.Size);
        }
        async void PageDiagnostics(int delta) {
            if(browser==null) return;
            await browser.LoadDiagnostics(browser.DiagnosticOffset+delta*DependencyBrowser.Size);
        }
        void Pager<T>(string key,QueryPage<T> result) {
            Show(key+"Pager",result.total>DependencyBrowser.Size);
            Btn("Prev"+key).IsEnabled=result.offset>0;
            Btn("Next"+key).IsEnabled=result.nextOffset.HasValue;
            Txt(key+"Page").Text=(result.offset+1)+" – "+(result.offset+result.items.Length)+" / "+result.total;
        }
        void RenderPackages(QueryPage<Package> page) {
            Pager("Package",page);
            Txt("Found").Text="依赖名称  ("+page.total+")";
            var list=Get<ListBox>("Packages");
            list.ItemsSource=page.items.Select(p=>new Row{Name=p.name,Value=p}).ToArray();
            if(list.Items.Count>0) list.ScrollIntoView(list.Items[0]);
        }
        void RenderDiagnostics(QueryPage<Diagnostic> page) {
            Pager("Diagnostic",page);
            Txt("Diagnostics").Text=String.Join("\n",page.items.Select(d=>{
                string reason;
                return (reasons.TryGetValue(d.code ?? "",out reason) ? reason : d.code)+"    "+
                    (d.parent==null ? "" : d.parent+" → ")+d.name+" "+d.spec+
                    (d.code=="lockConflict" ? "    锁定 " : "    当前 ")+(d.actual ?? "未发现");
            }));
            Get<ScrollViewer>("InfoView").ScrollToTop();
        }
        string Explain(Row row) {
            var p=row.Value;
            return row.Name+"    声明 "+row.Declared+"    锁定 "+row.Locked+"    已安装 "+row.Installed+
                "\n来源    "+String.Join(" · ",p.sources ?? new string[0])+
                (p.declared!=null ? "    ·    直接声明" : "\n上游依赖    "+String.Join(" · ",p.via ?? new string[0]));
        }
        void RenderPath(Introduction result) {
            if(result.path.Length>0) Txt("Introduction").Text+="\n引入路径    "+String.Join(" → ",result.path);
            if(result.truncated) Txt("Introduction").Text+="    ·    已达到遍历上限";
        }
    }
}
