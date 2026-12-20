using System;
using System.IO;
using System.Reflection;
using System.Windows.Forms;

class Setup {
    [STAThread]
    static int Main(string[] args) {
        bool extract = args.Length == 2 && args[0] == "--extract";
        bool test = extract || (args.Length == 2 && args[0] == "--test-install");
        if (!test && args.Length != 0) return 2;
        string version = Assembly.GetExecutingAssembly().GetCustomAttribute<AssemblyInformationalVersionAttribute>().InformationalVersion;
        string dest = test ? Path.GetFullPath(args[1]) : Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "Programs", "FIREM", version);
        string stage = dest + "." + Guid.NewGuid().ToString("N");
        if (!test && MessageBox.Show("将为当前用户安装 FIREM 到\n" + dest +
            "\n并创建开始菜单快捷方式。请先退出正在运行的 FIREM。", "安装 FIREM",
            MessageBoxButtons.OKCancel) != DialogResult.OK) return 0;
        try {
            if (Directory.Exists(dest) || File.Exists(dest))
                throw new IOException("目标位置已存在，安装已取消。");
            Directory.CreateDirectory(stage);
            foreach (string name in new [] {"firem-desktop.exe","firem-service.exe"}) {
                using (Stream src = Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
                using (Stream output = new FileStream(Path.Combine(stage,name), FileMode.CreateNew))
                    src.CopyTo(output);
            }
            string link = "FIREM " + version + ".lnk";
            Directory.Move(stage,dest);
            if (!extract) {
                try {
                    dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
                    dynamic shortcut = shell.CreateShortcut(Path.Combine(dest,link));
                    shortcut.TargetPath = Path.Combine(dest,"firem-desktop.exe");
                    shortcut.WorkingDirectory = dest;
                    shortcut.Save();
                    if (!test) {
                        File.Move(Path.Combine(dest,link),Path.Combine(
                            Environment.GetFolderPath(Environment.SpecialFolder.Programs),link));
                        MessageBox.Show("安装完成，可从开始菜单启动 FIREM。","FIREM");
                    }
                } catch (Exception e) {
                    if (test) throw;
                    MessageBox.Show("程序已安装，但无法创建开始菜单快捷方式。请从下列位置启动。\n" +
                        Path.Combine(dest,"firem-desktop.exe") + "\n" + e.Message, "FIREM");
                }
            }
            return 0;
        } catch (Exception e) {
            if (!test) MessageBox.Show(e.Message + "\n" + dest,"FIREM 安装未完成");
            return 1;
        }
    }
}
