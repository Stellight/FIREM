using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Runtime.InteropServices;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Firem {
    internal static class VisualTests {
        [STAThread] public static int Main(string[] args) { return Shell.TestViews(args[0],args.Contains("--require-mixed-dpi"),args.Contains("--require-hot-plug"),args.Contains("--disconnect-primary")); }
    }
    internal sealed partial class Shell {
        internal static int TestViews(string output,bool requireMixedDpi,bool requireHotPlug,bool disconnectPrimary) {
            RenderOptions.ProcessRenderMode=System.Windows.Interop.RenderMode.SoftwareOnly;
            var app=new Application {ShutdownMode=ShutdownMode.OnMainWindowClose};
            using(var client=new Service())
            using(var shell=new Shell(client)) {
                int code=1;
                bool started=false;
                shell.window.ContentRendered+=async delegate {
                    if(started) return;
                    started=true;
                    try {
                        await shell.WaitReady();
                        if(requireHotPlug) await shell.TestHotPlug(requireMixedDpi,disconnectPrimary);
                        await shell.ExerciseViews(output,requireMixedDpi);
                        code=0;
                    } catch(Exception e) { Console.Error.WriteLine(e); }
                    finally { shell.exiting=true; shell.window.Close(); }
                };
                app.Run(shell.window);
                return code;
            }
        }
        async Task WaitReady() {
            for(int i=0;busy && i<300;i++) await Task.Delay(25);
            if(busy) throw new TimeoutException();
            await Task.Delay(240);
        }
        void Capture(string output,string page,double scale=1) {
            var root=(FrameworkElement)window.Content;
            root.UpdateLayout();
            var bounds=root.LayoutTransform.TransformBounds(new Rect(root.RenderSize));
            var b=new RenderTargetBitmap((int)Math.Ceiling(scale*bounds.Width),(int)Math.Ceiling(scale*bounds.Height),96*scale,96*scale,PixelFormats.Pbgra32);
            b.Render(root);
            var png=new PngBitmapEncoder();
            png.Frames.Add(BitmapFrame.Create(b));
            using(var stream=File.Create(Path.Combine(output,page+".png"))) png.Save(stream);
        }
        async Task TestSelector() {
            var provider=body.Children.OfType<WrapPanel>().SelectMany(p=>p.Children.OfType<StackPanel>())
                .SelectMany(p=>p.Children.OfType<ComboBox>()).Single(c=>System.Windows.Automation.AutomationProperties.GetName(c)=="服务商");
            provider.Focus();
            provider.IsDropDownOpen=true;
            await Task.Delay(125);
            var option=provider.ItemContainerGenerator.ContainerFromIndex(1) as ComboBoxItem;
            if(option==null || !option.IsVisible || option.ActualHeight<20) throw new Exception("Provider list unavailable");
            provider.SelectedIndex=1;
            provider.IsDropDownOpen=false;
            await Task.Delay(100);
            if(provider.Text!="deepseek") throw new Exception("Provider selection mismatch");
            Console.WriteLine("Provider dropdown and selection passed without saving or sending");
        }
        [DllImport("user32.dll")] static extern IntPtr GetWindowDpiAwarenessContext(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool AreDpiAwarenessContextsEqual(IntPtr a,IntPtr b);
        [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int width,int height,uint flags);
        [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr hwnd,int message,IntPtr w,IntPtr l);
        static void TestTopology() {
            var plan=new Display.Placement();
            var main=new Display.Bounds(0,40,2560,1400);
            var original=new Display.Bounds(140,60,1181,781);
            var box=plan.Resolve(original,main,1,false);
            for(int i=0;i<100;i++) {
                box=plan.Resolve(box,new Display.Bounds(-2880,-90,2880,1670),1.5,false);
                if(box.Width!=1772 || box.Height!=1172 || box.right>0) throw new Exception("Mixed scale");
                var portrait=new Display.Bounds(-1080,-1920,1080,1870);
                box=plan.Resolve(box,portrait,2,false);
                if(box.Width!=1080 || box.Height!=1562 || !box.Equals(plan.Resolve(box,portrait,2,false)))
                    throw new Exception("Repeated work area notification");
                box=plan.Resolve(box,new Display.Bounds(0,0,1280,680),1.25,false);
                if(box.Width!=1280 || box.Height!=680) throw new Exception("Dock removal");
                box=plan.Resolve(box,main,1,false);
                if(box.Width!=original.Width || box.Height!=original.Height || box.top<40)
                    throw new Exception("DPI round-trip drift");
            }
            plan.Resolve(new Display.Bounds(0,40,900,610),main,1,true);
            box=plan.Resolve(box,main,1.5,false);
            if(box.Width!=1350 || box.Height!=915) throw new Exception("Lost manual resize");
            Console.WriteLine("100 simulated dock cycles and manual resize passed");
        }
        [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
        async Task WaitForDisplays(int count) {
            var timer=Stopwatch.StartNew();
            while(timer.Elapsed.TotalSeconds<120) {
                if(GetSystemMetrics(80)==count) { // SM_CMONITORS
                    await Task.Delay(1200);
                    if(GetSystemMetrics(80)==count && System.Windows.Forms.Screen.AllScreens.Length==count) return;
                }
                await Task.Delay(250);
            }
            throw new TimeoutException("Display topology did not settle at "+count+" monitors");
        }
        uint CheckWindowOn(IntPtr hwnd,System.Windows.Forms.Screen screen) {
            var work=screen.WorkingArea;
            Display.Bounds current;
            if(!window.IsVisible || window.WindowState!=WindowState.Normal ||
                !Display.GetWindowRect(hwnd,out current) || current.left<work.Left || current.top<work.Top ||
                current.right>work.Right+1 || current.bottom>work.Bottom+1) throw new Exception("Window off screen");
            uint dpi=GetDpiForWindow(hwnd);
            if(dpi==0 || Math.Abs(96*VisualTreeHelper.GetDpi(window).DpiScaleX-dpi)>.1)
                throw new Exception("WPF DPI mismatch");
            Console.WriteLine("Work area {0} at {1} DPI, fit passed",work,dpi);
            return dpi;
        }
        async Task<uint> MoveToDisplay(IntPtr hwnd,bool primary) {
            var other=System.Windows.Forms.Screen.AllScreens.Single(s=>s.Primary==primary);
            var area=other.WorkingArea;
            if(!SetWindowPos(hwnd,IntPtr.Zero,area.Left,area.Top,0,0,0x15)) throw new Exception("Move failed");
            await Task.Delay(650);
            return CheckWindowOn(hwnd,other);
        }
        // No synthetic messages, display configuration writes or forced OS-level disconnects.
        async Task TestHotPlug(bool mixed,bool disconnectPrimary) {
            if(GetSystemMetrics(80)!=2) throw new Exception("Hot-plug test requires two extended displays");
            var hwnd=new WindowInteropHelper(window).Handle;
            uint retained=await MoveToDisplay(hwnd,!disconnectPrimary);
            uint target=await MoveToDisplay(hwnd,disconnectPrimary);
            if(mixed && retained==target) throw new Exception("Expected different display DPIs before disconnect");
            Console.WriteLine("请断开显示测试窗口的{0}（{1} DPI），等待下一条提示，限时 120 秒。",disconnectPrimary ? "主屏" : "副屏",target);
            await WaitForDisplays(1);
            uint remaining=CheckWindowOn(hwnd,System.Windows.Forms.Screen.PrimaryScreen);
            window.Hide();
            Console.WriteLine("请重新连接刚才断开的显示器并恢复扩展模式，限时 120 秒。");
            await WaitForDisplays(2);
            if(window.IsVisible) throw new Exception("Reconnect unexpectedly restored hidden window");
            Restore();
            await Task.Delay(650);
            CheckWindowOn(hwnd,System.Windows.Forms.Screen.FromHandle(hwnd));
            uint reconnected=await MoveToDisplay(hwnd,disconnectPrimary);
            if(remaining!=retained || reconnected!=target)
                throw new Exception("Unexpected DPI after reconnect");
            Console.WriteLine("Observed 2 to 1 to 2 displays, work area, tray and DPI recovery passed");
        }
        async Task TestScreens(bool requireMixedDpi) {
            var hwnd=new WindowInteropHelper(window).Handle;
            if(!AreDpiAwarenessContextsEqual(GetWindowDpiAwarenessContext(hwnd),new IntPtr(-4)))
                throw new Exception("Missing PerMonitorV2 manifest");
            var screens=System.Windows.Forms.Screen.AllScreens;
            Console.WriteLine("PerMonitorV2, physical screens "+screens.Length);
            Display.Bounds initial;
            if(!Display.GetWindowRect(hwnd,out initial)) throw new Exception("Missing window");
            var scales=new HashSet<uint>();
            foreach(var screen in screens) {
                var work=screen.WorkingArea;
                if(!SetWindowPos(hwnd,IntPtr.Zero,work.Left-30,work.Top-20,0,0,0x15)) throw new Exception("Move failed");
                await WaitReady();
                for(int n=0;n<24;n++) SendMessage(hwnd,0x0219,new IntPtr(7),IntPtr.Zero);
                await Task.Delay(350);
                scales.Add(CheckWindowOn(hwnd,screen));
            }
            if(scales.Count<2) {
                if(requireMixedDpi) throw new Exception("Expected two physical monitors with different effective DPI");
                Console.WriteLine("SKIP: physical mixed DPI requires two different effective scales");
            } else Console.WriteLine("Physical mixed DPI passed on "+scales.Count+" effective scales");
            window.WindowState=WindowState.Maximized;
            SendMessage(hwnd,0x0219,new IntPtr(7),IntPtr.Zero);
            await WaitReady();
            if(window.WindowState!=WindowState.Maximized) throw new Exception("Unexpected restore");
            window.WindowState=WindowState.Normal;
            await WaitReady();
            window.WindowState=WindowState.Minimized;
            SendMessage(hwnd,0x0219,new IntPtr(7),IntPtr.Zero);
            await Task.Delay(200);
            if(window.WindowState!=WindowState.Minimized) throw new Exception("Monitor event activated window");
            window.Hide();
            SendMessage(hwnd,0x0219,new IntPtr(7),IntPtr.Zero);
            await Task.Delay(200);
            if(window.IsVisible) throw new Exception("Display event escaped tray");
            Restore(); await WaitReady();
            if(!window.IsVisible || window.WindowState!=WindowState.Normal) throw new Exception("Restore failed");
            Console.WriteLine("Device notification burst, maximize, minimize, tray restore passed");
            TestTopology();
            SetWindowPos(hwnd,IntPtr.Zero,initial.left,initial.top,initial.Width,initial.Height,0x14);
            await WaitReady();
            foreach(var work in new[]{new Display.Bounds(-1920,0,1920,1040),new Display.Bounds(0,-1440,2560,1400),
                    new Display.Bounds(1920,80,1366,728),new Display.Bounds(0,0,1280,680)}) {
                foreach(int dpi in new[]{96,120,144,192}) {
                    var projected=new Display.Bounds(1850,940,1180*dpi/96,780*dpi/96);
                    var fit=Display.Fit(projected,work);
                    if(fit.left<work.left || fit.top<work.top || fit.right>work.right || fit.bottom>work.bottom ||
                        fit.Width!=Math.Min(work.Width,projected.Width) || fit.Height!=Math.Min(work.Height,projected.Height)
                        || !Display.Fit(fit,work).Equals(fit)) throw new Exception("Unstable monitor fit");
                }
            }
            Console.WriteLine("16 simulated work-area/DPI combinations passed");
        }
        void WheelTick(int delta) {
            area.RaiseEvent(new MouseWheelEventArgs(Mouse.PrimaryDevice,Environment.TickCount,delta) {
                RoutedEvent=Mouse.PreviewMouseWheelEvent,Source=area
            });
        }
        async Task TestWheel() {
            if(!SystemParameters.ClientAreaAnimation || SystemParameters.WheelScrollLines<=0) return;
            WheelTick(-120); WheelTick(-120); await Task.Delay(200);
            if(area.VerticalOffset<=0) throw new Exception("No wheel movement");
            double before=area.VerticalOffset;
            WheelTick(-120); WheelTick(-120); WheelTick(120); await Task.Delay(200);
            if(area.VerticalOffset>=before) throw new Exception("Wheel reversal retained old momentum");
            WheelTick(120); WheelTick(-120); Render(0); await Task.Delay(200);
            if(area.VerticalOffset!=0) throw new Exception("Wheel outlived search");
            Console.WriteLine("Wheel coalescing and cancellation passed");
        }
        async Task ExerciseViews(string output,bool requireMixedDpi) {
            if(library.Length<6) throw new Exception("Missing test projects");
            await TestScreens(requireMixedDpi);
            Console.WriteLine("System animations "+SystemParameters.ClientAreaAnimation);
            // Record intervals only between consecutive render callbacks in an active transition.
            var frames=new List<double>();
            var timer=new Stopwatch();
            EventHandler sample=delegate {
                if(timer.IsRunning && timer.Elapsed.TotalMilliseconds>=1) frames.Add(timer.Elapsed.TotalMilliseconds);
                timer.Restart();
            };
            await Details(library[0]); await WaitReady(); CloseDetails();
            for(int i=0;i<10;i++) {
                await Details(library[0]);
                timer.Reset();
                CompositionTarget.Rendering+=sample;
                try {await Task.Delay(185);}
                finally {CompositionTarget.Rendering-=sample;}
                CloseDetails(); await Task.Delay(50);
            }
            frames.Sort();
            if(frames.Count>0)
                Console.WriteLine("Drawer intervals n={0} median={1:F2} p95={2:F2} max={3:F2} ms over33={4}",
                    frames.Count,frames[frames.Count/2],frames[(int)(frames.Count*.95)],frames.Last(),frames.Count(t=>t>33.33));
            else if(SystemParameters.ClientAreaAnimation) throw new Exception("No animation samples");
            search.Text="atlas";
            if(Txt("KeyHint").Text!="Esc  清空搜索") throw new Exception("Missing search hint");
            search.Clear(); await WaitReady();
            Capture(output,"library");
            ToggleNavigation(); await WaitReady(); Capture(output,"compact"); ToggleNavigation();
            SetView(true); await WaitReady(); Capture(output,"welcome");
            Scan(); await WaitReady(); Capture(output,"discovery");
            SetView(false);
            await Details(library[0]); await WaitReady(); Capture(output,"overview");
            if(!Txt("Identity").Text.StartsWith(service.Root) ||
                !Txt("Identity").ToolTip.ToString().Contains(library[0].id)) throw new Exception("Project identity missing");
            double tabX=Btn("IndexTab").TranslatePoint(new Point(),window).X;
            Section("Index"); await WaitReady(); Capture(output,"dependencies");
            if(Math.Abs(tabX-Btn("IndexTab").TranslatePoint(new Point(),window).X)>1)
                throw new Exception("Tab shift");
            Section("Overview");
            OpenTool("ai","AI 辅助"); await WaitReady(); Capture(output,"assistant"); await TestSelector(); CloseTool();
            CloseDetails();
            OpenTool("automation","后台与自动化"); await WaitReady(); Capture(output,"rules"); CloseTool();
            OpenTool("resources","资源中心"); await WaitReady(); Capture(output,"resources"); CloseTool();
            OpenTool("mcp","MCP 接入"); await WaitReady(); Capture(output,"mcp"); CloseTool();
            OpenTool("maintenance","迁移与更新"); await WaitReady(); Capture(output,"maintenance"); CloseTool();
            window.Width=860; window.Height=580; await WaitReady(); await TestWheel();
            await Details(library[0]); await WaitReady();
            foreach(double scale in new[]{1.0,1.25,1.5,2.0}) {
                Capture(output,"drawer-"+(scale*100).ToString("0"),scale);
                foreach(string name in new[]{"CloseDetail","Inspect","ActivityTab","Assistant"}) {
                    var b=Btn(name);
                    var p=b.TranslatePoint(new Point(b.ActualWidth,b.ActualHeight),window);
                    if(!b.IsVisible || p.X>window.ActualWidth || p.Y>window.ActualHeight)
                        throw new Exception("Clipped "+name);
                }
            }
            // Exercise the low-DIP fallback independently of the connected monitor's resolution.
            window.MinWidth=680; window.MinHeight=420;
            window.Width=720; window.Height=460; await WaitReady();
            var content=(FrameworkElement)window.Content;
            double ratio=content.LayoutTransform.Value.M11;
            var drawer=Get<Border>("Drawer");
            var corner=drawer.TranslatePoint(new Point(drawer.ActualWidth,drawer.ActualHeight),window);
            if(ratio>=1 || corner.X>window.ActualWidth || corner.Y>window.ActualHeight)
                throw new Exception("Compact display scaling failed");
            Capture(output,"compact-drawer");
            Console.WriteLine("Reduced work area fit {0:F3}",ratio);
            window.Width=860; window.Height=580; await WaitReady();
            if(!content.LayoutTransform.Value.IsIdentity) throw new Exception("Stale scaling on return to larger work area");
            CloseDetails(); await WaitReady(); Capture(output,"small");
            Btn("Favorites").RaiseEvent(new RoutedEventArgs(Button.ClickEvent)); await WaitReady(); Capture(output,"favorites");
            Console.WriteLine("Small window controls and 100/125/150/200 percent raster captures passed");
        }
    }
}
