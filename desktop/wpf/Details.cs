using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;


namespace Firem {
    internal sealed partial class Shell {
        static readonly Dictionary<string,string> states=new Dictionary<string,string> {
            {"match","符合"},{"mismatch","约束不符"},{"missing","本地缺失"},{"lockMismatch","锁定不符"},
            {"unknown","未验证"},{"installed","仅已安装"}
        };
        void WireActions() {
            Get<CheckBox>("Fast").Checked+=delegate { Show("Instance",true); };
            Get<CheckBox>("Fast").Unchecked+=delegate { Show("Instance",false); };
            RoutedEventHandler updateAll=delegate {
                if(syncingSelection) return;
                bool all=Get<CheckBox>("SelectAll").IsChecked==true;
                foreach(var c in matches) {
                    if(all) selected.Add(c.directory); else selected.Remove(c.directory);
                }
                RenderCandidates(search.Text.Trim(),offset);
            };
            Get<CheckBox>("SelectAll").Checked+=updateAll;
            Get<CheckBox>("SelectAll").Unchecked+=updateAll;
            Click("Import",Import);
            WireIndex();
            WirePlans();
            WireActivity();
            WireAccess();
            Click("CloseDetail",CloseDetails);
            var overlay=Get<Grid>("Overlay");
            overlay.MouseLeftButtonDown+=delegate(object sender,System.Windows.Input.MouseButtonEventArgs e) {
                if(e.OriginalSource==overlay && !busy) CloseDetails();
            };
            Click("Open",()=>Run("启动 VS Code",async ()=>{
                await service.Call("open",new {id=detail.id});
                Txt("Feedback").Text="已请求 VS Code 打开项目";
            }));
            Click("Star",()=>Save(new {id=detail.id, favorite=!detail.favorite},"已更新收藏"));
            Click("SaveTags",()=>{
                var tags=Get<TextBox>("TagInput").Text.Split(',','，').Select(t=>t.Trim()).Where(t=>t.Length>0).ToArray();
                Save(new {id=detail.id,tags},"标签已保存",true);
            });
            Click("Inspect",()=>Run("识别环境",async ()=>{
                await RefreshIndex("环境与依赖已刷新");
            }));
            Click("Assistant",()=>OpenTool("ai","AI 辅助"));
            Click("More",()=>OpenTool("snapshot","快照与方案"));
            Click("Remove",()=>{
                if(MessageBox.Show(window,"从项目库移除 "+detail.Title+"？源码与环境将保留。","确认移除",
                    MessageBoxButton.YesNo,MessageBoxImage.Warning,MessageBoxResult.No)!=MessageBoxResult.Yes) return;
                Run("移除项目",async ()=>{
                    await service.Call("remove",new {id=detail.id,confirm=true});
                    CloseDetails();
                    search.Clear(); tag=null; offset=0;
                    await Load(service.Root);
                    Notice("已从项目库移除，源码与环境已保留");
                });
            });
        }
        void Save(object fields,string note,bool updateTags=false) {
            Run("保存项目",async ()=>{
                string id=detail.id;
                await service.Call("update",fields);
                await Load(service.Root);
                var updated=library.FirstOrDefault(c=>c.id==id);
                if(updated==null) { CloseDetails(); return; }
                detail=updated;
                Art.Favorite(Btn("Star"),detail.favorite,detail.favorite ? "已收藏" : "收藏");
                if(updateTags) Get<TextBox>("TagInput").Text=String.Join("，",detail.tags);
                Txt("Feedback").Text=note;
            });
        }
        async Task Details(Card c) {
            var members=(await service.Call("members",new {id=c.id})).components;
            if(members.Length==0) throw new InvalidOperationException("项目已移除，请刷新项目库");
            var cached=await service.Call("environmentSummary",new {id=c.id});
            wheel.Stop();
            detail=c;
            Txt("DetailTitle").Text=c.Title;
            string location=c.project=="." ? service.Root : System.IO.Path.Combine(service.Root,c.project);
            Txt("Identity").Text=location;
            Txt("Identity").ToolTip=location+"\n项目 ID  "+c.id;
            Txt("DetailTitle").ToolTip=c.Title;
            Txt("Feedback").Text="";
            Get<TextBox>("TagInput").Text=String.Join("，",c.tags);
            Art.Favorite(Btn("Star"),c.favorite,c.favorite ? "已收藏" : "收藏");
            Btn("Inspect").IsEnabled=!c.sleeping;
            components=members;
            Section("Overview");
            Get<ScrollViewer>("Overview").ScrollToTop();
            Dependencies(cached);
            Get<Grid>("Workspace").IsEnabled=false;
            Show("Overlay",true);
            Motion.Enter(Get<StackPanel>("DetailHeader"),true);
            System.Windows.Input.FocusManager.SetFocusedElement(window,Btn("CloseDetail"));
        }
        Component[] components;
        void Section(string name) {
            foreach(var key in new[]{"Overview","Index","Plans","Activity","Access"}) {
                Show(key,key==name);
                Btn(key+"Tab").Style=Style(key==name ? "SelectedTab" : "Tab");
            }
            ClearActivity();
            ClearAccess();
            SetIndexActive(name=="Index");
            if(Get<Grid>("Overlay").IsVisible) Motion.Enter(Get<FrameworkElement>(name));
            Txt("Feedback").Text="";
            if(name!="Plans") ClearPlan();
        }
        async Task RefreshIndex(string message,Result report=null) {
            if(report==null) report=await service.Call("inspect",new {id=detail.id,summaryOnly=true});
            Dependencies(report);
            Txt("Feedback").Text=message+(report.snapshotWarnings!=null && report.snapshotWarnings.Length>0
                ? " · 自动快照警告 "+String.Join(" / ",report.snapshotWarnings) : "");
        }
        void RenderMembers(Component[] observations) {
            var panel=Get<StackPanel>("Members");
            panel.Children.Clear();
            foreach(var member in components) {
                string directory=member.directory;
                var check=observations==null ? null : observations.FirstOrDefault(m=>m.directory==directory);
                var box=new StackPanel();
                var header=new DockPanel();
                var open=new Button {Content="用 VS Code 打开组件",IsEnabled=check==null || check.available};
                open.Click+=delegate {
                    Run("启动 VS Code",async ()=>{
                        await service.Call("open",new {id=detail.id,directory});
                        Txt("Feedback").Text="已请求 VS Code 打开 "+directory;
                    });
                };
                DockPanel.SetDock(open,Dock.Right);
                header.Children.Add(open);
                header.Children.Add(new TextBlock {Text=directory,FontWeight=FontWeights.SemiBold,VerticalAlignment=VerticalAlignment.Center,TextWrapping=TextWrapping.Wrap});
                box.Children.Add(header);
                foreach(var e in member.evidence ?? new Dictionary<string,string[]>())
                    Note(box,e.Key+"    "+String.Join(" · ",e.Value));
                if(check!=null) {
                    if(!check.available) Note(box,"目录不可用",Palette.Warning);
                    foreach(var o in check.observations ?? new Observation[0]) {
                        foreach(var f in o.findings) Note(box,f);
                        if(o.found.Length>0) Note(box,"已发现    "+String.Join(" · ",o.found));
                        if(o.missing.Length>0) Note(box,"未发现    "+String.Join(" · ",o.missing),Palette.Warning);
                    }
                }
                panel.Children.Add(new Border {Style=Style("Tile"),Padding=new Thickness(16,10,16,14),Margin=new Thickness(0,0,0,9),Child=box});
            }
        }
        void Note(StackPanel box,string text,string color=Palette.Muted) {
            box.Children.Add(new TextBlock {Text=text,Foreground=Art.Ink(color),TextWrapping=TextWrapping.Wrap,Margin=new Thickness(0,6,0,0)});
        }
        static string When(long seconds) {
            return DateTimeOffset.FromUnixTimeSeconds(seconds).LocalDateTime.ToString("yyyy-MM-dd HH:mm:ss");
        }
        void CloseDetails() {
            if(detail==null) return;
            detail=null;
            Show("Overlay",false);
            Get<Grid>("Workspace").IsEnabled=true;
            ClearPlan();
            ClearIndex();
            ClearActivity();
            ClearAccess();
            components=null;
            Get<StackPanel>("Members").Children.Clear();
            if(previousFocus!=null) previousFocus.Focus();
            previousFocus=null;
        }
    }
}
