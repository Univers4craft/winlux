// System.Drawing : le reste de Point, Size, SizeF et Rectangle (#733),
// d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « Point Struct », « Size Struct », « SizeF Struct », « Rectangle Struct »).
// Licence GPL 3. Aucun code de Microsoft, de Mono ou de Wine.
using System;

namespace System.Drawing
{
    public partial struct Point
    {
        public Point(Size sz) : this(sz.Width, sz.Height) { }
        public Point(int dw) : this((short)(dw & 0xFFFF), (short)((dw >> 16) & 0xFFFF)) { }

        public void Offset(int dx, int dy) { X = X + dx; Y = Y + dy; }
        public void Offset(Point p) { Offset(p.X, p.Y); }

        public static Point Add(Point pt, Size sz) { return new Point(pt.X + sz.Width, pt.Y + sz.Height); }
        public static Point Subtract(Point pt, Size sz) { return new Point(pt.X - sz.Width, pt.Y - sz.Height); }
        public static Point operator +(Point pt, Size sz) { return Add(pt, sz); }
        public static Point operator -(Point pt, Size sz) { return Subtract(pt, sz); }
        public static explicit operator Size(Point p) { return new Size(p.X, p.Y); }

        public static Point Ceiling(PointF value) { return new Point((int)Math.Ceiling(value.X), (int)Math.Ceiling(value.Y)); }
        public static Point Round(PointF value) { return new Point((int)Math.Round(value.X), (int)Math.Round(value.Y)); }
        public static Point Truncate(PointF value) { return new Point((int)value.X, (int)value.Y); }
    }

    public partial struct Size
    {
        public static Size Add(Size sz1, Size sz2) { return sz1 + sz2; }
        public static Size Subtract(Size sz1, Size sz2) { return sz1 - sz2; }
        public static implicit operator SizeF(Size p) { return new SizeF(p.Width, p.Height); }
        public static explicit operator Point(Size size) { return new Point(size.Width, size.Height); }
        public static Size Ceiling(SizeF value) { return new Size((int)Math.Ceiling(value.Width), (int)Math.Ceiling(value.Height)); }
        public static Size Round(SizeF value) { return new Size((int)Math.Round(value.Width), (int)Math.Round(value.Height)); }
        public static Size Truncate(SizeF value) { return new Size((int)value.Width, (int)value.Height); }
    }

    public partial struct SizeF
    {
        public SizeF(SizeF size) : this(size.Width, size.Height) { }
        public SizeF(PointF pt) : this(pt.X, pt.Y) { }
        public static SizeF operator +(SizeF a, SizeF b) { return new SizeF(a.Width + b.Width, a.Height + b.Height); }
        public static SizeF operator -(SizeF a, SizeF b) { return new SizeF(a.Width - b.Width, a.Height - b.Height); }
        public static SizeF Add(SizeF a, SizeF b) { return a + b; }
        public static SizeF Subtract(SizeF a, SizeF b) { return a - b; }
        public PointF ToPointF() { return new PointF(Width, Height); }
        public override string ToString() { return "{Width=" + Width + ", Height=" + Height + "}"; }
    }

    public partial struct Rectangle
    {
        public static Rectangle FromLTRB(int left, int top, int right, int bottom) { return new Rectangle(left, top, right - left, bottom - top); }

        public bool Contains(Point pt) { return Contains(pt.X, pt.Y); }
        public bool Contains(Rectangle rect) { return X <= rect.X && rect.Right <= Right && Y <= rect.Y && rect.Bottom <= Bottom; }

        public void Inflate(int width, int height) { X = X - width; Y = Y - height; Width = Width + 2 * width; Height = Height + 2 * height; }
        public void Inflate(Size size) { Inflate(size.Width, size.Height); }
        public static Rectangle Inflate(Rectangle rect, int x, int y) { Rectangle r = rect; r.Inflate(x, y); return r; }

        public void Offset(int x, int y) { X = X + x; Y = Y + y; }
        public void Offset(Point pos) { Offset(pos.X, pos.Y); }

        public bool IntersectsWith(Rectangle rect) { return rect.X < Right && X < rect.Right && rect.Y < Bottom && Y < rect.Bottom; }

        public void Intersect(Rectangle rect) { this = Intersect(rect, this); }

        public static Rectangle Intersect(Rectangle a, Rectangle b)
        {
            int x1 = Math.Max(a.X, b.X), x2 = Math.Min(a.Right, b.Right), y1 = Math.Max(a.Y, b.Y), y2 = Math.Min(a.Bottom, b.Bottom);
            return x2 >= x1 && y2 >= y1 ? new Rectangle(x1, y1, x2 - x1, y2 - y1) : Empty;
        }

        public static Rectangle Union(Rectangle a, Rectangle b)
        {
            int x1 = Math.Min(a.X, b.X), x2 = Math.Max(a.Right, b.Right), y1 = Math.Min(a.Y, b.Y), y2 = Math.Max(a.Bottom, b.Bottom);
            return new Rectangle(x1, y1, x2 - x1, y2 - y1);
        }

        public static Rectangle Ceiling(RectangleF value) { return new Rectangle((int)Math.Ceiling(value.X), (int)Math.Ceiling(value.Y), (int)Math.Ceiling(value.Width), (int)Math.Ceiling(value.Height)); }
        public static Rectangle Round(RectangleF value) { return new Rectangle((int)Math.Round(value.X), (int)Math.Round(value.Y), (int)Math.Round(value.Width), (int)Math.Round(value.Height)); }
        public static Rectangle Truncate(RectangleF value) { return new Rectangle((int)value.X, (int)value.Y, (int)value.Width, (int)value.Height); }
    }
}

namespace System
{
    public class DivideByZeroException : ArithmeticException
    {
        public DivideByZeroException() : base("Attempted to divide by zero.") { }
        public DivideByZeroException(string message) : base(message) { }
        public DivideByZeroException(string message, Exception innerException) : base(message) { }
    }
}
