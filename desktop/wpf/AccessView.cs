using System;
using System.Collections.Generic;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;

namespace Firem {
    internal sealed partial class Shell {
        AccessSession access;
        static readonly Dictionary<string,string> accessLabels=new Dictionary<string,string>{
            {"pending","待审批"},{"rejected","已拒绝"},{"expired","已过期"},{"sending","发送中"},
            {"done","已完成"},{"failed","失败"},{"revoked","已撤销"},{"active","有效"},
            {"allowed","已允许"},{"denied","已拒绝"},{"invalid","无效请求"},
            {"manual","手动"},{"tray","托盘"},{"service","系统服务"},{"switching","切换中"},
            {"online","在线"},{"stale","心跳超时"},{"offline","离线"},
            {"grant_metadata","授予项目只读权限"},{"grant_diagnostics","授予依赖诊断权限"},
            {"revoke_project","撤销项目授权"},{"older","低于当前版本"},{"same","与当前版本一致"},{"newer","高于当前版本"}
        };
        static string AccessLabel(string value) {
            string label;
            return accessLabels.TryGetValue(value ?? "",out label) ? label : value;
        }
        void WireAccess() {
            Click("AccessTab",()=>{
                Section("Access");
                access=new AccessSession(new AccessService(service,detail.id));
                AccessPage(null,0);
            });
            Click("AccessHome",()=>AccessPage(null,0));
            Click("AccessAI",()=>AccessPage("ai",0));
            Click("AccessGrants",()=>AccessPage("grants",0));
            Click("AccessAudit",()=>AccessPage("mcp",0));
            Click("AccessRefresh",()=>AccessPage(access.Kind,0));
            Click("AccessPrevious",()=>AccessPage(access.Kind,access.Page.offset-AccessSession.Size));
            Click("AccessNext",()=>AccessPage(access.Kind,access.Page.nextOffset.Value));
            Click("AccessCancel",()=>{access.Cancel();Show("AccessConfirm",false);});
            Click("AccessSubmit",()=>Run("提交权限变更",async ()=>{
                string kind=access.Kind;
                Show("AccessConfirm",false);
                string message;
                try {
                    await access.Submit();
                    message=kind=="ai" ? "AI 请求已拒绝" : "已撤销此项目授权";
                } catch(Exception e) {message=e.Message;}
                try {await ReadAccess(kind,0);}
                catch(Exception e) {message+=" · 刷新失败，"+e.Message;}
                Txt("Feedback").Text=message;
            }));
        }
        void ClearAccess() {
            if(access!=null) access.Dispose();
            access=null;
            Show("AccessConfirm",false);
            Get<StackPanel>("AccessBody").Children.Clear();
        }
        void AccessPage(string kind,int offset) {
            Run("读取权限与服务",()=>ReadAccess(kind,offset));
        }
        async Task ReadAccess(string kind,int offset) {
            Txt("Feedback").Text="";
            Show("AccessConfirm",false);
            Show("AccessPager",false);
            var box=Get<StackPanel>("AccessBody");
            box.Children.Clear();
            Get<ScrollViewer>("AccessScroll").ScrollToTop();
            string selected=kind==null ? "AccessHome" : kind=="ai" ? "AccessAI" : kind=="grants" ? "AccessGrants" : "AccessAudit";
            foreach(string key in new[]{"AccessHome","AccessAI","AccessGrants","AccessAudit"})
                Btn(key).Style=Style(key==selected ? "SelectedTab" : "Tab");
            await access.Load(kind,offset);
            if(kind==null) {RenderStatus(box,access.Status);return;}
            var page=access.Page;
            Show("AccessPager",page.total>AccessSession.Size);
            Btn("AccessPrevious").IsEnabled=page.offset>0;
            Btn("AccessNext").IsEnabled=page.nextOffset.HasValue;
            Txt("AccessPage").Text=(page.offset+1)+" – "+(page.offset+page.items.Length)+" / "+page.total;
            Note(box,"本项目记录    ·    "+page.total,Palette.Accent);
            foreach(var entry in page.items) {
                var line=new DockPanel {Margin=new Thickness(0,12,0,0)};
                if(access.CanChange(entry)) {
                    var change=new Button {Content=kind=="ai" ? "拒绝请求" : "撤销项目授权",VerticalAlignment=VerticalAlignment.Center};
                    change.Click+=delegate {
                        access.Select(entry);
                        Txt("AccessWarning").Text=kind=="ai" ? "拒绝 "+entry.model+" 的请求 "+entry.planId+"？" :
                            "撤销「"+entry.label+"」对当前项目的访问？其他项目授权保留。\n"+entry.clientId;
                        Btn("AccessSubmit").Content=kind=="ai" ? "确认拒绝" : "确认撤销";
                        Show("AccessConfirm",true);
                    };
                    DockPanel.SetDock(change,Dock.Right);
                    line.Children.Add(change);
                }
                string description=kind=="ai" ? entry.model+"    L"+entry.level+(entry.source ? "    含源码" : "    不含源码")+
                    (entry.tokens.HasValue ? "    "+entry.tokens+" tokens" : "") :
                    (entry.label ?? "未识别客户端")+"    "+(kind=="grants" ? (entry.dependencies ? "含依赖诊断" : "项目元数据") : AccessLabel(entry.operation));
                if(entry.expiresAt.HasValue && (entry.status=="active" || entry.status=="pending"))
                    description+="\n到期    "+When(entry.expiresAt.Value);
                line.Children.Add(new TextBlock {Text=When(entry.created)+"    "+AccessLabel(entry.status)+"\n"+description,
                    TextWrapping=TextWrapping.Wrap,Margin=new Thickness(0,0,12,0)});
                box.Children.Add(line);
            }
        }
        void RenderStatus(StackPanel box,WorkspaceStatus status) {
            var model=status.ai;
            Note(box,"项目权限",Palette.Accent);
            Note(box,model.provider+"    "+model.model+"    L"+model.level+"    ·    过去 24 小时 "+model.used+" / "+model.dailyLimit+"    ·    待审批 "+model.pending);
            Note(box,"MCP 有效授权 "+status.mcp.active+" 项    ·    含依赖诊断 "+status.mcp.diagnostics+" 项");
            var bg=status.background;
            Note(box,"工作区后台服务",Palette.Accent);
            Note(box,AccessLabel(bg.mode)+(bg.mode=="manual" ? "" : "    ·    "+AccessLabel(bg.state))+
                 (bg.watching ? "    ·    监听中" : "")+(bg.heartbeat.HasValue ? "    ·    最近心跳 "+When(bg.heartbeat.Value) : ""));
            Note(box,"排队 "+bg.queued+"    ·    运行 "+bg.running+"    ·    失败或中断 "+bg.failed+
                (bg.nextDue.HasValue ? "    ·    下次定时检查 "+When(bg.nextDue.Value) : ""));
            if(!String.IsNullOrEmpty(bg.warning)) Note(box,bg.warning,Palette.Warning);
            var m=status.maintenance;
            Note(box,"工作区迁移与更新",Palette.Accent);
            Note(box,m.projects+" 个项目    ·    "+m.sleeping+" 个休眠    ·    "+
                (m.canExport ? "可导出备份" : "请先唤醒项目再导出")+(m.emptyTarget ? "" : "    ·    导入需要空工作区"));
            Note(box,m.version+"    "+m.platform+"    ·    "+(!m.verificationConfigured ? "未配置更新密钥" : m.testKey ? "测试更新密钥" : "已配置更新密钥"));
            var files=new StackPanel {Orientation=Orientation.Horizontal,Margin=new Thickness(0,14,0,0)};
            foreach(bool backup in new[]{true,false}) {
                var button=new Button {Content=backup ? "检查迁移备份" : "验证更新包",Margin=new Thickness(0,0,8,0)};
                button.Click+=delegate {InspectAccessFile(backup);};
                files.Children.Add(button);
            }
            box.Children.Add(files);
            Note(box,"仅检查文件，不会导入备份或运行安装包。");
        }
        void InspectAccessFile(bool backup) {
            var picker=new Microsoft.Win32.OpenFileDialog {Filter=backup ? "FIREM 备份|*.json" : "FIREM 更新包|*.exe;*.zip",CheckFileExists=true};
            if(picker.ShowDialog(window)!=true) return;
            Run("检查本地文件",async ()=>{
                var r=await access.InspectFile(picker.FileName,backup);
                Txt("Feedback").Text=backup ? "备份结构检查通过    "+r.projects+" 个项目 · "+r.components+" 个组件 · "+r.rules+" 条规则。导入前仍需预览。" :
                    r.filename+"    ·    "+AccessLabel(r.relation)+"    ·    "+(r.testKey ? "测试密钥验证通过" : "更新签名验证通过");
            });
        }
    }
}
