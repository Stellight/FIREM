using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

namespace Firem {
    public sealed class Card {
        public string id, project, search;
        public string[] tags, kinds;
        public int count;
        public bool favorite, sleeping;
        [ScriptIgnore] public string Title, Keywords;
    }
    public sealed class Component {
        public string directory, project;
        public Dictionary<string,string[]> evidence;
        public bool available;
        public Observation[] observations;
    }
    public sealed class Observation {
        public string kind;
        public string[] files, findings, found, missing;
    }
    public sealed class RuntimeInfo {
        public string kind, scope, version, requirement, executable;
        public bool? compatible;
        public bool complete;
        public int diagnosticCount;
        public string[] notes;
        public Diagnostic[] diagnostics;
    }
    public sealed class Diagnostic { public string code, name, parent, spec, actual; }
    public sealed class Package {
        public string name, installed, declared, locked, status;
        public string[] via, sources;
    }
    public sealed class Plan {
        public string planId, directory, scope, target, baseline, tool, status;
        public bool offline;
        public long created;
        public Diff[] diff;
        public string[] warnings, blockers;
        public Outcome result;
    }
    public sealed class Diff {
        public string name, action, from, to, declared, locked;
        public string[] via;
    }
    public sealed class Outcome {
        public string step, reconciliation, error, backup, replaced;
        public bool? existed;
        public bool unchanged, rolledBack;
        public object[] remaining;
    }
    public sealed class RuntimeIndex {
        public string directory;
        public RuntimeInfo runtime;
        public int packageCount, differences;
        public Dictionary<string,Package> packages;
    }
    public sealed class Result {
        public Card[] projects;
        public long? checkedAt;
        public string planId, status;
        public Plan[] items;
        public Result inspection;
        public Component[] components;
        public string[][] groups;
        public RuntimeIndex[] environments;
        public bool trayWorker;
        public object[] snapshotWarnings;
        public int skipped, imported;
        public string source, fallback;
    }
    public sealed class Fault { public string message; }
    public sealed class Response<T> { public int id; public T result; public Fault error; }

    // Keep the same owner RPC and worker lifetime as the full workbench.
    internal sealed class Service : IDisposable {
        readonly string bin = AppDomain.CurrentDomain.BaseDirectory;
        readonly string data;
        readonly UTF8Encoding utf8 = new UTF8Encoding(false);
        Process worker;
        string desired;
        public string Root { get; private set; }
        string Workspace { get { return Path.Combine(data, "workspace.txt"); } }

        public Service() {
            data = File.Exists(Path.Combine(bin,"portable.flag")) ? Path.Combine(bin,"FIREM-Data")
                : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"dev.firem.desktop");
            Directory.CreateDirectory(data);
            ReadWorkspace();
        }
        public void ReadWorkspace() {
            string s = File.Exists(Workspace) ? File.ReadAllText(Workspace).TrimEnd('\r','\n') : "";
            Root = (s.StartsWith(@"\\") || (s.Length >= 3 && s[1] == ':' && (s[2]=='\\' || s[2]=='/'))) ? s : null;
        }
        static string Quote(string path) {
            if (path.Contains("\"")) throw new IOException("工作区路径无效");
            return "\"" + path + (path.EndsWith("\\") ? "\\" : "") + "\"";
        }
        ProcessStartInfo Command(string root, string mode) {
            var cmd = new ProcessStartInfo(Path.Combine(bin,"firem-service.exe"),Quote(root)+" "+Quote(data)+mode) {
                UseShellExecute=false, CreateNoWindow=true, RedirectStandardInput=true
            };
            cmd.EnvironmentVariables.Remove("FIREM_MCP_TOKEN");
            return cmd;
        }
        public Task<Result> Call(string method, object args=null, string workspace=null) {
            return Query<Result>(method,args,workspace);
        }
        public Task<T> Query<T>(string method, object args, string workspace=null) where T:class {
            var cmd = Command(workspace ?? Root, "");
            cmd.RedirectStandardOutput = cmd.RedirectStandardError = true;
            cmd.StandardOutputEncoding = cmd.StandardErrorEncoding = utf8;
            return Task.Run(() => {
                var json = new JavaScriptSerializer { MaxJsonLength=64*1024*1024 };
                var request = utf8.GetBytes(json.Serialize(new { jsonrpc="2.0", id=1, method="v1."+method, @params=args ?? new {} })+"\n");
                using (var child = Process.Start(cmd)) {
                    var errors = child.StandardError.ReadToEndAsync();
                    using (var input = child.StandardInput.BaseStream) input.Write(request,0,request.Length);
                    var output = child.StandardOutput.ReadToEnd();
                    child.WaitForExit();
                    if (child.ExitCode!=0) throw new IOException("无法访问工作区或数据目录。"+errors.Result);
                    var reply = json.Deserialize<Response<T>>(output);
                    if (reply==null || reply.id!=1) throw new IOException("服务响应无效");
                    if (reply.error!=null) throw new IOException(reply.error.message);
                    if (reply.result==null) throw new IOException("服务未返回结果");
                    return reply.result;
                }
            });
        }
        public void UseLibrary(string root, bool tray) {
            if (Root!=root) {
                File.WriteAllText(Workspace,root,utf8);
                Root=root;
            }
            if (desired!=(tray ? root : null)) StopWorker();
            desired=tray ? root : null;
            CheckWorker();
        }
        public void CheckWorker() {
            if (desired==null || (worker!=null && !worker.HasExited)) return;
            if (worker!=null) worker.Dispose();
            worker=null;
            worker=Process.Start(Command(desired," worker"));
        }
        public void StopWorker() {
            desired=null;
            if (worker==null) return;
            using (worker) {
                worker.StandardInput.Close();
                worker.WaitForExit(5000);
            }
            worker=null;
        }
        public void Dispose() { StopWorker(); }
    }
}
