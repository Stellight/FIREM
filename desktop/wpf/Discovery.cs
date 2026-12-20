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
        bool syncingSelection;
        Component[] preview;
        HashSet<string> parents,existing;
        readonly HashSet<string> selected=new HashSet<string>();
        readonly List<Component> matches=new List<Component>();

        void Scan() {
            if(service.Root==null) { Choose(); return; }
            if(selected.Count>0 && MessageBox.Show(window,"重新扫描会清除当前勾选和分组调整。继续吗？","重新扫描",
                MessageBoxButton.OKCancel,MessageBoxImage.Question,MessageBoxResult.Cancel)!=MessageBoxResult.OK) return;
            Run("正在扫描",async () => {
                bool fast=Get<CheckBox>("Fast").IsChecked==true;
                var result=await service.Call("scan",new {everything=fast, instance=fast ? Get<TextBox>("Instance").Text.Trim() : ""});
                var groups=(await service.Call("groups")).groups.ToDictionary(g=>g[0],g=>g[1]);
                preview=result.components;
                selected.Clear();
                existing=new HashSet<string>(groups.Keys);
                parents=new HashSet<string>(preview.SelectMany(c=>new[]{c.directory,c.project}));
                foreach(var c in preview) {
                    string group;
                    if(groups.TryGetValue(c.directory,out group) && parents.Contains(group)) c.project=group;
                }
                Txt("Origin").Text=result.source=="everything" ? "Everything · 已核实候选" :
                    result.fallback!=null ? "Everything 不可用，已使用原生扫描" : "原生扫描";
                if(result.skipped>0) Notice("已跳过 "+result.skipped+" 个无权访问或已消失的目录。");
                offset=0; search.Clear(); SetView(true);
            });
        }
        void Import() {
            if(preview==null || selected.Count==0) return;
            Run("正在导入",async () => {
                var components=preview.Where(c=>selected.Contains(c.directory))
                    .Select(c=>new {directory=c.directory,project=c.project}).ToArray();
                var saved=await service.Call("import",new {components});
                selected.Clear();
                tag=null;
                if(favorites) Btn("Favorites").RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                await Load(service.Root);
                Notice("已导入 "+saved.imported+" 个组件");
            });
        }
        void UpdateSelection() {
            syncingSelection=true;
            Get<CheckBox>("SelectAll").IsChecked=matches.Count>0 && matches.All(c=>selected.Contains(c.directory));
            syncingSelection=false;
            Btn("Import").IsEnabled=selected.Count>0;
            Btn("Import").Content="导入所选 ("+selected.Count+")";
        }
        void PickGroup(Component c,Button owner) {
            var menu=new ContextMenu {Style=Style("Menu"),PlacementTarget=owner,Placement=PlacementMode.Bottom};
            foreach(var group in parents.Where(p=>p=="." || p==c.directory || c.directory.StartsWith(p+"/",StringComparison.Ordinal)).OrderBy(p=>p.Length)) {
                var item=new MenuItem { Header=group,IsChecked=group==c.project };
                item.Click+=delegate {
                    c.project=group;
                    owner.Content=group+"   ⌄";
                    owner.ToolTip=group;
                };
                menu.Items.Add(item);
            }
            menu.IsOpen=true;
        }
        int RenderCandidates(string query,int start) {
            var panel=Get<StackPanel>("Candidates");
            panel.Children.Clear();
            matches.Clear();
            if(preview==null) return 0;
            foreach(var c in preview) {
                if(query.Length>0 && !new[]{c.directory,c.project}.Concat(c.evidence.Keys).Concat(c.evidence.Values.SelectMany(v=>v))
                    .Any(s=>s.IndexOf(query,StringComparison.OrdinalIgnoreCase)>=0)) continue;
                matches.Add(c);
            }
            foreach(var c in matches.Skip(start).Take(PageSize)) {
                var row=new DockPanel();
                var check=new CheckBox {IsChecked=selected.Contains(c.directory),Margin=new Thickness(0,0,16,0)};
                AutomationProperties.SetName(check,c.directory);
                var box=new Border { Style=Style("Tile"),Child=row,Padding=new Thickness(16),Margin=new Thickness(0,0,0,9) };
                box.BorderBrush=Art.Ink(check.IsChecked==true ? Palette.Cyan : Palette.Line);
                RoutedEventHandler changed=delegate {
                    if(check.IsChecked==true) selected.Add(c.directory); else selected.Remove(c.directory);
                    box.BorderBrush=Art.Ink(check.IsChecked==true ? Palette.Cyan : Palette.Line);
                    UpdateSelection();
                };
                check.Checked+=changed;
                check.Unchecked+=changed;
                row.Children.Add(check);
                var group=new Button { Content=c.project+"   ⌄",ToolTip=c.project,MaxWidth=166,FontSize=12,VerticalAlignment=VerticalAlignment.Center };
                AutomationProperties.SetName(group,"所属项目 "+c.directory);
                group.Click+=delegate { PickGroup(c,group); };
                DockPanel.SetDock(group,Dock.Right); row.Children.Add(group);
                var kinds=new TextBlock { Text=String.Join(" · ",c.evidence.Keys),Foreground=Art.Ink(Palette.Accent),VerticalAlignment=VerticalAlignment.Center,Margin=new Thickness(12,0,20,0),FontSize=12 };
                DockPanel.SetDock(kinds,Dock.Right); row.Children.Add(kinds);
                var labels=new StackPanel();
                labels.Children.Add(new TextBlock {Text=c.directory+(existing.Contains(c.directory) ? "   ·   已导入" : ""),FontSize=15,FontWeight=FontWeights.SemiBold,TextTrimming=TextTrimming.CharacterEllipsis});
                labels.Children.Add(new TextBlock {Text=String.Join(" · ",c.evidence.Values.SelectMany(v=>v)),Style=Style("Small"),Margin=new Thickness(0,5,0,0)});
                row.Children.Add(labels);
                panel.Children.Add(box);
            }
            UpdateSelection();
            return matches.Count;
        }
    }
}
