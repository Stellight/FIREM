using System;
using System.Drawing;
using System.Linq;
using System.Collections.Generic;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace Firem {
    internal sealed partial class Desktop {
        Form Dialog(string title, int width, int height) {
            return new Form { Text=title, StartPosition=FormStartPosition.CenterParent, Font=Font,
                Icon=Icon, ShowInTaskbar=false, ClientSize=new Size(width,height), BackColor=BackColor,
                MinimumSize=new Size(520,200), Padding=new Padding(16), AutoScaleMode=AutoScaleMode.Dpi,
                AutoScaleDimensions=new SizeF(96,96) };
        }
        void UpdateCard(Card card,string action, object args) {
            Run(async () => {
                await service.Call(action,args);
                await LoadLibrary(service.Root);
                foreach(ListViewItem row in list.Items)
                    if(((Card)row.Tag).id==card.id) { row.Selected=true; row.EnsureVisible(); break; }
                status.Text=action=="remove" ? "已从项目库移除，源码与环境已保留" : "已更新 "+card.Title;
            });
        }
        void EditTags(Card card) {
            using(var dialog=Dialog("编辑标签",565,170)) {
                var field=new TextBox { Dock=DockStyle.Top, AccessibleName="项目标签", Text=String.Join("，",card.tags) };
                var save=ActionButton("保存标签",true);
                save.DialogResult=DialogResult.OK;
                dialog.AcceptButton=save;
                var buttons=Row(save);
                buttons.Dock=DockStyle.Bottom;
                dialog.Controls.Add(buttons);
                dialog.Controls.Add(field);
                dialog.Controls.Add(Row(Caption("使用逗号分隔，最多 20 个标签")));
                if(dialog.ShowDialog(this)==DialogResult.OK)
                    UpdateCard(card,"update",new { id=card.id, tags=field.Text.Split(',','，').Select(t=>t.Trim()).Where(t=>t.Length>0).ToArray() });
            }
        }
        async Task Scan() {
            status.Text="正在扫描工作区…";
            var found=await service.Call("scan");
            var existing=(await service.Call("groups")).groups.ToDictionary(g=>g[0],g=>g[1]);
            var allowed=new HashSet<string>(found.components.SelectMany(c=>new [] {c.directory,c.project}));
            using(var dialog=Dialog("扫描预览",930,605)) {
                var choices=Table("选择组件","组件目录","所属项目","识别依据");
                choices.CheckBoxes=true;
                choices.MultiSelect=false;
                choices.BeginUpdate();
                foreach(var c in found.components) {
                    string parent;
                    if(existing.TryGetValue(c.directory,out parent) && allowed.Contains(parent)) c.project=parent;
                    var row=new ListViewItem(new [] { c.directory,c.project,String.Join(", ",c.evidence.Values.SelectMany(v=>v)) }) { Tag=c };
                    choices.Items.Add(row);
                }
                choices.EndUpdate();
                var save=ActionButton("导入所选",true);
                save.Enabled=false;
                save.DialogResult=DialogResult.OK;
                var all=ActionButton("全选");
                all.Click += delegate {
                    bool check=choices.CheckedItems.Count!=choices.Items.Count;
                    choices.BeginUpdate();
                    foreach(ListViewItem row in choices.Items) row.Checked=check;
                    choices.EndUpdate();
                };
                int count=0;
                choices.ItemCheck += delegate(object sender,ItemCheckEventArgs e) {
                    count+=e.NewValue==CheckState.Checked ? 1 : -1;
                    save.Enabled=count>0;
                    save.Text="导入所选 ("+count+")";
                };
                dialog.Controls.Add(choices);
                dialog.Controls.Add(Row(save,all,Caption("发现 "+found.components.Length+" 个组件，跳过 "+found.skipped+" 项。调整分组请使用完整工作台。")));
                status.Text="已完成扫描";
                if(dialog.ShowDialog(this)!=DialogResult.OK) return;
                var selected=choices.CheckedItems.Cast<ListViewItem>().Select(r=>(Component)r.Tag)
                    .Select(c=>new { directory=c.directory, project=c.project }).ToArray();
                if(selected.Length==0) return;
                var result=await service.Call("import",new { components=selected });
                search.Clear(); favorites.Checked=false; tags.SelectedIndex=0;
                await LoadLibrary(service.Root);
                status.Text="已导入 "+result.imported+" 个组件";
            }
        }
        static readonly Dictionary<string,string> states=new Dictionary<string,string> {
            {"match","符合"},{"mismatch","约束不符"},{"missing","本地缺失"},{"lockMismatch","锁定不符"},
            {"unknown","未验证"},{"installed","仅已安装"}
        };
        static void ShowDependencies(ListView grid, Label summary, Result report, List<string[]> records) {
            grid.VirtualListSize=0;
            records.Clear();
            int changes=0;
            foreach(var env in report.environments) {
                var info=env.runtime;
                string scope=env.directory+"  ·  "+info.kind+" "+info.version+"  "+info.scope;
                if(env.packages.Count==0) records.Add(new [] {scope,"未发现依赖","–","–","–","–"});
                foreach(var pair in env.packages) {
                    var pkg=pair.Value;
                    string status;
                    if(!states.TryGetValue(pkg.status,out status)) status=pkg.status;
                    if(pkg.status=="mismatch" || pkg.status=="lockMismatch" || pkg.status=="missing") changes++;
                    records.Add(new [] {scope,pair.Key,pkg.declared ?? "–",pkg.locked ?? "–",pkg.installed ?? "–",status});
                }
            }
            grid.VirtualListSize=records.Count;
            grid.Invalidate();
            summary.Text=report.environments.Length+" 个环境  ·  "+changes+" 项差异";
        }
        async Task Details(Card card) {
            var id=card.id;
            var members=(await service.Call("members",new {id})).components;
            var cached=await service.Call("dependencies",new {id});
            using(var dialog=Dialog("项目详情  ·  "+card.Title,980,580)) {
                var refresh=ActionButton("重新识别环境",true);
                refresh.Enabled=!card.sleeping;
                var summary=Caption("");
                var grid=Table("依赖索引","组件与环境","依赖","声明","锁定","已安装","状态");
                var rows=new List<string[]>();
                grid.VirtualMode=true;
                grid.RetrieveVirtualItem += delegate(object sender,RetrieveVirtualItemEventArgs e) {
                    e.Item=new ListViewItem(rows[e.ItemIndex]);
                };
                ShowDependencies(grid,summary,cached,rows);
                var evidence=new ListBox { Dock=DockStyle.Top, Height=87, AccessibleName="组件清单",HorizontalScrollbar=true };
                foreach(var c in members) evidence.Items.Add(c.directory+"   /   "+String.Join(", ",c.evidence.Values.SelectMany(v=>v)));
                dialog.Controls.Add(grid);
                dialog.Controls.Add(Row(refresh,summary,Caption("变更预览与审批请使用完整工作台")));
                dialog.Controls.Add(evidence);
                dialog.Controls.Add(Row(Caption(card.Title+"    ·    "+id)));
                dialog.FormClosing += delegate(object sender,FormClosingEventArgs e) {
                    if(!refresh.Enabled && !card.sleeping && e.CloseReason==CloseReason.UserClosing) e.Cancel=true;
                };
                refresh.Click += async delegate {
                    refresh.Enabled=false;
                    try {
                        var report=await service.Call("inspect",new {id});
                        ShowDependencies(grid,summary,report,rows);
                        if(report.snapshotWarnings!=null && report.snapshotWarnings.Length>0)
                            MessageBox.Show(dialog,"部分快照未能自动创建，请在完整工作台中检查。","环境识别");
                    } catch(Exception e) { MessageBox.Show(dialog,e.Message,"识别失败"); }
                    finally { refresh.Enabled=true; }
                };
                dialog.ShowDialog(this);
            }
        }
    }
}
