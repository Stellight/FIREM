using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Automation;

namespace Firem {
    internal sealed partial class Shell {
        ActivitySession activity;
        static readonly string[] kindsOfActivity={null,"snapshot","resources","automation"};
        static readonly string[] activityLabels={"全部操作","快照恢复","资源管理","自动化任务"};
        static readonly Dictionary<string,string> operations=new Dictionary<string,string> {
            {"restore","恢复快照"},{"switch","切换方案"},{"clean","清理缓存"},{"sleep","项目休眠"},{"wake","唤醒项目"}
        };
        static readonly Dictionary<string,string> activityStates=new Dictionary<string,string> {
            {"expired","已过期"},{"applying","执行中"},{"complete","已完成"},{"queued","排队中"},
            {"running","运行中"},{"done","已完成"},{"warning","提醒"},{"skipped","已跳过"},{"cancelled","已取消"}
        };
        static string OperationName(ActivityEntry entry) {
            string name;
            return entry.kind=="automation" ? entry.label : operations.TryGetValue(entry.operation ?? "",out name) ? name : "未知操作";
        }
        static string ActivityStatus(string status) {
            string name;
            return stages.TryGetValue(status,out name) || activityStates.TryGetValue(status,out name) ? name : status;
        }
        void WireActivity() {
            Click("ActivityTab",()=>{
                Section("Activity");
                activity=new ActivitySession(detail.id,new ActivityService(service,detail.id));
                ViewRecords(null,0);
            });
            Click("ActivityKind",()=>PickOne(Btn("ActivityKind"),activityLabels,i=>ViewRecords(kindsOfActivity[i],0)));
            Click("RefreshActivity",()=>ViewRecords(activity.Kind,0));
            Click("PrevActivity",()=>ViewRecords(activity.Kind,activity.Page.offset-ActivitySession.Size));
            Click("NextActivity",()=>ViewRecords(activity.Kind,activity.Page.nextOffset.Value));
            Click("BackActivity",()=>ViewRecords(activity.Kind,activity.Page.offset));
            Click("ApproveOperation",()=>OperationActions(true));
            Click("UndoConfirm",()=>OperationActions(false));
            Click("RejectOperation",()=>SubmitOperation(false));
            Click("ConfirmOperation",()=>SubmitOperation(true));
            Click("CancelJob",()=>SubmitOperation(false));
            Click("Reconcile",()=>{
                if(!Confirm("检查执行锁。若执行进程已退出，将记录标为中断并保留文件现场，不会重放操作。")) return;
                Run("核对执行状态",async ()=>{
                    await activity.Reconcile();
                    await LoadRecords(activity.Kind,0);
                    Txt("Feedback").Text="已记录中断，请重新检查环境和资源占用。";
                });
            });
        }
        void ClearActivity() {
            if(activity!=null) activity.Dispose();
            activity=null;
            Get<ListBox>("ActivityDetail").ItemsSource=null;
            Get<StackPanel>("ActivityBody").Children.Clear();
        }
        void ViewRecords(string kind,int offset) {
            Run("读取操作记录",()=>LoadRecords(kind,offset));
        }
        async Task LoadRecords(string kind,int offset) {
            Txt("Feedback").Text="";
            Show("ActivityActions",false); Show("ActivityDetail",false);
            Show("BackActivity",false); Show("ActivityPager",false);
            Show("ActivityList",true);
            Get<ListBox>("ActivityDetail").ItemsSource=null;
            var box=Get<StackPanel>("ActivityBody");
            box.Children.Clear();
            Txt("ActivityTitle").Text="";
            await activity.Load(kind,offset);
            var page=activity.Page;
            string label=activityLabels[Array.IndexOf(kindsOfActivity,kind)];
            Btn("ActivityKind").Content=label+"    ▾";
            Txt("ActivityTitle").Text="项目操作记录    ·    "+page.total;
            Show("ActivityPager",page.total>ActivitySession.Size);
            Btn("PrevActivity").IsEnabled=page.offset>0;
            Btn("NextActivity").IsEnabled=page.nextOffset.HasValue;
            Txt("ActivityPage").Text=(page.offset+1)+" – "+(page.offset+page.items.Length)+" / "+page.total;
            Get<ScrollViewer>("ActivityList").ScrollToTop();
            if(page.total==0) Note(box,"暂无记录。可在项目详情和资源中心创建快照恢复和资源计划，或配置后台规则。");
            foreach(var entry in page.items) {
                string name=OperationName(entry)+" · "+ActivityStatus(entry.status);
                var button=new Button {HorizontalContentAlignment=HorizontalAlignment.Left,Margin=new Thickness(0,0,0,8),
                    Content=new TextBlock {TextWrapping=TextWrapping.Wrap,Text=name+"    "+When(entry.created)+
                    (String.IsNullOrEmpty(entry.directory) ? "" : "\n"+entry.directory+"    "+entry.scope)}};
                AutomationProperties.SetName(button,name);
                button.Click+=delegate {Run("核对操作",()=>OpenRecord(entry));};
                box.Children.Add(button);
            }
        }
        static string ImageSize(ImageStats s) {
            return !s.present ? "目录不存在" : s.fileCount+" 个文件，"+s.packageCount+" 个包，"+s.bytes+" 字节";
        }
        static void Differences(List<string> lines,string label,Diff[] changes) {
            foreach(var d in changes)
                lines.Add(label+"    "+d.name+"    "+(d.from ?? "无")+" → "+(d.to ?? "无"));
        }
        async Task OpenRecord(ActivityEntry entry) {
            Txt("Feedback").Text="";
            await activity.Open(entry);
            var preview=activity.Preview;
            var lines=new List<string> {When(entry.created)+"    "+(entry.directory ?? "")+"    "+entry.scope};
            if(entry.kind=="automation"){
                lines.Add("任务 "+entry.jobId+"    规则 "+entry.ruleId+"    触发 "+entry.trigger);
                if(entry.started.HasValue) lines.Add("开始    "+When(entry.started.Value));
                if(entry.finished.HasValue) lines.Add("结束    "+When(entry.finished.Value));
                if(!String.IsNullOrEmpty(entry.note)) lines.Add(entry.note);
            } else {
                lines.Add("计划    "+entry.planId);
                if(entry.snapshotId!=null) lines.Add("快照    "+entry.label+"    "+entry.snapshotId);
                if(entry.checkpoint!=null) lines.Add("保护快照    "+entry.checkpoint);
                if(entry.expiresAt.HasValue) lines.Add("审批有效期至    "+When(entry.expiresAt.Value));
            }
            if(entry.status=="interrupted" && entry.kind!="automation")
                lines.Add(entry.kind=="snapshot" ? "请先对比当前环境与保护快照，按需重新生成恢复计划。" :
                    "请在资源中心重新盘点。休眠中的项目可预览唤醒，清理前需重新选择缓存。");
            if(preview!=null && entry.kind=="snapshot") {
                var diff=preview.diff;
                lines.Add("目标    "+preview.target);
                if(preview.profileId!=null) lines.Add("方案    "+preview.profileId);
                lines.Add("当前    "+ImageSize(diff.from));
                lines.Add("恢复后    "+ImageSize(diff.to));
                Differences(lines,"依赖",diff.packages);
                Differences(lines,"配置差异（不覆盖）",diff.config);
                Differences(lines,"文件",diff.files);
            } else if(preview!=null) {
                lines.Add("项目    "+preview.project);
                foreach(var item in preview.items)
                    lines.Add(item.directory+" / "+item.scope+"    "+item.bytes+" 字节"+(item.configChanged ? "    配置已改变" : ""));
            }
            Txt("ActivityTitle").Text=OperationName(entry)+" · "+ActivityStatus(entry.status);
            Show("ActivityList",false); Show("ActivityPager",false);
            Show("ActivityDetail",true); Show("BackActivity",true);
            var list=Get<ListBox>("ActivityDetail");
            list.ItemsSource=lines;
            list.ScrollIntoView(lines[0]);
            OperationActions(false);
        }
        void OperationActions(bool confirm) {
            activity.Confirm(confirm);
            var entry=activity.Selected;
            bool queued=entry.kind=="automation" && entry.status=="queued";
            bool ready=activity.Preview!=null;
            bool uncertain=entry.status=="applying" && entry.kind!="automation";
            Show("ActivityActions",ready || queued || uncertain);
            Show("Reconcile",uncertain);
            Show("CancelJob",queued);
            Show("RejectOperation",ready && !confirm);
            Show("ApproveOperation",ready && !confirm);
            Show("UndoConfirm",ready && confirm);
            Show("ConfirmOperation",ready && confirm);
            Txt("ActivityWarning").Text=uncertain ? "若执行意外中断，可核对执行锁并保留现场。" : queued ? "取消仅适用于尚未开始的任务。" :
                (confirm ? "确认执行「"+OperationName(entry)+"」？ " : "")+
                (entry.kind=="snapshot" ? "将替换目标环境，执行前生成保护快照。" :
                entry.operation=="clean" ? "将删除清单中的缓存，此操作无法撤销。" :
                entry.operation=="sleep" ? "将保存并释放所列环境。" : "将从休眠快照恢复所列环境。");
        }
        void SubmitOperation(bool approve) {
            Run("提交操作",async ()=>{
                var entry=activity.Selected;
                Show("ActivityActions",false);
                Show("BackActivity",false);
                Result inspection=null;
                string message;
                try {
                    if(entry.kind=="automation"){
                        await activity.Cancel();
                        message="已取消排队任务";
                    } else {
                        var result=await activity.Decide(approve);
                        inspection=result.inspection;
                        message=approve ? OperationName(entry)+"已完成" : "计划已拒绝";
                        if(result.inspectionWarning!=null) message+=" · "+result.inspectionWarning;
                        if(result.checkpoint!=null) message+=" · 保护快照 "+result.checkpoint;
                    }
                } catch(Exception e) {message=e.Message;}
                try {
                    if(approve) {
                        string id=detail.id;
                        await Load(service.Root);
                        var updated=library.FirstOrDefault(c=>c.id==id);
                        if(updated==null){CloseDetails(); Notice(message); return;}
                        detail=updated;
                        Btn("Inspect").IsEnabled=!updated.sleeping;
                        Dependencies(inspection ?? await service.Call("environmentSummary",new {id}));
                    }
                    await LoadRecords(activity.Kind,0);
                } catch(Exception e) {message+=" · 刷新失败，"+e.Message;}
                Txt("Feedback").Text=message;
            });
        }
    }
}
