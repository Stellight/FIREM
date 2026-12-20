using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Automation;

namespace Firem {
    public sealed class ModelConfig {
        public string provider,endpoint,model;
        public bool verified;
        public int projectLevel,modelLevel,maxTokens,dailyLimit;
    }
    public sealed class ModelInfo {
        public ModelConfig config;
        public string revision;
        public bool hasKey;
        public int level,used;
    }
    public sealed class Suggestion { public string name,version,code,constraint,installed,locked; }
    public sealed class Advice { public string summary; public Suggestion[] fixes,issues; }
    public sealed class Outgoing {
        public string planId,endpoint,model;
        public long expiresAt;
        public object body;
        public bool source;
        public int level;
    }
    public sealed class Client {
        public string label,id,state;
        public string[] projects;
        public bool dependencies;
        public long expires;
    }
    public sealed class AuditEvent { public long created; public string clientId,operation,project,outcome; }
    public sealed class GrantsReport {
        public Client[] clients;
        public AuditEvent[] history;
        public string command,token;
        public string[] args;
    }
    internal sealed partial class Shell {
        static string Json(object value) {
            return new System.Web.Script.Serialization.JavaScriptSerializer {MaxJsonLength=16777216}.Serialize(value);
        }
        async Task AssistantPage() {
            string id=detail.id;
            var data=await service.Query<ModelInfo>("ai",new {action="get",id});
            var cfg=data.config;
            ResetPage("已保存模型    "+cfg.model+"    ·    L"+data.level+"    ·    过去 24 小时 "+data.used+" / "+cfg.dailyLimit+"    ·    "+(data.hasKey ? "已保存密钥" : "无密钥"));
            if(indexes.Length>0) {
                var env=Options(ToolRow(),"诊断环境",indexes.Select(Title),Array.IndexOf(indexes,current));
                var row=ToolRow();
                var path=Input(row,"可选源码相对路径","",300);
                var start=Input(row,"起始行",1,125); var end=Input(row,"结束行",1,125);
                row=ToolRow();
                PrimaryCommand(row,"本地诊断",async ()=>{
                    var i=indexes[env.SelectedIndex];
                    ShowAdvice(i,await service.Query<Advice>("ai",new {id,action="local",selection=new {i.directory,i.runtime.scope}}));
                });
                Command(row,"预览外发内容",async ()=>{
                    var i=indexes[env.SelectedIndex];
                    var selection=new {i.directory,i.runtime.scope,source=path.Text.Length==0 ? null :
                        new {path=path.Text,start=int.Parse(start.Text),end=int.Parse(end.Text)}};
                    var p=await service.Query<Outgoing>("ai",new {id,action="preview",selection});
                    if(p.source!=(selection.source!=null) || p.body==null || String.IsNullOrEmpty(p.planId))
                        throw new InvalidOperationException("外发预览与选择不一致，请重新预览");
                    var review=new ReviewSession<Advice>(approve=>service.Query<Advice>("ai",
                        new {id,action="decide",p.planId,selection,approve,approveSource=approve && p.source}),p.source);
                    ResetPage(p.endpoint+"    "+p.model+"    L"+p.level+"    截止 "+When(p.expiresAt));
                    Output(Json(p.body));
                    var consent=p.source ? Toggle(ToolRow(),"我已核对并同意外发上述源码") : null;
                    var buttons=ToolRow();
                    Command(buttons,"拒绝外发",async ()=>{
                        buttons.IsEnabled=false;
                        await review.Submit(false);
                        await AssistantPage(); toolError.Text="已拒绝外发";
                    });
                    PrimaryCommand(buttons,"批准本次发送",async ()=>{
                        var pending=review.Submit(true,consent!=null && consent.IsChecked==true);
                        buttons.IsEnabled=false;
                        ShowAdvice(i,await pending);
                    });
                });
            } else Note(body,"请先识别环境，再进行诊断。");
            ToolHeading("模型配置");
            Note(body,"修改后需保存才生效。L0 禁用，L1 元数据，L2 最多 40 行源码，L3 最多 120 行。");
            var providers=new[]{"ollama","deepseek","compatible","codex"};
            var config=ToolRow();
            var provider=Options(config,"服务商",providers,Array.IndexOf(providers,cfg.provider));
            var endpoint=Input(config,"接口地址",cfg.endpoint,400); var model=Input(config,"模型",cfg.model);
            config=ToolRow();
            var key=Field(config,"密钥（留空保留）",new PasswordBox {Width=220});
            var clear=Toggle(config,"删除密钥");
            var trust=Toggle(config,"已核实模型和地址",cfg.verified);
            provider.SelectionChanged+=delegate {
                endpoint.Text=new[]{"http://127.0.0.1:11434/api/chat","https://api.deepseek.com/chat/completions","https://api.openai.com/v1/chat/completions","https://api.openai.com/v1/responses"}[provider.SelectedIndex];
                model.Text=new[]{"qwen2.5:7b","deepseek-chat","",""}[provider.SelectedIndex]; key.Clear();
            };
            endpoint.TextChanged+=delegate {trust.IsChecked=false;};
            model.TextChanged+=delegate {trust.IsChecked=false;};
            config=ToolRow();
            var levels=new[]{"L0","L1","L2","L3"};
            var project=Options(config,"项目权限",levels,cfg.projectLevel);
            var level=Options(config,"模型权限",levels,cfg.modelLevel);
            var daily=Input(config,"每日次数",cfg.dailyLimit); var tokens=Input(config,"最大输出令牌",cfg.maxTokens);
            PrimaryCommand(ToolRow(),"保存模型配置",async ()=>{
                var args=new Dictionary<string,object> {{"id",id},{"action","save"},{"revision",data.revision},
                    {"config",new {provider=providers[provider.SelectedIndex],model=model.Text,endpoint=endpoint.Text,verified=trust.IsChecked==true,
                        modelLevel=level.SelectedIndex,projectLevel=project.SelectedIndex,dailyLimit=int.Parse(daily.Text),maxTokens=int.Parse(tokens.Text)}}};
                if(clear.IsChecked==true || key.Password.Length>0) args["key"]=clear.IsChecked==true ? "" : key.Password;
                key.Clear();
                await service.Query<ModelInfo>("ai",args); await AssistantPage(); toolError.Text="模型配置已保存";
            });
        }
        void ShowAdvice(RuntimeIndex i,Advice data) {
            ResetPage("诊断结果    ·    修复建议需另行审批");
            Note(body,data.summary);
            foreach(var d in data.issues) Note(body,d.name+"    "+d.code+"    "+d.installed+"    "+(d.constraint ?? d.locked));
            foreach(var fix in data.fixes) Command(ToolRow(),"预览离线修复    "+fix.name+" → "+fix.version,async ()=>{
                var p=await service.Call("preview",new {detail.id,i.directory,i.runtime.scope,offline=true,changes=new[]{new {fix.name,fix.version}}});
                CloseTool(); Section("Plans"); ClearPlan(); await LoadPlans(p.planId);
            }).IsEnabled=Writable(i);
        }
        async Task McpPage() {
            var report=await service.Query<GrantsReport>("mcp",new {action="list"});
            ResetPage("MCP 只读接入    ·    通过 FIREM_MCP_TOKEN 注入令牌");
            Output(Json(new {report.command,report.args}));
            var row=ToolRow();
            var label=Input(row,"客户端名称",""); var days=Input(row,"有效天数",30);
            var deps=Toggle(row,"允许查看依赖和诊断");
            Note(body,"授权项目（可多选）");
            var projects=new ListBox {SelectionMode=SelectionMode.Multiple,ItemsSource=library.Select(c=>c.Title+"    "+c.id).ToArray(),Height=135};
            body.Children.Add(projects);
            PrimaryCommand(ToolRow(),"签发只读令牌",async ()=>{
                var ids=projects.SelectedItems.Cast<string>().Select(s=>library[projects.Items.IndexOf(s)].id).ToArray();
                if(ids.Length==0) throw new InvalidOperationException("请选择授权的项目");
                if(!Confirm("授权 "+label.Text+" 读取所选 "+ids.Length+" 个项目"+(deps.IsChecked==true ? "及依赖诊断" : "摘要")+"，有效期 "+days.Text+" 天？")) return;
                var issued=await service.Query<GrantsReport>("mcp",new {action="issue",confirm=true,label=label.Text,days=int.Parse(days.Text),dependencies=deps.IsChecked==true,projects=ids});
                ResetPage("令牌只显示一次，请安全保存。重新读取可查看授权。");
                Output(issued.token);
            });
            if(report.clients.Length>0) ToolHeading("客户端授权");
            foreach(var c in report.clients) {
                var actions=ItemLine(c.label,AccessLabel(c.state)+"    "+When(c.expires)+"    "+(c.dependencies ? "含依赖" : "仅摘要")+"    "+String.Join("、",c.projects));
                if(c.state=="active" || c.state=="empty") ItemCommand(actions,"撤销",c.label,async ()=>{
                    if(!Confirm("撤销该客户端的所有项目授权？")) return;
                    await service.Query<GrantsReport>("mcp",new {action="revoke",clientId=c.id,confirm=true}); await McpPage();
                },true);
            }
            ToolHeading("近期审计");
            if(report.history.Length==0) Note(body,"暂无审计记录");
            foreach(var e in report.history) Note(body,When(e.created)+"    "+e.operation+"    "+e.outcome+"    "+e.clientId+"    "+e.project);
        }
    }
}
