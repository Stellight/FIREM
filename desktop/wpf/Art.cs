using System;
using System.Collections.Generic;
using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Shapes;

namespace Firem {
    internal static class Art {
        static readonly Dictionary<string, Brush> brushes = new Dictionary<string, Brush>();
        static readonly Dictionary<string, Geometry> glyphs = new Dictionary<string, Geometry>();
        static readonly Dictionary<string,string> paths = new Dictionary<string,string> {
            {"folder","M2 7V5Q2 3 4 3H10L13 6H20Q22 6 22 8V19Q22 21 20 21H4Q2 21 2 19ZM7 11V16M12 11V13M17 11V15"},
            {"star","M12 2L15 9 22 10 17 15 18 22 12 18.5 6 22 7 15 2 10 9 9Z"},
            {"right","M8 5L15 12 8 19"},
            {"library","M2 7L12 2 22 7 12 12ZM2 12L12 17 22 12M2 17L12 22 22 17"},
            {"scan","M2 8V4Q2 2 4 2H8M16 2H20Q22 2 22 4V8M22 16V20Q22 22 20 22H16M8 22H4Q2 22 2 20V16M6 12H18"},
            {"resources","M2 14L5 4H19L22 14V20H2ZM2 14H22M6 17H7M10 17H11"},
            {"mcp","M13 3L9 7M20 10L16 14M7 5L19 17M5 7L3 9Q1 13 5 17Q9 21 13 19L15 17M6 18L2 22"},
            {"automation","M2 2H10V10H2ZM14 14H22V22H14ZM6 10V16Q6 18 8 18H14"},
            {"maintenance","M2 3H22V8H2ZM4 8V21H20V8M10 12H14"},
            {"monitor","M2 3H22V17H2ZM12 17V21M8 21H16"},
            {"open","M2 9V4H10L13 7H21V10M2 9V20H20L23 11H6L2 20"},
            {"check","M12 2L3 6V12Q3 18 12 22Q21 18 21 12V6ZM8 12L11 15 16 9"},
            {"plus","M12 4V20M4 12H20"},
            {"exit","M9 3H3V21H9M8 12H22M17 7L22 12 17 17"},
            {"refresh","M21 4V10H15M3 20V14H9M21 10A9 9 0 0 0 4 8M3 14A9 9 0 0 0 20 16"}
        };
        public static Brush Ink(string color) {
            Brush b;
            if (!brushes.TryGetValue(color,out b)) {
                b=new SolidColorBrush((Color)ColorConverter.ConvertFromString(color));
                b.Freeze();
                brushes[color]=b;
            }
            return b;
        }
        public static Geometry Glyph(string key) {
            Geometry g;
            if (!glyphs.TryGetValue(key,out g)) {
                g=Geometry.Parse(paths[key]);
                g.Freeze();
                glyphs[key]=g;
            }
            return g;
        }
        public static void Favorite(Button button,bool active,string label) {
            var row=new StackPanel {Orientation=Orientation.Horizontal};
            var star=Icon("star",Ink(active ? Palette.Ochre : Palette.Muted),16);
            star.Fill=active ? Ink(Palette.Gold) : Brushes.Transparent;
            row.Children.Add(star);
            row.Children.Add(new TextBlock {Text=label,Margin=new Thickness(7,0,0,0),VerticalAlignment=VerticalAlignment.Center});
            button.Content=row;
            System.Windows.Automation.AutomationProperties.SetName(button,label);
        }
        public static Path Icon(string key, Brush color, int size=18) {
            return new Path { Data=Glyph(key), Width=size, Height=size, Stretch=Stretch.Uniform,
                Stroke=color, StrokeThickness=1.6, StrokeLineJoin=PenLineJoin.Round,
                StrokeStartLineCap=PenLineCap.Round, StrokeEndLineCap=PenLineCap.Round,
                VerticalAlignment=VerticalAlignment.Center };
        }
    }

    // One WPF visual per card. The owning Button supplies keyboard focus, hit testing and UI Automation.
    internal sealed class CardFace : FrameworkElement {
        static readonly Typeface body=new Typeface("Microsoft YaHei UI");
        static readonly Typeface bold=new Typeface(new FontFamily("Microsoft YaHei UI"),FontStyles.Normal,FontWeights.SemiBold,FontStretches.Normal);
        public Card Item;
        protected override void OnDpiChanged(DpiScale oldDpi,DpiScale newDpi) {
            base.OnDpiChanged(oldDpi,newDpi);
            InvalidateVisual();
        }
        FormattedText Label(string text, int size, string color, double width, bool strong=false) {
            return new FormattedText(text,CultureInfo.CurrentUICulture,FlowDirection.LeftToRight,
                strong ? bold : body,size,Art.Ink(color),VisualTreeHelper.GetDpi(this).PixelsPerDip) {
                    MaxTextWidth=Math.Max(1,width), MaxLineCount=1, Trimming=TextTrimming.CharacterEllipsis
                };
        }
        protected override void OnRender(DrawingContext d) {
            var c=Item;
            double w=ActualWidth;
            if (c==null || w<100) return;
            var icon=Art.Ink(c.favorite ? Palette.Ochre : Palette.Accent);
            d.PushTransform(new TranslateTransform(0,1));
            d.DrawGeometry(c.favorite ? Art.Ink(Palette.Gold) : null,new Pen(icon,1.55) {LineJoin=PenLineJoin.Round},Art.Glyph(c.favorite ? "star" : "folder"));
            d.Pop();
            d.PushTransform(new TranslateTransform(w-19,2));
            d.DrawGeometry(null,new Pen(Art.Ink(Palette.Muted),1.35),Art.Glyph("right"));
            d.Pop();
            int last=c.Title.LastIndexOf('/');
            string title=c.Title.Substring(last+1)+(c.sleeping ? " · 休眠中" : "");
            d.DrawText(Label(title,16,Palette.Text,w-56,true),new Point(34,0));
            string info=(last<0 ? "" : c.Title.Substring(0,last)+"    /    ")+c.count+" 个组件";
            d.DrawText(Label(info,13,Palette.Muted,w),new Point(0,37));
            double x=0;
            foreach(string kind in c.kinds) {
                var text=Label(kind,12,Palette.Text,w);
                if(x+text.Width+15>w) {
                    d.DrawText(Label("…",12,Palette.Muted,20),new Point(Math.Min(x,w-14),76));
                    break;
                }
                var color=kind=="Python" || kind=="Docker" ? Palette.Ice : kind=="JS/TS" ? Palette.Rose : Palette.Cyan;
                d.DrawEllipse(Art.Ink(color),null,new Point(x+4,85),4,4);
                d.DrawText(text,new Point(x+14,76));
                x+=text.Width+29;
            }
            if(c.tags.Length>0 && w-x>30)
                d.DrawText(Label("#"+String.Join("  #",c.tags),12,Palette.Accent,w-x),new Point(x,76));
        }
    }

    // A lightweight index illustration for the empty workspace, with no bitmap cache.
    internal sealed class WorkspaceArt : FrameworkElement {
        protected override void OnRender(DrawingContext dc) {
            if(ActualWidth<670) return;
            dc.PushTransform(new TranslateTransform(ActualWidth-273,(ActualHeight-176)/2));
            var line=new Pen(Art.Ink("#B7DBDF"),1.4);
            var teal=new Pen(Art.Ink(Palette.Accent),1.6);
            dc.DrawGeometry(null,line,Geometry.Parse("M32 30V129 Q32 143 46 143H73 M32 91H73"));
            dc.DrawRoundedRectangle(Art.Ink(Palette.Tint),null,new Rect(9,6,46,46),12,12);
            dc.PushTransform(new TranslateTransform(20,17));
            dc.DrawGeometry(null,teal,Art.Glyph("open")); dc.Pop();
            for(int i=0;i<2;i++) {
                double y=91+i*52;
                dc.DrawRoundedRectangle(Art.Ink(Palette.Paper),line,new Rect(73,y-20,146,40),9,9);
                dc.DrawEllipse(Art.Ink(i==0 ? Palette.Ice : Palette.Rose),null,new Point(94,y),5,5);
                dc.DrawRoundedRectangle(Art.Ink("#CBDFE2"),null,new Rect(110,y-3, i==0 ? 62 : 45,6),3,3);
                dc.PushTransform(new TranslateTransform(189,y));
                dc.DrawGeometry(null,teal,Geometry.Parse("M0 0l4 4 8 -9")); dc.Pop();
            }
            dc.Pop();
        }
    }
}
