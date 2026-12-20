using System;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using System.Threading.Tasks;
using System.Windows.Forms;
using System.Runtime.InteropServices;

namespace Firem {
    internal sealed partial class Desktop : Form {
        [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
        [STAThread] static void Main() {
            SetProcessDPIAware();
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            try {
                using (var service = new Service())
                using (var form = new Desktop(service)) Application.Run(form);
            } catch (Exception e) { MessageBox.Show(e.Message,"FIREM 启动失败"); }
        }

        readonly Service service;
        readonly NotifyIcon tray = new NotifyIcon();
        readonly Timer monitor = new Timer { Interval=5000 };
        readonly TextBox search = new TextBox { Width=302, AccessibleName="搜索项目" };
        readonly ComboBox tags = new ComboBox { DropDownStyle=ComboBoxStyle.DropDownList, Width=136, AccessibleName="按标签筛选" };
        readonly CheckBox favorites = new CheckBox { Text="仅收藏", AutoSize=true };
        readonly Label location = Caption("尚未选择工作区");
        readonly Label summary = Caption("");
        readonly Label status = Caption("正在读取本地索引");
        readonly ListView list = Table("项目库", "项目", "技术栈", "组件", "标签", "状态");
        readonly Button prev=ActionButton("上一页"), next=ActionButton("下一页");
        readonly Button inspect=ActionButton("项目详情"), edit=ActionButton("编辑标签"), star=ActionButton("收藏"),
            code=ActionButton("VS Code"), remove=ActionButton("移除"), scan=ActionButton("扫描工作区");
        Card[] library=new Card[0];
        const int PageSize=60;
        int offset;
        bool busy, quitting, hosted;
        Card Selected { get { return list.SelectedItems.Count==0 ? null : (Card)list.SelectedItems[0].Tag; } }

        static Label Caption(string text) {
            return new Label { AutoSize=true, Text=text, UseMnemonic=false, Margin=new Padding(5,8,8,0) };
        }
        static Button ActionButton(string text, bool primary=false) {
            var b=new Button { Text=text, AutoSize=true, AutoSizeMode=AutoSizeMode.GrowAndShrink,
                Padding=new Padding(9,3,9,3), Margin=new Padding(3,0,3,0), FlatStyle=FlatStyle.Flat,
                BackColor=primary ? Color.FromArgb(87,68,190) : Color.White,
                ForeColor=primary ? Color.White : Color.FromArgb(45,44,68), Cursor=Cursors.Hand };
            b.FlatAppearance.BorderColor=primary ? b.BackColor : Color.FromArgb(218,219,232);
            return b;
        }
        static FlowLayoutPanel Row(params Control[] controls) {
            var row=new FlowLayoutPanel { Dock=DockStyle.Top, AutoSize=true, Padding=new Padding(0,6,0,6) };
            row.Controls.AddRange(controls);
            return row;
        }
        static ListView Table(string title, params string[] columns) {
            var view=new ListView { AccessibleName=title, View=View.Details, Dock=DockStyle.Fill, MultiSelect=false,
                FullRowSelect=true, HideSelection=false, HeaderStyle=ColumnHeaderStyle.Nonclickable, BorderStyle=BorderStyle.FixedSingle };
            foreach(var column in columns) view.Columns.Add(column,146);
            view.Resize += delegate {
                int w=Math.Max(view.ClientSize.Width-24,420);
                int rest=w*3/(columns.Length*4);
                for(int i=1;i<columns.Length;i++) view.Columns[i].Width=rest;
                view.Columns[0].Width=w-rest*(columns.Length-1);
            };
            return view;
        }
        public Desktop(Service client) {
            service=client;
            Text="FIREM  ·  原生项目库";
            Icon=Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            Font=new Font("Microsoft YaHei UI",10);
            AutoScaleMode=AutoScaleMode.Dpi;
            AutoScaleDimensions=new SizeF(96,96);
            StartPosition=FormStartPosition.CenterScreen;
            ClientSize=new Size(1090,712);
            MinimumSize=new Size(830,540);
            BackColor=Color.FromArgb(246,247,252);
            ForeColor=Color.FromArgb(37,36,59);
            Padding=new Padding(22,14,22,12);
            var brand=Caption("FIREM   /   项目库");
            brand.Font=new Font(Font.FontFamily,15,FontStyle.Bold);
            brand.Margin=new Padding(0,0,25,0);
            var choose=ActionButton("选择工作区",true);
            var reload=ActionButton("刷新");
            var exit=ActionButton("退出 FIREM");
            Controls.Add(list);
            Controls.Add(Row(Caption("搜索"),search,tags,favorites,reload));
            Controls.Add(Row(location));
            Controls.Add(Row(brand,choose,scan,exit));
            var actions=Row(inspect,star,edit,code,remove,prev,next,summary);
            actions.Dock=DockStyle.Bottom;
            Controls.Add(actions);
            var info=Row(status);
            info.Dock=DockStyle.Bottom;
            Controls.Add(info);
            KeyPreview=true;
            KeyDown += delegate(object sender,KeyEventArgs e) {
                if (e.Control && e.KeyCode==Keys.K) { search.Focus(); search.SelectAll(); e.SuppressKeyPress=true; }
            };
            list.ItemSelectionChanged += delegate { Buttons(); };
            list.DoubleClick += delegate { inspect.PerformClick(); };
            list.KeyDown += delegate(object sender,KeyEventArgs e) {
                if(e.KeyCode==Keys.Enter) { inspect.PerformClick(); e.SuppressKeyPress=true; }
            };
            search.TextChanged += delegate { Filter(0); };
            favorites.CheckedChanged += delegate { Filter(0); };
            tags.SelectedIndexChanged += delegate { Filter(0); };
            prev.Click += delegate { Filter(offset-PageSize); };
            next.Click += delegate { Filter(offset+PageSize); };
            choose.Click += delegate {
                using(var picker=new FolderBrowserDialog { Description="选择 FIREM 工作区",ShowNewFolderButton=false })
                    if(picker.ShowDialog(this)==DialogResult.OK) Run(() => LoadLibrary(picker.SelectedPath));
            };
            reload.Click += delegate { Run(() => LoadLibrary(service.Root)); };
            scan.Click += delegate { Run(Scan); };
            inspect.Click += delegate { var c=Selected; if(c!=null) Run(() => Details(c)); };
            edit.Click += delegate { var c=Selected; if(c!=null) EditTags(c); };
            star.Click += delegate { var c=Selected; if(c!=null) UpdateCard(c,"update",new { id=c.id, favorite=!c.favorite }); };
            code.Click += delegate { var c=Selected; if(c!=null) Run(async () => {
                await service.Call("open",new { id=c.id }); status.Text="已请求 VS Code 打开项目";
            }); };
            remove.Click += delegate {
                var c=Selected;
                if(c!=null && MessageBox.Show(this,"从索引移除 "+c.Title+"？源码与环境将保留。","确认移除",
                    MessageBoxButtons.YesNo,MessageBoxIcon.Warning,MessageBoxDefaultButton.Button2)==DialogResult.Yes)
                    UpdateCard(c,"remove",new { id=c.id, confirm=true });
            };

            exit.Click += delegate { Quit(); };
            tray.Text="FIREM · 项目库";
            tray.Icon=Icon;
            tray.ContextMenu=new ContextMenu(new [] {
                new MenuItem("打开 FIREM",delegate { Restore(); }),
                new MenuItem("退出 FIREM",delegate { Quit(); })
            });
            tray.MouseClick += delegate(object sender,MouseEventArgs e) { if(e.Button==MouseButtons.Left) Restore(); };
            tray.Visible=true;
            FormClosing += delegate(object sender,FormClosingEventArgs e) {
                if(!quitting && e.CloseReason==CloseReason.UserClosing) { e.Cancel=true; Hide(); }
            };
            FormClosed += delegate { monitor.Dispose(); tray.Dispose(); };
            monitor.Tick += delegate {
                if(!busy) try { service.CheckWorker(); } catch(Exception e) { status.Text=e.Message; }
            };
            monitor.Start();
            Shown += delegate { Run(() => LoadLibrary(service.Root)); };
        }
        void Quit() {
            if (busy) { Restore(); return; }
            quitting=true; Close();
        }
        void Restore() {
            if (hosted) return;
            Show(); WindowState=FormWindowState.Normal; Activate();
        }
        async void Run(Func<Task> operation) {
            if(busy) return;
            busy=true;
            Enabled=false;
            UseWaitCursor=true;
            try { await operation(); }
            catch(Exception e) { status.Text=e.Message; }
            finally { busy=false; Enabled=true; UseWaitCursor=false; Buttons(); }
        }
        async Task LoadLibrary(string root) {
            var result=root==null ? new Result { projects=new Card[0] } : await service.Call("library",null,root);
            var changed=root!=service.Root || root!=location.Text;
            service.UseLibrary(root,result.trayWorker);
            library=result.projects;
            foreach(var c in library) {
                c.Title=c.project=="." ? new DirectoryInfo(root).Name : c.project;
                c.Keywords=String.Join("\n",c.Title,c.search,String.Join("\n",c.tags),String.Join("\n",c.kinds));
                c.search=null;
            }
            if(changed) { search.Clear(); favorites.Checked=false; offset=0; }
            var tag=changed ? null : tags.SelectedItem;
            tags.Items.Clear();
            tags.Items.Add("全部标签");
            foreach(var item in library.SelectMany(c=>c.tags).Distinct().OrderBy(t=>t)) tags.Items.Add(item);
            tags.SelectedIndex=tag==null ? 0 : Math.Max(0,tags.Items.IndexOf(tag));
            location.Text=root ?? "选择工作区后即可扫描本地项目";
            status.Text=root==null ? "本地模式" : "本地索引  ·  双击查看依赖与环境    /    Ctrl + K 搜索    /    完整工作台提供快照、审批与自动化";
            Filter(offset);
        }
        void Buttons() {
            var item=Selected;
            inspect.Enabled=star.Enabled=edit.Enabled=code.Enabled=remove.Enabled=item!=null;
            star.Text=item!=null && item.favorite ? "取消收藏" : "收藏";
            scan.Enabled=service.Root!=null;
        }
        void Filter(int start) {
            var needle=search.Text.Trim();
            var tag=tags.SelectedIndex>0 ? (string)tags.SelectedItem : null;
            var rows=new List<ListViewItem>(PageSize);
            int count=0;
            foreach(var c in library) {
                if(favorites.Checked && !c.favorite || tag!=null && !c.tags.Contains(tag) ||
                    c.Keywords.IndexOf(needle,StringComparison.OrdinalIgnoreCase)<0) continue;
                if(count++<start || rows.Count==PageSize) continue;
                var row=new ListViewItem(new [] { c.Title,String.Join(" · ",c.kinds),c.count.ToString(),String.Join("  ",c.tags),
                    (c.favorite ? "★ 收藏  " : "")+(c.sleeping ? "休眠中" : "") }) { Tag=c };
                if(rows.Count%2==1) row.BackColor=Color.FromArgb(248,248,253);
                rows.Add(row);
            }
            if(start>0 && rows.Count==0) { Filter(0); return; }
            offset=start;
            list.BeginUpdate();
            try {
                list.Items.Clear();
                list.Items.AddRange(rows.ToArray());
                if(rows.Count>0) list.Items[0].Selected=true;
            } finally { list.EndUpdate(); }
            prev.Enabled=start>0;
            next.Enabled=count>start+PageSize;
            summary.Text=count==0 ? "没有匹配项目" : (start+1)+"–"+(start+rows.Count)+" / "+count;
            Buttons();
        }
    }
}
