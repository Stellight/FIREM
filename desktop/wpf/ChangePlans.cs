using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;

namespace Firem {
    internal sealed partial class Shell {
        static readonly Dictionary<string,string> stages=new Dictionary<string,string> {
            {"pending","待审批"},{"rejected","已拒绝"},{"applied","已验证"},{"restored","已恢复"},
            {"failed","执行失败"},{"interrupted","执行中断"},{"preparing","准备中"},
            {"switching","切换中"},{"restoring","恢复中"},{"stale","已过期"}
        };
        static readonly Dictionary<string,string> actions=new Dictionary<string,string> {
            {"install","安装"},{"remove","卸载"},{"upgrade","升级"},{"downgrade","降级"}
        };
        // Hand cold UI pages back to Windows once at the package-manager boundary.
        // The UI is disabled until the operation completes. This does not lower commit.
        [System.Runtime.InteropServices.DllImport("psapi.dll")]
        static extern bool EmptyWorkingSet(IntPtr process);
        static void ReleaseInactivePages() {
            GC.Collect();
            using(var process=System.Diagnostics.Process.GetCurrentProcess())
                EmptyWorkingSet(process.Handle);
        }
        Plan reviewing;
        RuntimeIndex editing;
        bool confirming;
        void WirePlans() {
            Click("PlansTab",History);
            Click("History",History);
            Click("Draft",()=>{
                if(!Writable(current)) return;
                Section("Plans");
                ClearPlan();
                editing=current;
                Txt("PlanTitle").Text="新建变更    ·    "+Title(editing);
                Show("Editor",true);
                Get<ScrollViewer>("Editor").ScrollToTop();
                Get<TextBox>("Lines").Focus();
            });
            Click("Preview",()=>Run("准备预览",Preview));
            Click("Reject",()=>Decide(false,false));
            Click("Approve",()=>Decide(true,false));
            Click("Restore",()=>Confirm(true));
            Click("CancelRestore",()=>Confirm(false));
            Click("ConfirmRestore",()=>Decide(true,true));
        }
        void ClearPlan() {
            reviewing=null; editing=null; confirming=false;
            Show("Decision",false);
            Show("Editor",false);
            Show("Review",false);
            Get<StackPanel>("PlanBody").Children.Clear();
            Get<CheckBox>("Online").IsChecked=false;
            Get<TextBox>("Lines").Clear();
            Txt("PlanTitle").Text="";
        }
        void History() {
            Run("加载变更记录",async ()=>{
                Section("Plans");
                ClearPlan();
                await LoadPlans(null);
            });
        }
        async Task Preview() {
            if(!Writable(editing)) throw new InvalidOperationException("此环境只读");
            var changes=new List<object>();
            foreach(string raw in Get<TextBox>("Lines").Text.Split('\n')) {
                string line=raw.Trim();
                if(line.Length==0) continue;
                bool remove=line.StartsWith("-",StringComparison.Ordinal);
                int split=line.IndexOf("==",StringComparison.Ordinal);
                if(remove ? line.Length<2 || split>=0 : split<1 || split+2>=line.Length)
                    throw new InvalidOperationException("请使用 包名==精确版本 或 -包名，每行一项。");
                changes.Add(new { name=remove ? line.Substring(1).Trim() : line.Substring(0,split).Trim(),
                    version=remove ? null : line.Substring(split+2).Trim() });
            }
            if(changes.Count<1 || changes.Count>20) throw new InvalidOperationException("每次请提交 1 至 20 项变更。");
            var plan=await service.Call("preview",new {id=detail.id,directory=editing.directory,scope=editing.runtime.scope,
                changes,offline=Get<CheckBox>("Online").IsChecked!=true});
            ClearPlan();
            await LoadPlans(plan.planId);
        }
        static string Stage(Plan p) {
            string label;
            return stages.TryGetValue(p.status,out label) ? label : p.status;
        }
        async Task LoadPlans(string token) {
            var items=(await service.Call("history",new {id=detail.id})).items;
            if(token!=null) {
                var selected=items.FirstOrDefault(p=>p.planId==token);
                if(selected==null) throw new InvalidOperationException("计划不可用，请重新打开变更历史。");
                Review(selected);
                return;
            }
            Txt("PlanTitle").Text="项目变更记录    ·    "+items.Length;
            var box=Get<StackPanel>("PlanBody");
            Show("Review",true);
            Get<ScrollViewer>("Review").ScrollToTop();
            Note(box,"在「环境与依赖」选择目标环境，新建变更。选择历史记录可查看详情、审批或恢复。");
            foreach(var plan in items) {
                string id=plan.planId;
                var button=new Button {Margin=new Thickness(0,10,0,0),HorizontalContentAlignment=HorizontalAlignment.Left,
                    Content=new TextBlock {TextWrapping=TextWrapping.Wrap,Text=When(plan.created)+"    ·    "+Stage(plan)+"    ·    "+
                        plan.directory+" / "+plan.scope+"    ·    "+String.Join("、",plan.diff.Select(d=>d.name))}};
                button.Click+=delegate {Run("读取变更计划",async ()=>{ClearPlan(); await LoadPlans(id);});};
                box.Children.Add(button);
            }
        }
        void Review(Plan p) {
            var box=Get<StackPanel>("PlanBody");
            Txt("PlanTitle").Text=Stage(p)+"    ·    "+p.directory+" / "+p.scope;
            Note(box,When(p.created)+"    ·    "+(p.offline ? "离线" : "允许联网")+"    ·    "+(p.tool ?? "本地操作"));
            Note(box,"目标    "+p.target);
            foreach(var d in p.diff) {
                string action;
                Note(box,(actions.TryGetValue(d.action,out action) ? action : d.action)+"    "+d.name+"    "+
                    (d.from ?? "未安装")+"  →  "+(d.to ?? "移除"),Palette.Accent);
                Note(box,"声明 "+(d.declared ?? "–")+"    锁定 "+(d.locked ?? "–")+
                    (d.via!=null && d.via.Length>0 ? "    引入方 "+String.Join("、",d.via) : ""));
            }
            foreach(var b in p.blockers) Note(box,"阻断    "+b,Palette.Danger);
            if(p.status=="pending") foreach(var w in p.warnings) Note(box,w,Palette.Warning);
            var r=p.result;
            if(r!=null) {
                foreach(string s in new[]{r.step,r.error,r.reconciliation}) if(!String.IsNullOrEmpty(s)) Note(box,s);
                if(r.unchanged || r.rolledBack) Note(box,r.rolledBack ? "已回滚" : "安装目录未改变");
                if(p.status=="applied") {
                    Note(box,r.existed==false ? "原目录不存在，恢复时将移走新建目录。" : "恢复点    "+r.backup);
                    if(r.remaining!=null) Note(box,"执行后仍有 "+r.remaining.Length+" 条诊断");
                } else if(r.backup!=null && p.status!="restored") Note(box,"请核对恢复路径    "+r.backup);
                if(r.replaced!=null) Note(box,"已替换目录    "+r.replaced);
            }
            Note(box,"计划    "+p.planId+"\n基线    "+p.baseline,Palette.Muted);
            Show("Review",true);
            Get<ScrollViewer>("Review").ScrollToTop();
            reviewing=p;
            Confirm(false);
        }
        bool CanApprove(Plan p) {
            return p.blockers.Length==0 && indexes.Any(e=>e.directory==p.directory && e.runtime.scope==p.scope && Writable(e));
        }
        void Confirm(bool restore) {
            var p=reviewing;
            bool pending=p.status=="pending", applied=p.status=="applied" && !detail.sleeping;
            confirming=restore && applied;
            Show("Decision",pending || applied);
            Show("Approve",pending);
            Show("Reject",pending);
            Btn("Approve").IsEnabled=pending && CanApprove(p);
            Show("Restore",applied && !confirming);
            Show("CancelRestore",confirming);
            Show("ConfirmRestore",confirming);
            Txt("Caution").Text=pending ? (CanApprove(p) ?
                "审批将准备副本并保留恢复点，需要额外磁盘空间。外部改动可能阻止恢复。" :
                "此计划有阻断项或目标环境不可写。请检查环境后重新预览。") :
                confirming ? "确认将 "+p.directory+" / "+p.scope+" 切回变更前的状态？当前安装目录将被移走。" : "";
        }
        void Decide(bool approve,bool restore) {
            var p=reviewing;
            if(p==null || (restore ? !confirming || p.status!="applied" || detail.sleeping :
                p.status!="pending" || approve && !CanApprove(p))) return;
            Run(restore ? "恢复环境" : "提交审批",async ()=>{
                ClearPlan();
                string message=restore ? "正在恢复环境…" : approve ? "正在执行并验证变更…" : "正在拒绝计划…";
                Txt("Feedback").Text=message;
                Result inspection=null;
                if(approve && !restore && p.tool!=null) {
                    await Task.Run((Action)ReleaseInactivePages);
                }
                try {
                    var outcome=await service.Call(restore ? "restore" : "decide",new {id=detail.id,planId=p.planId,approve,includeInspection=approve,summaryOnly=true});
                    inspection=outcome.inspection;
                    string state;
                    message=outcome.status=="restored" ? "环境已恢复" : outcome.status=="applied" ? "变更已执行" :
                        outcome.status=="rejected" ? "变更已拒绝" :
                        stages.TryGetValue(outcome.status ?? "",out state) ? state : "结果未知，请核对变更历史";
                } catch(Exception e) { message=e.Message; }
                if(approve) {
                    try { await RefreshIndex(message,inspection); }
                    catch(Exception e) { Txt("Feedback").Text=message+" · 请重新识别环境，"+e.Message; }
                } else Txt("Feedback").Text=message;
                ClearPlan();
                try { await LoadPlans(p.planId); }
                catch(Exception e) { Txt("Feedback").Text+=" · 请重新读取历史，"+e.Message; }
            });
        }
    }
}
