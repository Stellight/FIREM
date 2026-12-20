using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Automation;

namespace Firem {
    public class Location {
        public string directory,scope;
        public bool Matches(Location x) { return directory==x.directory && scope==x.scope; }
        public override string ToString() { return directory+" / "+scope; }
    }
    public sealed class SavedImage:Location {
        public string id,name,kind,head;
        public long created;
        public int active;
        public ImageStats summary;
    }
    public sealed class Catalog {
        public SavedImage[] snapshots,profiles;
        public Location[] automatic;
    }
    public sealed class Usage { public long bytes,unique,linked,skipped; }
    public sealed class DiskItem:Location { public Usage size; public string kind; public bool allowed; }
    public sealed class DiskProject { public string path,id; public bool sleeping; public DiskItem[] items; }
    public sealed class Inventory { public DiskProject[] projects; }

    internal sealed partial class Shell {
        async Task SnapshotPage() {
            var catalog=await service.Query<Catalog>("snapshot",new {id=detail.id,action="list"});
            var slots=indexes.Where(i=>new[]{".venv","venv","node_modules"}.Contains(i.runtime.scope))
                .Select(i=>new Location {directory=i.directory,scope=i.runtime.scope})
                .Concat(catalog.snapshots).Concat(catalog.automatic).GroupBy(i=>new {i.directory,i.scope}).Select(g=>g.First()).ToArray();
            if(slots.Length==0) {ResetPage("请先识别项目内的 Python 或 Node.js 环境。");return;}
            ShowSlot(catalog,slots,Math.Max(0,Array.FindIndex(slots,s=>current!=null && s.directory==current.directory && s.scope==current.runtime.scope)));
        }
        void ShowSlot(Catalog catalog,Location[] slots,int index) {
            ResetPage("快照保存完整环境。恢复或切换方案需要在操作记录中单独审批。");
            var slot=slots[index];
            string id=detail.id,directory=slot.directory,scope=slot.scope;
            var list=catalog.snapshots.Where(slot.Matches).ToArray();
            var profiles=catalog.profiles.Where(slot.Matches).ToArray();
            var env=Options(ToolRow(),"选择环境",slots.Select(s=>s.ToString()),index);
            env.SelectionChanged+=delegate { if(env.SelectedIndex>=0) ShowSlot(catalog,slots,env.SelectedIndex); };
            Func<object,Task> save=async args=>{
                await service.Call("snapshot",args);
                var fresh=await service.Query<Catalog>("snapshot",new {id,action="list"});
                ShowSlot(fresh,slots,index);
                toolError.Text="快照与方案已更新";
            };
            var name=Input(ToolRow(),"快照或方案名称","",300);
            var row=ToolRow();
            PrimaryCommand(row,"保存完整快照",()=>save(new {id,directory,scope,action="save",name=name.Text}));
            bool auto=catalog.automatic.Any(slot.Matches);
            Command(row,auto ? "关闭自动快照" : "开启自动快照",()=>save(new {id,directory,scope,action="automatic",enabled=!auto}));
            if(list.Length==0) return;
            var labels=list.Select(s=>s.name+" · "+When(s.created)+" · "+s.kind+" · "+ImageSize(s.summary)).ToArray();
            ToolHeading("快照对比与恢复");
            var source=Options(ToolRow(),"历史快照",labels);
            var target=Options(ToolRow(),"对比目标",new[]{"当前环境"}.Concat(labels));
            row=ToolRow();
            Command(row,"对比差异",async ()=>{
                var diff=await service.Query<ImageDiff>("snapshot",new {id,directory,scope,action="compare",from=list[source.SelectedIndex].id,
                    to=target.SelectedIndex==0 ? null : list[target.SelectedIndex-1].id});
                var lines=new List<string>{ImageSize(diff.from)+" → "+ImageSize(diff.to)};
                Differences(lines,"依赖",diff.packages); Differences(lines,"配置",diff.config); Differences(lines,"文件",diff.files);
                ResetPage("快照差异"); Command(ToolRow(),"返回快照",()=>{ShowSlot(catalog,slots,index);return Task.CompletedTask;});
                body.Children.Add(new ListBox {MaxHeight=425,ItemsSource=lines});
            });
            Command(row,"预览恢复",async ()=>await ReviewOperation(id,"snapshot",await service.Query<OperationPreview>("snapshot",
                new {id,directory,scope,action="preview",snapshotId=list[source.SelectedIndex].id})));
            Command(row,"创建方案",()=>save(new {id,directory,scope,action="profile",operation="create",name=name.Text,snapshotId=list[source.SelectedIndex].id}));
            Command(row,"删除快照",async ()=>{
                var s=list[source.SelectedIndex];
                if(Confirm("永久删除快照 "+s.name+"？")) await save(new {id,directory,scope,action="delete",snapshotId=s.id,confirm=true});
            });
            if(profiles.Length==0) return;
            ToolHeading("方案管理");
            var profile=Options(ToolRow(),"环境方案",profiles.Select(p=>p.name+(p.active==1 ? " · 当前" : "")));
            row=ToolRow();
            Command(row,"预览切换",async ()=>await ReviewOperation(id,"snapshot",await service.Query<OperationPreview>("snapshot",
                new {id,directory,scope,action="preview",profileId=profiles[profile.SelectedIndex].id})));
            foreach(string op in new[]{"copy","rename","delete"})
                Command(row,op=="copy" ? "复制方案" : op=="rename" ? "重命名方案" : "删除方案",async ()=>{
                    var p=profiles[profile.SelectedIndex];
                    if(op!="delete" || Confirm("删除方案 "+p.name+"？"))
                        await save(new {id,directory,scope,action="profile",operation=op,profileId=p.id,name=name.Text,confirm=op=="delete"});
                });
        }
        async Task ResourcesPage() {
            var report=await service.Query<Inventory>("resources",new {action="list"});
            var projects=report.projects.OrderByDescending(p=>p.items.Sum(i=>i.size.unique)).ToArray();
            if(projects.Length==0) { ResetPage("暂无已导入的项目");return; }
            DiskPage(projects,0);
        }
        void DiskPage(DiskProject[] projects,int index) {
            ResetPage("按独占空间排序    ·    总计 "+projects.Sum(p=>p.items.Sum(i=>i.size.unique)).ToString("N0")+" 字节");
            var select=Options(ToolRow(),"项目空间",projects.Select(p=>p.path+"    "+p.items.Sum(i=>i.size.unique).ToString("N0")+" 字节"),index);
            select.SelectionChanged+=delegate { if(select.SelectedIndex>=0) DiskPage(projects,select.SelectedIndex); };
            var project=projects[index];
            ToolHeading("空间明细");
            var choices=new Dictionary<CheckBox,DiskItem>();
            foreach(var i in project.items) {
                string kind=i.kind=="cache" ? "缓存" : i.kind=="env" ? "环境" : "其他";
                var line=ItemLine(i.ToString(),kind+"    "+i.size.bytes.ToString("N0")+" 字节    独占 "+i.size.unique.ToString("N0")+"    链接 "+i.size.linked+"    跳过 "+i.size.skipped);
                if(i.allowed && i.kind=="cache") {
                    var option=Toggle(line,"选择清理");
                    AutomationProperties.SetName(option,"选择清理 "+i);
                    choices.Add(option,i);
                }
            }
            Func<string,Task> preview=async op=>{
                var items=choices.Where(c=>op=="clean" && c.Key.IsChecked==true).Select(c=>new {c.Value.directory,c.Value.scope}).ToArray();
                if(op=="clean" && items.Length==0) throw new InvalidOperationException("请勾选要清理的缓存");
                var plan=await service.Query<OperationPreview>("resources",new {action="preview",project.id,operation=op,items});
                await ReviewOperation(project.id,"resources",plan);
            };
            var row=ToolRow();
            if(choices.Count>0) PrimaryCommand(row,"预览清理",()=>preview("clean"));
            Command(row,project.sleeping ? "预览唤醒" : "预览休眠",()=>preview(project.sleeping ? "wake" : "sleep"));
        }
    }
}
