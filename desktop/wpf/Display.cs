using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;

[assembly:System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.8")]

namespace Firem {
    // All desktop coordinates are signed physical pixels. Only WPF layout uses DIPs.
    internal static class Display {
        [StructLayout(LayoutKind.Sequential)]
        internal struct Bounds {
            public int left,top,right,bottom;
            public int Width { get {return right-left;} }
            public int Height { get {return bottom-top;} }
            public Bounds(int x,int y,int w,int h) { left=x;top=y;right=x+w;bottom=y+h; }
        }
        [StructLayout(LayoutKind.Sequential)]
        struct MonitorInfo {public int size; public Bounds monitor,work; public int flags;}
        [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr hwnd,uint flags);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool GetMonitorInfo(IntPtr monitor,ref MonitorInfo info);
        [DllImport("user32.dll")] internal static extern bool GetWindowRect(IntPtr hwnd,out Bounds bounds);
        [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int width,int height,uint flags);
        [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr hwnd,int attribute,ref int value,int size);

        internal static Bounds Fit(Bounds box,Bounds work) {
            int w=Math.Min(box.Width,work.Width), h=Math.Min(box.Height,work.Height);
            return new Bounds(Math.Max(work.left,Math.Min(box.left,work.right-w)),
                              Math.Max(work.top,Math.Min(box.top,work.bottom-h)),w,h);
        }
        // Remember the user's normal size in DIPs, never a temporary work-area clamp.
        // WPF/Windows owns the proposed position (including Snap and dock restoration).
        internal sealed class Placement {
            double width,height,scale;
            Bounds previousWork,last;
            internal Bounds Resolve(Bounds current,Bounds work,double dpiScale,bool resized) {
                bool changed=scale!=dpiScale || !previousWork.Equals(work);
                if(scale==0 || resized || (!changed && (current.Width!=last.Width || current.Height!=last.Height))) {
                    width=current.Width/dpiScale;
                    height=current.Height/dpiScale;
                }
                scale=dpiScale;
                previousWork=work;
                int w=Math.Max((int)Math.Round(width*scale),(int)Math.Floor(860*scale));
                int h=Math.Max((int)Math.Round(height*scale),(int)Math.Floor(580*scale));
                last=Fit(new Bounds(current.left,current.top,w,h),work);
                return last;
            }
        }

        static void Adjust(Window window,Placement placement,bool resized) {
            if(window.WindowState!=WindowState.Normal) return;
            var hwnd=new WindowInteropHelper(window).Handle;
            var info=new MonitorInfo {size=Marshal.SizeOf(typeof(MonitorInfo))};
            Bounds current;
            if(hwnd==IntPtr.Zero || !GetMonitorInfo(MonitorFromWindow(hwnd,2),ref info) ||
                !GetWindowRect(hwnd,out current) || info.work.Width<=0 || info.work.Height<=0) return;
            var dpi=VisualTreeHelper.GetDpi(window);
            window.MinWidth=Math.Min(860,Math.Floor(info.work.Width/dpi.DpiScaleX));
            window.MinHeight=Math.Min(580,Math.Floor(info.work.Height/dpi.DpiScaleY));
            var next=placement.Resolve(current,info.work,dpi.DpiScaleX,resized);
            if(!current.Equals(next))
                SetWindowPos(hwnd,IntPtr.Zero,next.left,next.top,next.Width,next.Height,0x14); // no activation or z-order change
        }
        internal static void Attach(Window window) {
            var content=(FrameworkElement)window.Content;
            // Keep the smallest supported layout usable when the work area has fewer DIPs.
            Action fitContent=delegate {
                var viewport=VisualTreeHelper.GetParent(content) as FrameworkElement;
                if(viewport==null || viewport.ActualWidth<=0 || viewport.ActualHeight<=0) return;
                double scale=Math.Min(1,Math.Min(viewport.ActualWidth/830,viewport.ActualHeight/514));
                if(Math.Abs(content.LayoutTransform.Value.M11-scale)>.001)
                    content.LayoutTransform=scale>=1 ? Transform.Identity : new ScaleTransform(scale,scale);
            };
            window.Loaded+=delegate {
                var viewport=VisualTreeHelper.GetParent(content) as FrameworkElement;
                if(viewport!=null) viewport.SizeChanged+=delegate {fitContent();};
                fitContent();
            };
            var placement=new Placement();
            bool dragging=false,resized=false,closed=false;
            var settle=new DispatcherTimer(DispatcherPriority.Loaded,window.Dispatcher);
            Action<int> request=delay=>{
                settle.Stop();
                if(closed || dragging || !window.IsVisible || window.WindowState!=WindowState.Normal) return;
                settle.Interval=TimeSpan.FromMilliseconds(delay);
                settle.Start();
            };
            settle.Tick+=delegate {
                settle.Stop();
                if(closed || dragging || !window.IsVisible || window.WindowState!=WindowState.Normal) return;
                Adjust(window,placement,resized);
                resized=false;
            };
            HwndSourceHook hook=delegate(IntPtr handle,int message,IntPtr w,IntPtr l,ref bool handled) {
                switch(message) {
                    case 0x0231: dragging=true; settle.Stop(); break; // WM_ENTERSIZEMOVE
                    case 0x0214: if(dragging) resized=true; break; // WM_SIZING
                    case 0x0232: dragging=false; request(0); break;
                    case 0x0219: // WM_DEVICECHANGE, including dock removal
                        if(w.ToInt64()==7 || w.ToInt64()==0x8000 || w.ToInt64()==0x8004) request(150);
                        break;
                    case 0x007e: request(150); break; // WM_DISPLAYCHANGE
                    case 0x001a: if(w.ToInt64()==0x2f || w==IntPtr.Zero) request(150); break; // work area
                    case 0x0218: if(w.ToInt64()==18) request(150); break; // resume
                }
                return IntPtr.Zero;
            };
            HwndSource source=null;
            window.SourceInitialized+=delegate {
                var hwnd=new WindowInteropHelper(window).Handle;
                int round=2;
                DwmSetWindowAttribute(hwnd,33,ref round,sizeof(int));
                source=HwndSource.FromHwnd(hwnd);
                source.AddHook(hook);
            };
            // Read the effective scale after WPF consumes WM_DPICHANGED. Never resize mid-drag.
            window.DpiChanged+=delegate {request(80);};
            window.StateChanged+=delegate {request(0);};
            window.IsVisibleChanged+=delegate {request(0);};
            window.Loaded+=delegate {request(0);};
            window.Closed+=delegate {
                closed=true;
                settle.Stop();
                if(source!=null && !source.IsDisposed) source.RemoveHook(hook);
            };
        }
    }
}
