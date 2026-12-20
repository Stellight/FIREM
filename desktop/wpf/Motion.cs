using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Diagnostics;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace Firem {
    internal static class Motion {
        static readonly QuadraticEase ease=MakeEase();
        static QuadraticEase MakeEase() {
            var curve=new QuadraticEase { EasingMode=EasingMode.EaseOut };
            curve.Freeze();
            return curve;
        }
        public static void Register() {
            EventManager.RegisterClassHandler(typeof(Button),Mouse.MouseEnterEvent,new MouseEventHandler(Hover));
            EventManager.RegisterClassHandler(typeof(Button),Mouse.MouseLeaveEvent,new MouseEventHandler(Hover));
        }
        static DoubleAnimation Transition(double from,double to,int ms) {
            return new DoubleAnimation(from,to,TimeSpan.FromMilliseconds(ms)) {
                EasingFunction=ease,FillBehavior=FillBehavior.Stop
            };
        }
        static void Hover(object sender,MouseEventArgs args) {
            var button=(Button)sender;
            var layer=button.Template==null ? null : button.Template.FindName("sheen",button) as Border;
            if(layer==null) return;
            bool primary=button.Background==button.TryFindResource("Accent");
            double start=layer.Opacity;
            double target=button.IsMouseOver ? (primary ? .14 : .065) : 0;
            layer.Background=primary ? Brushes.White : Art.Ink(Palette.Accent);
            layer.Opacity=target;
            layer.BeginAnimation(UIElement.OpacityProperty,SystemParameters.ClientAreaAnimation ?
                Transition(start,target,90) : null,HandoffBehavior.SnapshotAndReplace);
        }
        // Only the entering surface moves. No timer, layout animation or persistent cache.
        public static void Enter(FrameworkElement view,bool drawer=false) {
            if(!SystemParameters.ClientAreaAnimation) return;
            var axis=drawer ? TranslateTransform.XProperty : TranslateTransform.YProperty;
            var offset=view.RenderTransform as TranslateTransform;
            if(offset==null || offset.IsFrozen) {
                offset=new TranslateTransform();
                view.RenderTransform=offset;
            }
            // Reversing a navigation gesture must not jump back to the initial displacement.
            var distance=offset.HasAnimatedProperties ? (double)offset.GetValue(axis) : 0;
            if(distance<=0) distance=drawer ? 6 : 4;
            offset.BeginAnimation(axis,Transition(distance,0,drawer ? 150 : 120),HandoffBehavior.SnapshotAndReplace);
        }
    }

    // Only smooth discrete wheel ticks on the pixel-scrolling library. Leave touchpads,
    // scrollbars, nested lists and keyboard navigation to WPF.
    internal sealed class WheelMotion {
        readonly ScrollViewer view;
        readonly Stopwatch elapsed=new Stopwatch();
        double start,target;
        const double Duration=110;

        internal WheelMotion(ScrollViewer viewer) {
            view=viewer;
            view.PreviewMouseWheel+=Wheel;
            view.PreviewMouseDown+=delegate { Stop(); };
            view.PreviewKeyDown+=delegate { Stop(); };
            view.IsVisibleChanged+=delegate { if(!view.IsVisible) Stop(); };
            view.Unloaded+=delegate { Stop(); };
        }
        void Wheel(object sender,MouseWheelEventArgs args) {
            var source=args.OriginalSource as DependencyObject;
            while(source!=null && source!=view) {
                if(source is ScrollViewer || source is ComboBox) {Stop();return;}
                source=source is Visual ? VisualTreeHelper.GetParent(source) : LogicalTreeHelper.GetParent(source);
            }
            int lines=SystemParameters.WheelScrollLines;
            if(!SystemParameters.ClientAreaAnimation || lines<=0 || view.ScrollableHeight<=0 ||
                args.Delta%120!=0 || Keyboard.Modifiers!=ModifierKeys.None) { Stop(); return; }
            start=view.VerticalOffset;
            // Carry unfinished distance only while scrolling in the same direction.
            double step=-args.Delta/120.0*16*lines;
            double origin=elapsed.IsRunning && (target-start)*step>0 ? target : start;
            target=Math.Max(0,Math.Min(view.ScrollableHeight,origin+step));
            args.Handled=true;
            if(target==start) { Stop(); return; }
            if(!elapsed.IsRunning) CompositionTarget.Rendering+=Frame;
            elapsed.Restart();
        }
        void Frame(object sender,EventArgs args) {
            if(!SystemParameters.ClientAreaAnimation) {Stop();return;}
            double remaining=Math.Max(0,1-elapsed.Elapsed.TotalMilliseconds/Duration);
            view.ScrollToVerticalOffset(target+(start-target)*remaining*remaining*remaining);
            if(remaining<=0) Stop();
        }
        internal void Stop() {
            if(!elapsed.IsRunning) return;
            CompositionTarget.Rendering-=Frame;
            elapsed.Reset();
        }
    }
}
