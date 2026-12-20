using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;

namespace Firem {
    internal sealed partial class Shell {
        readonly List<Card> page=new List<Card>(PageSize);
        int shown;
        bool resettingSearch;
        void UpdateHint() {
            Txt("KeyHint").Text=search.Text.Length>0 ? "Esc  清空搜索" :
                discovering ? "Esc  返回项目库" :
                Get<Border>("SearchFrame").Visibility==Visibility.Visible ? "Ctrl + K  搜索项目" : "";
        }
        void SetView(bool scan) {
            bool switching=discovering!=scan;
            discovering=scan;
            if(switching) {
                resettingSearch=true;
                try { search.Clear(); }
                finally { resettingSearch=false; }
                offset=0;
            }
            bool welcome=service.Root==null || (scan ? preview==null : library.Length==0);
            foreach(string key in new[]{"library","scan"}) {
                var b=navigation[key];
                bool active=scan==(key=="scan");
                b.FontWeight=active ? FontWeights.SemiBold : FontWeights.Normal;
                b.BorderThickness=new Thickness(3,0,0,0);
                b.BorderBrush=active ? Art.Ink(Palette.Cyan) : Brushes.Transparent;
                b.Background=Art.Ink(active ? Palette.Tint : "#00ffffff");
                b.Foreground=Art.Ink(active ? Palette.Accent : Palette.Muted);
                ((System.Windows.Shapes.Path)((DockPanel)b.Content).Children[0]).Stroke=b.Foreground;
            }
            Txt("Crumb").Text=scan ? "发现项目" : "项目库";
            Txt("Hint").Text=scan ? "搜索名称、路径或技术栈" : "搜索项目、技术栈或标签";
            Txt("Kicker").Text=scan ? "项目发现" : "本地工作区";
            Txt("Greeting").Text=service.Root==null ? "欢迎使用 FIREM" : scan ? "发现项目" : "工作区已就绪";
            Txt("Guide").Text=service.Root==null ? "选择一个本地文件夹，开始管理你的开发项目。" : "扫描工作区，预览识别到的项目和组件。";
            Show("Options",service.Root!=null);
            Btn("Begin").Content=service.Root==null ? "选择工作区    →" : "扫描工作区    →";
            AutomationProperties.SetName(Btn("Begin"),!welcome ? "开始发现" : service.Root==null ? "选择工作区" : "扫描工作区");
            Show("SearchFrame",service.Root!=null && !welcome);
            Show("Welcome",welcome); Show("Results",!welcome);
            Show("Filters",!scan); Show("Cards",!scan);
            Show("ScanTools",scan); Show("Import",scan); Show("Candidates",scan);
            Txt("Heading").Text=scan ? "扫描预览" : "项目库";
            Btn("Discover").Content=scan ? "↻   重新扫描" : "＋   发现项目";
            AutomationProperties.SetName(Btn("Discover"),scan ? "重新扫描" : "扫描工作区");
            Btn("Tags").Content=(tag ?? "全部标签")+"    ⌄";
            if(scan) Show("Expand",false);
            if(!scan) {
                matches.Clear();
                if(selected.Count==0) {
                    preview=null;
                    existing=null;
                    parents=null;
                }
                Get<StackPanel>("Candidates").Children.Clear();
            }
            UpdateHint();
            Render(offset);
            if(switching) Motion.Enter(area);
        }
        void TagMenu() {
            var menu=new ContextMenu {Style=Style("Menu"), PlacementTarget=Btn("Tags"),Placement=PlacementMode.Bottom };
            foreach(var value in new string[]{null}.Concat(library.SelectMany(c=>c.tags).Distinct().OrderBy(t=>t))) {
                var item=new MenuItem { Header=value ?? "全部标签",IsChecked=tag==value };
                item.Click+=delegate {
                    tag=value; Btn("Tags").Content=(tag ?? "全部标签")+"    ⌄"; Render(0);
                };
                menu.Items.Add(item);
            }
            menu.IsOpen=true;
        }
        void Render(int start) {
            if(start<0) start=0;
            string needle=search.Text.Trim();
            int total=0, components=0;
            page.Clear(); shown=0;
            if(discovering) {
                total=RenderCandidates(needle,start);
                Txt("Summary").Text="共 "+total+" 个组件";
            } else {
                foreach(var p in library) {
                    if(favorites && !p.favorite) continue;
                    if(tag!=null && !p.tags.Contains(tag)) continue;
                    if(needle.Length>0 && p.Keywords.IndexOf(needle,StringComparison.OrdinalIgnoreCase)<0) continue;
                    components+=p.count;
                    if(total++>=start && page.Count<PageSize) page.Add(p);
                }
                Txt("Summary").Text=total+" 个项目 · "+components+" 个组件 · 本地缓存";
                // Keep a bounded pool of buttons. Repaint only when the represented card changes.
                for(int i=Math.Min(12,page.Count);i<cards.Children.Count;i++) cards.Children[i].Visibility=Visibility.Collapsed;
                ExtendCards();
            }
            if(start>0 && total<=start) { Render(0); return; }
            offset=start;
            Show("Empty",total==0);
            Show("Pager",total>PageSize);
            Btn("Previous").IsEnabled=start>0;
            Btn("Next").IsEnabled=start+PageSize<total;
            Txt("Page").Text=(start+1)+"–"+Math.Min(start+PageSize,total)+" / "+total;
            wheel.Stop();
            area.ScrollToTop();
        }
        Button CreateCard() {
            var face=new CardFace {Height=98};
            var b=new Button { Content=face, HorizontalContentAlignment=HorizontalAlignment.Stretch,
                Background=Art.Ink(Palette.Paper),Margin=new Thickness(8),Padding=new Thickness(18),Height=136 };
            b.MouseEnter+=delegate { b.BorderBrush=Art.Ink(Palette.Cyan); };
            b.MouseLeave+=delegate { b.BorderBrush=Art.Ink(Palette.Line); };
            b.Click+=delegate {
                previousFocus=b;
                var card=face.Item;
                Run("读取项目",()=>Details(card));
            };
            b.GotKeyboardFocus+=delegate { b.BringIntoView(); };
            return b;
        }
        void ExtendCards() {
            int end=Math.Min(page.Count,shown+12);
            while(shown<end) {
                if(shown>=cards.Children.Count) cards.Children.Add(CreateCard());
                var button=(Button)cards.Children[shown];
                var face=(CardFace)button.Content;
                var item=page[shown++];
                if(face.Item!=item) {
                    face.Item=item;
                    AutomationProperties.SetName(button,item.Title);
                    string info=item.Title+" · "+String.Join("、",item.kinds)+" · "+item.count+" 个组件";
                    if(item.tags.Length>0) info+=" · "+String.Join("、",item.tags);
                    button.ToolTip=info;
                    AutomationProperties.SetHelpText(button,info);
                    face.InvalidateVisual();
                }
                button.Visibility=Visibility.Visible;
            }
            Show("Expand",shown<page.Count && !discovering);
        }
    }
}
