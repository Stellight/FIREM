using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Automation;

namespace Firem {
    internal sealed partial class Shell {
        DockPanel toolPanel;
        StackPanel body;
        TextBlock toolError;
        ScrollViewer toolScroll;
        Func<Task> refreshTool;
        void OpenTool(string key,string title) {
            if(toolPanel!=null || busy) return;
            wheel.Stop();
            toolPanel=new DockPanel {Background=Art.Ink(Palette.Paper),LastChildFill=true};
            Grid.SetRowSpan(toolPanel,2);
            ((Grid)window.Content).Children.Add(toolPanel);
            Get<Grid>("Workspace").IsEnabled=Get<Grid>("Overlay").IsEnabled=false;
            toolError=new TextBlock {Foreground=Art.Ink(Palette.Warning),TextWrapping=TextWrapping.Wrap,Margin=new Thickness(32,6,32,8)};
            var header=new DockPanel {Margin=new Thickness(32,16,22,16)};
            var commands=new WrapPanel();
            DockPanel.SetDock(commands,Dock.Right);
            header.Children.Add(commands);
            var back=Command(header,"返回工作区",()=>{CloseTool(); return Task.CompletedTask;});
            back.Style=Style("Ghost");
            var divider=new TextBlock {Text=" / ",Foreground=Art.Ink(Palette.Muted),VerticalAlignment=VerticalAlignment.Center,Margin=new Thickness(0,0,16,0)};
            header.Children.Add(divider);
            header.Children.Add(new TextBlock {Text=title+(detail==null ? "" : "    ·    "+detail.Title),FontSize=21,FontWeight=FontWeights.SemiBold,
                Foreground=Art.Ink(Palette.Text),VerticalAlignment=VerticalAlignment.Center,TextTrimming=TextTrimming.CharacterEllipsis});
            var bar=new Border {CornerRadius=new CornerRadius(8),Child=header,BorderBrush=Art.Ink(Palette.Line),BorderThickness=new Thickness(0,0,0,1)};
            toolPanel.Children.Add(bar); DockPanel.SetDock(bar,Dock.Top);
            toolPanel.Children.Add(toolError); DockPanel.SetDock(toolError,Dock.Top);
            body=new StackPanel {Margin=new Thickness(36,4,36,32),MaxWidth=1040};
            toolScroll=new ScrollViewer {Content=body,VerticalScrollBarVisibility=ScrollBarVisibility.Auto};
            toolPanel.Children.Add(toolScroll);
            switch(key) {
                case "resources": refreshTool=ResourcesPage; break;
                case "snapshot": refreshTool=SnapshotPage; break;
                case "ai": refreshTool=AssistantPage; break;
                case "mcp": refreshTool=McpPage; break;
                case "automation": refreshTool=AutomationPage; break;
                default: refreshTool=MaintenancePage; break;
            }
            Command(commands,"重新读取",refreshTool);
            Motion.Enter(toolPanel);
            Run(title,refreshTool);
        }
        void CloseTool() {
            ((Grid)window.Content).Children.Remove(toolPanel);
            toolPanel=null; body=null; toolError=null; toolScroll=null; refreshTool=null;
            Get<Grid>("Overlay").IsEnabled=true;
            Get<Grid>("Workspace").IsEnabled=detail==null;
        }
        void ResetPage(string intro) {
            body.Children.Clear(); toolScroll.ScrollToTop(); toolError.Text="";
            body.Children.Add(new TextBlock { Text=intro,TextWrapping=TextWrapping.Wrap,FontSize=15,Foreground=Art.Ink(Palette.Accent),
                Margin=new Thickness(0,0,0,14),FontWeight=FontWeights.SemiBold });
            Motion.Enter(body);
        }
        void ToolHeading(string title) {
            body.Children.Add(new TextBlock {Text=title,FontSize=17,FontWeight=FontWeights.SemiBold,Margin=new Thickness(0,19,0,5)});
        }
        WrapPanel ItemLine(string title,string description) {
            var line=new DockPanel();
            var actions=new WrapPanel {VerticalAlignment=VerticalAlignment.Center};
            DockPanel.SetDock(actions,Dock.Right); line.Children.Add(actions);
            var labels=new StackPanel {VerticalAlignment=VerticalAlignment.Center,Margin=new Thickness(0,0,16,0)};
            labels.Children.Add(new TextBlock {Text=title,FontWeight=FontWeights.SemiBold,TextWrapping=TextWrapping.Wrap});
            labels.Children.Add(new TextBlock {Text=description,Foreground=Art.Ink(Palette.Muted),FontSize=13,
                Margin=new Thickness(0,4,0,0),TextWrapping=TextWrapping.Wrap});
            line.Children.Add(labels);
            body.Children.Add(new Border {CornerRadius=new CornerRadius(8),Child=line,BorderBrush=Art.Ink(Palette.Line),BorderThickness=new Thickness(0,0,0,1),
                Padding=new Thickness(0,10,0,10)});
            return actions;
        }
        Button ItemCommand(Panel row,string action,string subject,Func<Task> work,bool danger=false) {
            var button=Command(row,action,work);
            button.Style=Style("Ghost");
            button.Foreground=Art.Ink(danger ? Palette.Danger : Palette.Accent);
            AutomationProperties.SetName(button,action+" "+subject);
            return button;
        }
        WrapPanel ToolRow() {
            var row=new WrapPanel {Margin=new Thickness(0,6,0,4)};
            body.Children.Add(row); return row;
        }
        Button Command(Panel row,string text,Func<Task> work) {
            var b=new Button {Content=text,Margin=new Thickness(0,4,10,4)};
            b.Click+=delegate { if(toolError!=null) toolError.Text=""; Run(text,work); };
            row.Children.Add(b); return b;
        }
        Button PrimaryCommand(Panel row,string text,Func<Task> work) {
            var b=Command(row,text,work);
            b.Style=Style("Primary");
            return b;
        }
        T Field<T>(Panel row,string title,T input) where T:Control {
            var box=new StackPanel {Margin=new Thickness(0,2,12,4)};
            Note(box,title);
            AutomationProperties.SetName(box.Children[0],title+"说明");
            input.MinWidth=125; input.MinHeight=36; input.Margin=new Thickness(0,5,0,0);
            AutomationProperties.SetName(input,title);
            box.Children.Add(input); row.Children.Add(box); return input;
        }
        TextBox Input(Panel row,string title,object value,int width=175) {
            return Field(row,title,new TextBox {Text=Convert.ToString(value),Width=width});
        }
        ComboBox Options(Panel row,string title,IEnumerable<string> labels,int index=0) {
            var combo=Field(row,title,new ComboBox {ItemsSource=labels.ToArray(),MaxWidth=490});
            if(combo.Items.Count>0) combo.SelectedIndex=Math.Max(0,index);
            return combo;
        }
        CheckBox Toggle(Panel row,string title,bool value=false) {
            var c=new CheckBox {Content=title,IsChecked=value,Margin=new Thickness(0,10,16,5),Foreground=Art.Ink(Palette.Text)};
            row.Children.Add(c); return c;
        }
        bool Confirm(string text) {
            return MessageBox.Show(window,text,"确认操作",MessageBoxButton.YesNo,MessageBoxImage.Warning,MessageBoxResult.No)==MessageBoxResult.Yes;
        }
        void Output(string text) {
            body.Children.Add(new TextBox {IsReadOnly=true,Text=text,TextWrapping=TextWrapping.Wrap,MaxHeight=320,
                VerticalScrollBarVisibility=ScrollBarVisibility.Auto,Margin=new Thickness(0,10,0,6)});
        }
        async Task ReviewOperation(string id,string kind,OperationPreview plan) {
            var card=library.Single(c=>c.id==id);
            CloseTool();
            if(detail==null) await Details(card);
            Section("Activity");
            activity=new ActivitySession(id,new ActivityService(service,id));
            await LoadRecords(kind,0);
            var entry=activity.Page.items.SingleOrDefault(i=>i.planId==plan.planId);
            if(entry==null) throw new InvalidOperationException("请刷新操作记录并核对计划 "+plan.planId);
            await OpenRecord(entry);
        }
    }
}
