using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;

using System.Windows.Threading;
using Forms=System.Windows.Forms;

namespace Firem {
    internal sealed partial class Shell : IDisposable {
        readonly Service service;
        readonly Window window;
        readonly Forms.NotifyIcon tray=new Forms.NotifyIcon();
        readonly DispatcherTimer monitor=new DispatcherTimer { Interval=TimeSpan.FromSeconds(5) };
        readonly Dictionary<string,Button> navigation=new Dictionary<string,Button>();
        readonly List<UIElement> expanded=new List<UIElement>();
        readonly TextBox search;
        readonly ScrollViewer area;
        readonly WheelMotion wheel;
        readonly UniformGrid cards;
        bool collapsed, busy, exiting, discovering, favorites;
        string tag;
        int offset;
        const int PageSize=60;
        Card[] library=new Card[0];
        Card detail;
        Button previousFocus;

        [STAThread]
        static int Main(string[] args) {
            try {
                // The project library is mostly text and small vector shapes. Allow a per-launch
                // comparison with WPF's normal hardware selection on different adapters.
                if(!args.Contains("--auto-render"))
                    RenderOptions.ProcessRenderMode=System.Windows.Interop.RenderMode.SoftwareOnly;
                var app=new Application { ShutdownMode=ShutdownMode.OnMainWindowClose };
                using(var client=new Service())
                using(var shell=new Shell(client)) return app.Run(shell.window);
            } catch(Exception e) {
                MessageBox.Show(e.GetBaseException().Message,"FIREM 启动失败",MessageBoxButton.OK,MessageBoxImage.Error);
                return 1;
            }
        }
        T Get<T>(string key) where T:class { return (T)window.FindName(key); }
        Button Btn(string name) { return Get<Button>(name); }
        TextBlock Txt(string name) { return Get<TextBlock>(name); }
        Style Style(string key) { return (Style)window.FindResource(key); }
        void Show(string key,bool yes) { Get<UIElement>(key).Visibility=yes ? Visibility.Visible : Visibility.Collapsed; }
        void Click(string key,Action action) { Btn(key).Click+=delegate { action(); }; }

        Shell(Service client) {
            service=client;
            using(var stream=typeof(Shell).Assembly.GetManifestResourceStream("Shell.xaml"))
                window=(Window)XamlReader.Load(stream);
            Display.Attach(window);
            area=Get<ScrollViewer>("Area");
            wheel=new WheelMotion(area);
            window.DpiChanged+=delegate { wheel.Stop(); };
            search=Get<TextBox>("Search");
            cards=Get<UniformGrid>("Cards");
            Txt("Version").Text="FIREM v"+Forms.Application.ProductVersion;
            Get<Grid>("Landscape").Children.Add(new WorkspaceArt());
            Motion.Register();
            BuildNavigation();
            Step("open","扫描目录","识别清单、仓库和独立脚本",Palette.Accent);
            Step("library","核对组件","查看识别依据，调整项目分组",Palette.Accent);
            Step("check","选择导入","仅写入本地索引，保留原始文件",Palette.Accent);
            Click("Collapse",ToggleNavigation);
            Click("Dismiss",()=>Show("Notice",false));
            Click("Clear",()=>{search.Clear(); search.Focus();});
            Click("Begin",()=> { if(service.Root==null) Choose(); else Scan(); });
            Click("Discover",Scan);
            Art.Favorite(Btn("Favorites"),false,"仅看收藏");
            Click("Favorites",()=> {
                favorites=!favorites;
                var b=Btn("Favorites");
                Art.Favorite(b,favorites,"仅看收藏");
                b.Background=Art.Ink(favorites ? Palette.Tint : Palette.Paper);
                b.Foreground=Art.Ink(favorites ? Palette.Accent : Palette.Text);
                b.BorderBrush=Art.Ink(favorites ? Palette.Cyan : Palette.Line);
                Render(0);
            });
            Click("Tags",TagMenu);
            Click("Expand",()=> { while(shown<page.Count) ExtendCards(); });
            Click("Previous",()=>Render(offset-PageSize));
            Click("Next",()=>Render(offset+PageSize));
            search.TextChanged+=delegate {
                bool empty=search.Text.Length==0;
                Show("Hint",empty); Show("Shortcut",empty); Show("Clear",!empty);
                if(!resettingSearch) { UpdateHint(); Render(0); }
            };
            search.GotKeyboardFocus+=delegate { Get<Border>("SearchFrame").BorderBrush=Art.Ink(Palette.Accent); };
            search.LostKeyboardFocus+=delegate { Get<Border>("SearchFrame").BorderBrush=Art.Ink(Palette.Line); };
            cards.SizeChanged+=delegate { cards.Columns=Math.Max(1,(int)(cards.ActualWidth/266)); };
            area.ScrollChanged+=delegate {
                if (!discovering && area.VerticalOffset+area.ViewportHeight+240>=area.ExtentHeight) ExtendCards();
            };
            window.SizeChanged+=delegate { ShowTrayNote(); };
            window.PreviewKeyDown+=delegate(object sender,KeyEventArgs e) {
                if(busy) return;
                if(toolPanel!=null) { if(e.Key==Key.Escape) CloseTool(); return; }
                if(e.Key==Key.Escape) {
                    if(detail!=null) CloseDetails();
                    else if(search.Text.Length>0) search.Clear();
                    else if(discovering) Library();
                } else if(e.Key==Key.K && Keyboard.Modifiers==ModifierKeys.Control && detail==null) {
                    search.Focus(); search.SelectAll(); e.Handled=true;
                }
            };
            WireActions();
            tray.Text="FIREM · 项目库";
            tray.Icon=System.Drawing.Icon.ExtractAssociatedIcon(Forms.Application.ExecutablePath);
            tray.ContextMenu=new Forms.ContextMenu(new [] {
                new Forms.MenuItem("打开 FIREM",delegate { Restore(); }),
                new Forms.MenuItem("退出 FIREM",delegate { Quit(); })
            });
            tray.MouseClick+=delegate(object sender,Forms.MouseEventArgs e) { if(e.Button==Forms.MouseButtons.Left) Restore(); };
            tray.Visible=true;
            window.Closing+=delegate(object sender,System.ComponentModel.CancelEventArgs e) {
                if(!exiting) { e.Cancel=true; window.Hide(); }
            };
            Application.Current.SessionEnding+=delegate { exiting=true; };
            monitor.Tick+=delegate {
                if(!busy) try { service.CheckWorker(); } catch(Exception e) { Notice(e.Message); }
            };
            monitor.Start();
            window.Loaded+=delegate { Run("读取索引",()=>Load(service.Root)); };
        }
        void Restore() {

            window.Show();
            if(window.WindowState==WindowState.Minimized) window.WindowState=WindowState.Normal;
            window.Activate();
        }
        void Quit() {
            if(busy) { Restore(); return; }
            exiting=true;
            window.Close();
        }
        public void Dispose() {
            wheel.Stop();
            monitor.Stop();
            tray.Dispose();
        }
        void Notice(string text) {
            Txt("Message").Text=text;
            Show("Notice",!String.IsNullOrEmpty(text));
        }
        async void Run(string message,Func<Task> work) {
            if(busy) return;
            busy=true;
            Notice(null);
            var feedback=new System.Windows.Threading.DispatcherTimer {Interval=TimeSpan.FromMilliseconds(160)};
            feedback.Tick+=delegate {
                feedback.Stop();
                Txt("State").Text=message+"…";
                Get<System.Windows.Shapes.Ellipse>("ModeLight").Fill=Art.Ink(Palette.Cyan);
            };
            feedback.Start();
            window.IsEnabled=false;
            try { await work(); }
            catch(Exception e) {
                if(toolPanel!=null) toolError.Text=e.Message;
                else if(detail!=null) Txt("Feedback").Text=e.Message;
                else Notice(e.Message);
            } finally {
                feedback.Stop();
                Get<System.Windows.Shapes.Ellipse>("ModeLight").Fill=Art.Ink("#238273");
                window.IsEnabled=true;
                Txt("State").Text="本地模式";
                busy=false;
            }
        }
        void Choose() {
            using(var picker=new Forms.FolderBrowserDialog { Description="选择 FIREM 工作区",ShowNewFolderButton=false }) {
                if(picker.ShowDialog()==Forms.DialogResult.OK) {
                    string root=picker.SelectedPath;
                    Run("读取工作区",()=>Load(root));
                }
            }
        }
        void Library() { Run("刷新项目索引",()=>Load(service.Root)); }
        async Task Load(string root) {
            var data=root==null ? new Result {projects=new Card[0]} : await service.Call("library",null,root);
            bool changed=service.Root!=root || Txt("RootPath").Text!=root;
            service.UseLibrary(root,data.trayWorker);
            library=data.projects;
            string name=root==null ? "选择工作区" : new DirectoryInfo(root).Name;
            foreach(var c in library) {
                c.Title=c.project=="." ? name : c.project;
                c.Keywords=String.Join("\n",c.Title,c.search,String.Join("\n",c.tags),String.Join("\n",c.kinds));
                c.search=null;
            }
            navigation["open"].ToolTip=root ?? name;
            navTitle.Text=name;
            navCount.Text=library.Length.ToString();
            foreach(string key in new[]{"resources","mcp","automation","maintenance"})
                navigation[key].IsEnabled=root!=null;
            Txt("RootPath").Text=Txt("IntroPath").Text=root ?? "";
            Txt("RootPath").ToolTip=root;
            if(changed) {
                selected.Clear();
                tag=null;
                if(favorites) Btn("Favorites").RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                search.Clear();
                Get<CheckBox>("Fast").IsChecked=false;
                Get<TextBox>("Instance").Clear();
                offset=0;
            }
            if(tag!=null && !library.Any(p=>p.tags.Contains(tag))) tag=null;
            SetView(false);
        }
        TextBlock navTitle, navCount, trayNote;
        void ShowTrayNote() {
            trayNote.Visibility=!collapsed && window.ActualHeight>=650 ? Visibility.Visible : Visibility.Collapsed;
        }
        void Nav(string key,string text,Action action,bool bottom=false) {
            var b=new Button { Style=Style("Ghost"), Height=42, Margin=new Thickness(0,0,0,4),
                Padding=new Thickness(11,0,9,0), HorizontalContentAlignment=HorizontalAlignment.Stretch,
                ToolTip=text };
            AutomationProperties.SetName(b,text);
            var row=new DockPanel();
            var icon=Art.Icon(key,b.Foreground);
            row.Children.Add(icon);
            var label=new TextBlock { Text=text,Margin=new Thickness(12,0,0,0), VerticalAlignment=VerticalAlignment.Center,
                TextTrimming=TextTrimming.CharacterEllipsis };
            expanded.Add(label);
            if(key=="open") {
                navTitle=label;
                b.Height=45;
                b.Background=Art.Ink(Palette.Paper);
                b.BorderBrush=Art.Ink(Palette.Line);
                var arrow=Art.Icon("right",Art.Ink(Palette.Muted),12);
                DockPanel.SetDock(arrow,Dock.Right); row.Children.Add(arrow); expanded.Add(arrow);
            }
            if(key=="library" || key=="scan") {
                var count=new TextBlock { VerticalAlignment=VerticalAlignment.Center, FontSize=12,Opacity=.8 };
                DockPanel.SetDock(count,Dock.Right);
                row.Children.Add(count); expanded.Add(count);
                if(key=="library") navCount=count;
            }
            row.Children.Add(label);
            b.Content=row;
            b.Click+=delegate { action(); };
            Get<StackPanel>(bottom ? "Utilities" : "Navigation").Children.Add(b);
            navigation[key]=b;
        }
        void BuildNavigation() {
            expanded.Add(Txt("Brand"));
            Nav("open","选择工作区",Choose);
            var caption=new TextBlock { Style=Style("Small"), Text="工作台", Margin=new Thickness(12,20,0,10) };
            Get<StackPanel>("Navigation").Children.Add(caption); expanded.Add(caption);
            Nav("library","项目库",Library);
            Nav("scan","发现项目",()=>{Notice(null); SetView(true);});
            foreach(string key in new[]{"resources","mcp","automation","maintenance"}) {
                string label=key=="resources" ? "资源中心" : key=="mcp" ? "MCP 接入" : key=="automation" ? "后台与自动化" : "迁移与更新";
                Nav(key,label,()=>OpenTool(key,label),key=="maintenance");
                navigation[key].ToolTip=label;
                navigation[key].IsEnabled=false;
            }
            Nav("exit","退出 FIREM",Quit,true);
            trayNote=new TextBlock { Style=Style("Small"),Text="关闭窗口后驻留托盘",Margin=new Thickness(12,9,0,18) };
            Get<StackPanel>("Utilities").Children.Add(trayNote);
        }
        void ToggleNavigation() {
            collapsed=!collapsed;
            Get<ColumnDefinition>("SideWidth").Width=new GridLength(collapsed ? 70 : 212);
            ShowTrayNote();
            foreach(var el in expanded) el.Visibility=collapsed ? Visibility.Collapsed : Visibility.Visible;
        }
        void Step(string icon,string title,string text,string color) {
            var steps=Get<UniformGrid>("Steps");
            var box=new StackPanel();
            var header=new DockPanel();
            header.Children.Add(Art.Icon(icon,Art.Ink(color),24));
            header.Children.Add(new TextBlock { Text="0"+(steps.Children.Count+1), Style=Style("Small"),HorizontalAlignment=HorizontalAlignment.Right });
            box.Children.Add(header);
            box.Children.Add(new TextBlock { Text=title, FontSize=16,FontWeight=FontWeights.SemiBold,Margin=new Thickness(0,18,0,6) });
            box.Children.Add(new TextBlock { Text=text, Style=Style("Small"),FontSize=13,TextWrapping=TextWrapping.Wrap });
            steps.Children.Add(new Border {Style=Style("Tile"),Child=box,Padding=new Thickness(22),Margin=new Thickness(8,0,8,0)});
        }
    }
}
