using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Automation;

namespace Firem {
    public sealed class Rule {
        public string id,name,action,trigger,target;
        public bool enabled;
        public int minutes,threshold;
    }
    public sealed class WorkerSettings { public string mode; public int debounce; public Rule[] rules; }
    public sealed class Job { public long id,created; public string rule,label,state,note,directory; }
    public sealed class WorkerState { public bool online,watching; public string warning,worker; }
    public sealed class Schedule {
        public string revision;
        public WorkerSettings settings;
        public WorkerState status;
        public Job[] jobs;
        public int pending;
        public Dictionary<string,long> due;
    }
    internal sealed partial class Shell {
        Task MaintenancePage() {
            ResetPage("迁移项目分组、收藏、标签和规则。源码和环境需自行准备，规则导入后默认禁用。");
            var row=ToolRow();
            PrimaryCommand(row,"导出项目备份",async ()=>{
                var dialog=new Microsoft.Win32.SaveFileDialog {Filter="FIREM 备份|*.json",FileName="firem-backup.json"};
                if(dialog.ShowDialog(window)!=true) return;
                await service.Call("maintenance",new {op="export",path=dialog.FileName});
                toolError.Text="备份已导出    "+dialog.FileName;
            });
            Command(row,"预览迁移",async ()=>{
                var dialog=new Microsoft.Win32.OpenFileDialog {Filter="FIREM 备份|*.json"};
                if(dialog.ShowDialog(window)==true) await MigrationPage(dialog.FileName,new Dictionary<string,string>(),false,false);
            });
            Command(row,"检查更新包",async ()=>{
                var dialog=new Microsoft.Win32.OpenFileDialog {Filter="FIREM 更新包|*.exe;*.zip"};
                if(dialog.ShowDialog(window)!=true) return;
                var r=await service.Query<FileReport>("maintenance",new {op="verify",path=dialog.FileName});
                toolError.Text=r.filename+"    "+AccessLabel(r.relation)+"    "+(r.testKey ? "测试密钥验证通过" : "更新签名验证通过");
            });
            return Task.CompletedTask;
        }
        async Task MigrationPage(string path,Dictionary<string,string> mapping,bool copy,bool rules) {
            var adapter=new MigrationService(service,path,mapping,copy,rules);
            var data=await adapter.Preview();
            var review=adapter.Bind(data);
            ResetPage(path+"    ·    "+data.rows.Length+" 个项目    "+data.rules+" 条规则    ·    修改映射后请重新预览");
            var row=ToolRow();
            var duplicate=Toggle(row,"创建副本",copy);
            var import=Toggle(row,"导入规则",rules);
            var fields=new Dictionary<string,TextBox>();
            row=ToolRow();
            Button apply=null;
            Command(row,"重新预览",async ()=>{
                review.Invalidate(); apply.IsEnabled=false;
                await MigrationPage(path,fields.ToDictionary(x=>x.Key,x=>x.Value.Text),duplicate.IsChecked==true,import.IsChecked==true);
            });
            apply=PrimaryCommand(row,"确认导入",async ()=>{
                apply.IsEnabled=false;
                await review.Submit(true);
                await MaintenancePage(); await Load(service.Root); toolError.Text="迁移完成，请重新识别环境";
            });
            apply.IsEnabled=!data.blocked;
            duplicate.Click+=delegate { review.Invalidate(); apply.IsEnabled=false; }; import.Click+=delegate {review.Invalidate(); apply.IsEnabled=false;};
            foreach(var entry in data.rows) {
                var box=Input(ToolRow(),entry.source+" → 目标相对路径",entry.target,430);
                box.TextChanged+=delegate {review.Invalidate(); apply.IsEnabled=false;}; fields.Add(entry.id,box);
                Note(body,String.Join("、",entry.components));
                if(entry.errors.Length>0) Note(body,String.Join("、",entry.errors),Palette.Danger);
            }
        }
        async Task SaveRules(Schedule report,WorkerSettings settings) {
            await service.Query<Schedule>("automation",new {action="save",report.revision,settings});
            await Load(service.Root); await AutomationPage(); toolError.Text="自动化设置已保存";
        }
        async Task AutomationPage() {
            var report=await service.Query<Schedule>("automation",new {action="list"});
            var cfg=report.settings;
            var status=report.status;
            ResetPage((status.online ? "在线 " : "离线 ")+status.worker+"    监听 "+(status.watching ? "已启用" : "未启用")+"    待处理 "+report.pending+"    "+status.warning);
            Note(body,"系统服务模式需另行安装并启动服务。使用重新读取查看最新任务。");
            var row=ToolRow();
            var modes=new[]{"manual","tray","service"};
            var mode=Options(row,"运行模式",new[]{"按需","托盘后台","系统服务"},Array.IndexOf(modes,cfg.mode));
            var delay=Input(row,"防抖毫秒（200–10000）",cfg.debounce);
            row=ToolRow();
            PrimaryCommand(row,"保存后台设置",()=>SaveRules(report,new WorkerSettings {mode=modes[mode.SelectedIndex],debounce=int.Parse(delay.Text),rules=cfg.rules}));
            Command(row,"新建规则",()=>RulePage(report,new Rule {id=Guid.NewGuid().ToString(),name="",minutes=1440,threshold=1,target="*",trigger="timer",action="diagnose"}));
            ToolHeading("自动化规则");
            foreach(var r in cfg.rules) {
                var card=library.FirstOrDefault(c=>c.id==r.target);
                var target=r.target=="*" ? "全部项目" : r.target=="favorites" ? "仅收藏" : card==null ? "已移除的项目" : card.Title;
                var trigger=r.trigger=="timer" ? "定时" : r.trigger=="startup" ? "启动时" : "文件变化";
                var task=r.action=="index" ? "更新索引" : r.action=="diagnose" ? "检查依赖" : r.action=="inventory" ? "空间盘点" : "闲置提醒";
                row=ItemLine(r.name,(r.enabled ? "已启用" : "已停用")+"    "+trigger+" · "+task+"    "+target+
                    (report.due.ContainsKey(r.id) ? "    下次 "+When(report.due[r.id]) : ""));
                ItemCommand(row,"编辑",r.name,()=>RulePage(report,r));
                ItemCommand(row,"执行",r.name,async ()=>{
                    await service.Query<Schedule>("automation",new {action="run",report.revision,ruleId=r.id}); await AutomationPage();
                }).IsEnabled=r.enabled;
                ItemCommand(row,"删除",r.name,async ()=>{
                    if(Confirm("删除规则 "+r.name+"？")) await SaveRules(report,new WorkerSettings {mode=cfg.mode,debounce=cfg.debounce,rules=cfg.rules.Where(x=>x!=r).ToArray()});
                },true);
            }
            ToolHeading("近期任务");
            if(report.jobs.Length==0) Note(body,"暂无任务记录");
            foreach(var j in report.jobs) {
                Note(body,When(j.created)+"    "+j.label+"    "+j.directory+"    "+ActivityStatus(j.state)+"    "+j.note);
                if(j.state=="queued" || j.state=="failed" || j.state=="interrupted")
                    Command(ToolRow(),j.state=="queued" ? "取消任务 "+j.id : "重试任务 "+j.id,async ()=>{
                        await service.Query<Schedule>("automation",new {action=j.state=="queued" ? "cancel" : "retry",report.revision,jobId=j.id,ruleId=j.rule});
                        await AutomationPage();
                    });
            }
        }
        Task RulePage(Schedule report,Rule r) {
            ResetPage("规则设置    ·    空间盘点仅支持全部项目，空间和闲置提醒不支持文件变化触发。");
            var events=new[]{"startup","change","timer"}; var tasks=new[]{"index","diagnose","inventory","idle"};
            var ids=new[]{"*","favorites"}.Concat(library.Select(c=>c.id)).ToList();
            var labels=new[]{"全部项目","收藏项目"}.Concat(library.Select(c=>c.Title)).ToList();
            if(!ids.Contains(r.target)) { ids.Add(r.target); labels.Add(r.target); }
            var row=ToolRow();
            var name=Input(row,"规则名称",r.name);
            var trigger=Options(row,"触发条件",new[]{"后台启动","文件变化","定时检查"},Array.IndexOf(events,r.trigger));
            var task=Options(row,"动作",new[]{"更新索引","检查依赖","空间盘点","闲置提醒"},Array.IndexOf(tasks,r.action));
            var target=Options(row,"范围",labels,ids.IndexOf(r.target));
            row=ToolRow();
            var minutes=Input(row,"间隔分钟",r.minutes); var threshold=Input(row,"阈值（MB 或天）",r.threshold);
            var enabled=Toggle(row,"启用规则",r.enabled);
            PrimaryCommand(ToolRow(),"保存规则",()=>{
                var list=report.settings.rules.ToList();
                int at=list.IndexOf(r);
                var rule=new Rule {id=r.id,name=name.Text,trigger=events[trigger.SelectedIndex],action=tasks[task.SelectedIndex],
                    target=ids[target.SelectedIndex],minutes=int.Parse(minutes.Text),threshold=int.Parse(threshold.Text),enabled=enabled.IsChecked==true};
                if(at<0) list.Add(rule); else list[at]=rule;
                return SaveRules(report,new WorkerSettings {mode=report.settings.mode,debounce=report.settings.debounce,rules=list.ToArray()});
            });
            return Task.CompletedTask;
        }
    }
}
