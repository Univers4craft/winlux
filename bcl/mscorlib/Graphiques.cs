// System.Drawing de la mscorlib Winlux, lot 2 (#733) : Graphics, Image,
// Bitmap, pinceaux, stylos, StringFormat et les structures en virgule
// flottante, sur l'API plate de notre gdiplus.dll (GdipCreateFromHDC,
// GdipFillRectangle, GdipDrawString…), comme le System.Drawing du .NET
// Framework. Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « Graphics Class », « Image Class », « Bitmap Class », « Brush »,
// « SolidBrush », « Pen », « Brushes », « Pens », « SystemBrushes »,
// « SystemPens », « StringFormat », « PointF », « RectangleF »,
// « ImageFormat », « PixelFormat », « BitmapData »…) et celle de l'API plate
// GDI+ (« GDI+ Flat API » sur Learn). Aucun code de Microsoft, de Mono ou de
// Wine.
using System;
using System.Collections.Generic;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.IO;
using System.Runtime.InteropServices;

namespace System.Drawing
{
    // ── Appels GDI+ (notre gdiplus.dll) ──

    internal static class Gdip
    {
        private static bool s_demarre;
        private static readonly object s_verrou = new object();

        [DllImport("gdiplus.dll")]
        private static extern int GdiplusStartup(out IntPtr token, IntPtr input, IntPtr output);

        // GdiplusStartupInput : version 1, le reste à zéro.
        public static void Demarrer()
        {
            if (s_demarre) return;
            lock (s_verrou)
            {
                if (s_demarre) return;
                IntPtr entree = Marshal.AllocHGlobal(24);
                for (int i = 0; i < 24; i += 4) Marshal.WriteInt32(entree, i, 0);
                Marshal.WriteInt32(entree, 0, 1);
                IntPtr jeton;
                GdiplusStartup(out jeton, entree, IntPtr.Zero);
                Marshal.FreeHGlobal(entree);
                s_demarre = true;
            }
        }

        // Learn « Status Enumeration » de GDI+ → exceptions de System.Drawing.
        public static void Verifier(int statut)
        {
            switch (statut)
            {
                case 0: return;
                case 2: throw new ArgumentException("Parameter is not valid.");
                case 3: throw new OutOfMemoryException("Out of memory.");
                case 4: throw new InvalidOperationException("Object is currently in use elsewhere.");
                case 6: throw new NotImplementedException("Not implemented.");
                case 10: throw new FileNotFoundException("File not found.");
                case 11: throw new OverflowException("Overflow error.");
                default: throw new ExternalException("A generic error occurred in GDI+.", statut);
            }
        }

        [DllImport("gdiplus.dll")] public static extern int GdipCreateFromHDC(IntPtr hdc, out IntPtr g);
        [DllImport("gdiplus.dll")] public static extern int GdipGetPageUnit(IntPtr g, out int unit);
        [DllImport("gdiplus.dll")] public static extern int GdipSetPageUnit(IntPtr g, int unit);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateFromHWND(IntPtr hwnd, out IntPtr g);
        [DllImport("gdiplus.dll")] public static extern int GdipGetImageGraphicsContext(IntPtr image, out IntPtr g);
        [DllImport("gdiplus.dll")] public static extern int GdipDeleteGraphics(IntPtr g);
        [DllImport("gdiplus.dll")] public static extern int GdipGetDC(IntPtr g, out IntPtr hdc);
        [DllImport("gdiplus.dll")] public static extern int GdipReleaseDC(IntPtr g, IntPtr hdc);
        [DllImport("gdiplus.dll")] public static extern int GdipGraphicsClear(IntPtr g, int argb);
        [DllImport("gdiplus.dll")] public static extern int GdipFlush(IntPtr g, int intention);
        [DllImport("gdiplus.dll")] public static extern int GdipSetSmoothingMode(IntPtr g, int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipGetSmoothingMode(IntPtr g, out int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipSetInterpolationMode(IntPtr g, int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipGetInterpolationMode(IntPtr g, out int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipSetTextRenderingHint(IntPtr g, int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipGetTextRenderingHint(IntPtr g, out int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipSetCompositingQuality(IntPtr g, int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipGetCompositingQuality(IntPtr g, out int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipSetCompositingMode(IntPtr g, int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipSetPixelOffsetMode(IntPtr g, int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipGetPixelOffsetMode(IntPtr g, out int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipGetDpiX(IntPtr g, out float dpi);
        [DllImport("gdiplus.dll")] public static extern int GdipGetDpiY(IntPtr g, out float dpi);
        [DllImport("gdiplus.dll")] public static extern int GdipTranslateWorldTransform(IntPtr g, float dx, float dy, int order);
        [DllImport("gdiplus.dll")] public static extern int GdipScaleWorldTransform(IntPtr g, float sx, float sy, int order);
        [DllImport("gdiplus.dll")] public static extern int GdipRotateWorldTransform(IntPtr g, float angle, int order);
        [DllImport("gdiplus.dll")] public static extern int GdipResetWorldTransform(IntPtr g);
        [DllImport("gdiplus.dll")] public static extern int GdipSetClipRect(IntPtr g, float x, float y, float w, float h, int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipSetClipRegion(IntPtr g, IntPtr region, int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipSetClipPath(IntPtr g, IntPtr path, int mode);
        [DllImport("gdiplus.dll")] public static extern int GdipResetClip(IntPtr g);
        [DllImport("gdiplus.dll")] public static extern int GdipGetClipBounds(IntPtr g, IntPtr rect);
        [DllImport("gdiplus.dll")] public static extern int GdipGetVisibleClipBounds(IntPtr g, IntPtr rect);
        [DllImport("gdiplus.dll")] public static extern int GdipSaveGraphics(IntPtr g, out int state);
        [DllImport("gdiplus.dll")] public static extern int GdipRestoreGraphics(IntPtr g, int state);

        [DllImport("gdiplus.dll")] public static extern int GdipDrawLine(IntPtr g, IntPtr pen, float x1, float y1, float x2, float y2);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawLines(IntPtr g, IntPtr pen, IntPtr points, int count);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawRectangle(IntPtr g, IntPtr pen, float x, float y, float w, float h);
        [DllImport("gdiplus.dll")] public static extern int GdipFillRectangle(IntPtr g, IntPtr brush, float x, float y, float w, float h);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawEllipse(IntPtr g, IntPtr pen, float x, float y, float w, float h);
        [DllImport("gdiplus.dll")] public static extern int GdipFillEllipse(IntPtr g, IntPtr brush, float x, float y, float w, float h);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawArc(IntPtr g, IntPtr pen, float x, float y, float w, float h, float start, float sweep);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawPie(IntPtr g, IntPtr pen, float x, float y, float w, float h, float start, float sweep);
        [DllImport("gdiplus.dll")] public static extern int GdipFillPie(IntPtr g, IntPtr brush, float x, float y, float w, float h, float start, float sweep);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawPolygon(IntPtr g, IntPtr pen, IntPtr points, int count);
        [DllImport("gdiplus.dll")] public static extern int GdipFillPolygon(IntPtr g, IntPtr brush, IntPtr points, int count, int fillMode);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawBezier(IntPtr g, IntPtr pen, float x1, float y1, float x2, float y2, float x3, float y3, float x4, float y4);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawPath(IntPtr g, IntPtr pen, IntPtr path);
        [DllImport("gdiplus.dll")] public static extern int GdipFillPath(IntPtr g, IntPtr brush, IntPtr path);
        [DllImport("gdiplus.dll")] public static extern int GdipFillRegion(IntPtr g, IntPtr brush, IntPtr region);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawImageRectI(IntPtr g, IntPtr image, int x, int y, int w, int h);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawImageRect(IntPtr g, IntPtr image, float x, float y, float w, float h);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawImage(IntPtr g, IntPtr image, float x, float y);
        [DllImport("gdiplus.dll")] public static extern int GdipDrawImageRectRect(IntPtr g, IntPtr image, float dx, float dy, float dw, float dh,
            float sx, float sy, float sw, float sh, int unit, IntPtr attributes, IntPtr callback, IntPtr data);
        [DllImport("gdiplus.dll", CharSet = CharSet.Unicode)]
        public static extern int GdipDrawString(IntPtr g, string text, int length, IntPtr font, IntPtr layout, IntPtr format, IntPtr brush);
        [DllImport("gdiplus.dll", CharSet = CharSet.Unicode)]
        public static extern int GdipMeasureString(IntPtr g, string text, int length, IntPtr font, IntPtr layout, IntPtr format,
            IntPtr bounds, out int codepoints, out int lines);

        [DllImport("gdiplus.dll")] public static extern int GdipCreateSolidFill(int argb, out IntPtr brush);
        [DllImport("gdiplus.dll")] public static extern int GdipSetSolidFillColor(IntPtr brush, int argb);
        [DllImport("gdiplus.dll")] public static extern int GdipCloneBrush(IntPtr brush, out IntPtr clone);
        [DllImport("gdiplus.dll")] public static extern int GdipDeleteBrush(IntPtr brush);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateLineBrushFromRect(IntPtr rect, int c1, int c2, int mode, int wrap, out IntPtr brush);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateLineBrush(IntPtr point1, IntPtr point2, int c1, int c2, int wrap, out IntPtr brush);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateLineBrushFromRectWithAngle(IntPtr rect, int c1, int c2, float angle, bool scalable, int wrap, out IntPtr brush);
        [DllImport("gdiplus.dll")] public static extern int GdipSetLinePresetBlend(IntPtr brush, IntPtr colors, IntPtr positions, int count);
        [DllImport("gdiplus.dll")] public static extern int GdipCreatePathGradientFromPath(IntPtr path, out IntPtr brush);
        [DllImport("gdiplus.dll")] public static extern int GdipCreatePathGradient(IntPtr points, int count, int wrap, out IntPtr brush);
        [DllImport("gdiplus.dll")] public static extern int GdipSetPathGradientCenterColor(IntPtr brush, int argb);
        [DllImport("gdiplus.dll")] public static extern int GdipSetPathGradientSurroundColorsWithCount(IntPtr brush, IntPtr colors, ref int count);
        [DllImport("gdiplus.dll")] public static extern int GdipSetPathGradientCenterPoint(IntPtr brush, IntPtr point);
        [DllImport("gdiplus.dll")] public static extern int GdipSetPathGradientPresetBlend(IntPtr brush, IntPtr colors, IntPtr positions, int count);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateTexture(IntPtr image, int wrap, out IntPtr brush);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateHatchBrush(int style, int fore, int back, out IntPtr brush);

        [DllImport("gdiplus.dll")] public static extern int GdipCreatePen1(int argb, float width, int unit, out IntPtr pen);
        [DllImport("gdiplus.dll")] public static extern int GdipCreatePen2(IntPtr brush, float width, int unit, out IntPtr pen);
        [DllImport("gdiplus.dll")] public static extern int GdipDeletePen(IntPtr pen);
        [DllImport("gdiplus.dll")] public static extern int GdipClonePen(IntPtr pen, out IntPtr clone);
        [DllImport("gdiplus.dll")] public static extern int GdipSetPenColor(IntPtr pen, int argb);
        [DllImport("gdiplus.dll")] public static extern int GdipSetPenWidth(IntPtr pen, float width);
        [DllImport("gdiplus.dll")] public static extern int GdipSetPenDashStyle(IntPtr pen, int style);

        [DllImport("gdiplus.dll", CharSet = CharSet.Unicode)] public static extern int GdipLoadImageFromFile(string file, out IntPtr image);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateBitmapFromScan0(int w, int h, int stride, int format, IntPtr scan0, out IntPtr bitmap);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateBitmapFromHICON(IntPtr icon, out IntPtr bitmap);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateBitmapFromHBITMAP(IntPtr hbm, IntPtr palette, out IntPtr bitmap);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateHBITMAPFromBitmap(IntPtr bitmap, out IntPtr hbm, int background);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateHICONFromBitmap(IntPtr bitmap, out IntPtr icon);
        [DllImport("gdiplus.dll")] public static extern int GdipCloneImage(IntPtr image, out IntPtr clone);
        [DllImport("gdiplus.dll")] public static extern int GdipDisposeImage(IntPtr image);
        [DllImport("gdiplus.dll")] public static extern int GdipGetImageWidth(IntPtr image, out int w);
        [DllImport("gdiplus.dll")] public static extern int GdipGetImageHeight(IntPtr image, out int h);
        [DllImport("gdiplus.dll")] public static extern int GdipGetImagePixelFormat(IntPtr image, out int format);
        [DllImport("gdiplus.dll")] public static extern int GdipGetImageHorizontalResolution(IntPtr image, out float r);
        [DllImport("gdiplus.dll")] public static extern int GdipGetImageVerticalResolution(IntPtr image, out float r);
        [DllImport("gdiplus.dll")] public static extern int GdipGetImageRawFormat(IntPtr image, IntPtr guid);
        [DllImport("gdiplus.dll")] public static extern int GdipGetImageFlags(IntPtr image, out int flags);
        [DllImport("gdiplus.dll")] public static extern int GdipBitmapGetPixel(IntPtr bitmap, int x, int y, out int argb);
        [DllImport("gdiplus.dll")] public static extern int GdipBitmapSetPixel(IntPtr bitmap, int x, int y, int argb);
        [DllImport("gdiplus.dll")] public static extern int GdipBitmapSetResolution(IntPtr bitmap, float x, float y);
        [DllImport("gdiplus.dll")] public static extern int GdipBitmapLockBits(IntPtr bitmap, IntPtr rect, int flags, int format, IntPtr data);
        [DllImport("gdiplus.dll")] public static extern int GdipBitmapUnlockBits(IntPtr bitmap, IntPtr data);
        [DllImport("gdiplus.dll")] public static extern int GdipImageRotateFlip(IntPtr image, int type);
        [DllImport("gdiplus.dll")] public static extern int GdipGetImageThumbnail(IntPtr image, int w, int h, out IntPtr thumb, IntPtr callback, IntPtr data);
        [DllImport("gdiplus.dll", CharSet = CharSet.Unicode)]
        public static extern int GdipSaveImageToFile(IntPtr image, string file, IntPtr encoder, IntPtr parameters);

        [DllImport("gdiplus.dll")] public static extern int GdipCreateFontFromDC(IntPtr hdc, out IntPtr font);
        [DllImport("gdiplus.dll")] public static extern int GdipDeleteFont(IntPtr font);

        [DllImport("gdiplus.dll")] public static extern int GdipCreateStringFormat(int flags, int language, out IntPtr format);
        [DllImport("gdiplus.dll")] public static extern int GdipDeleteStringFormat(IntPtr format);
        [DllImport("gdiplus.dll")] public static extern int GdipSetStringFormatAlign(IntPtr format, int align);
        [DllImport("gdiplus.dll")] public static extern int GdipSetStringFormatLineAlign(IntPtr format, int align);
        [DllImport("gdiplus.dll")] public static extern int GdipSetStringFormatTrimming(IntPtr format, int trimming);
        [DllImport("gdiplus.dll")] public static extern int GdipSetStringFormatHotkeyPrefix(IntPtr format, int prefix);
        [DllImport("gdiplus.dll")] public static extern int GdipSetStringFormatFlags(IntPtr format, int flags);

        [DllImport("gdiplus.dll")] public static extern int GdipCreatePath(int fillMode, out IntPtr path);
        [DllImport("gdiplus.dll")] public static extern int GdipDeletePath(IntPtr path);
        [DllImport("gdiplus.dll")] public static extern int GdipAddPathLine(IntPtr path, float x1, float y1, float x2, float y2);
        [DllImport("gdiplus.dll")] public static extern int GdipAddPathArc(IntPtr path, float x, float y, float w, float h, float start, float sweep);
        [DllImport("gdiplus.dll")] public static extern int GdipAddPathRectangle(IntPtr path, float x, float y, float w, float h);
        [DllImport("gdiplus.dll")] public static extern int GdipAddPathEllipse(IntPtr path, float x, float y, float w, float h);
        [DllImport("gdiplus.dll")] public static extern int GdipAddPathPolygon(IntPtr path, IntPtr points, int count);
        [DllImport("gdiplus.dll")] public static extern int GdipAddPathBezier(IntPtr path, float x1, float y1, float x2, float y2, float x3, float y3, float x4, float y4);
        [DllImport("gdiplus.dll")] public static extern int GdipClosePathFigure(IntPtr path);
        [DllImport("gdiplus.dll")] public static extern int GdipStartPathFigure(IntPtr path);
        [DllImport("gdiplus.dll")] public static extern int GdipResetPath(IntPtr path);

        [DllImport("gdiplus.dll")] public static extern int GdipCreateRegion(out IntPtr region);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateRegionRect(IntPtr rect, out IntPtr region);
        [DllImport("gdiplus.dll")] public static extern int GdipCreateRegionPath(IntPtr path, out IntPtr region);
        [DllImport("gdiplus.dll")] public static extern int GdipDeleteRegion(IntPtr region);
        [DllImport("gdiplus.dll")] public static extern int GdipGetRegionHRgn(IntPtr region, IntPtr g, out IntPtr hrgn);

        [DllImport("gdiplus.dll")] public static extern int GdipCreateImageAttributes(out IntPtr attributes);
        [DllImport("gdiplus.dll")] public static extern int GdipDisposeImageAttributes(IntPtr attributes);
        [DllImport("gdiplus.dll")] public static extern int GdipSetImageAttributesColorMatrix(IntPtr attributes, int type, bool enable,
            IntPtr matrix, IntPtr gray, int flags);

        // Tableau de points flottants (x, y) en mémoire non gérée.
        public static IntPtr Points(PointF[] pts)
        {
            IntPtr p = Marshal.AllocHGlobal(Math.Max(1, pts.Length) * 8);
            for (int i = 0; i < pts.Length; i++)
            {
                EcrireFloat(p, i * 8, pts[i].X);
                EcrireFloat(p, i * 8 + 4, pts[i].Y);
            }
            return p;
        }

        public static IntPtr Points(Point[] pts)
        {
            PointF[] f = new PointF[pts.Length];
            for (int i = 0; i < pts.Length; i++) f[i] = new PointF(pts[i].X, pts[i].Y);
            return Points(f);
        }

        public static IntPtr Rect(RectangleF r)
        {
            IntPtr p = Marshal.AllocHGlobal(16);
            EcrireFloat(p, 0, r.X); EcrireFloat(p, 4, r.Y); EcrireFloat(p, 8, r.Width); EcrireFloat(p, 12, r.Height);
            return p;
        }

        public static RectangleF LireRect(IntPtr p)
        {
            return new RectangleF(LireFloat(p, 0), LireFloat(p, 4), LireFloat(p, 8), LireFloat(p, 12));
        }

        public static unsafe void EcrireFloat(IntPtr p, int decalage, float v)
        {
            Marshal.WriteInt32(p, decalage, *(int*)&v);
        }

        public static unsafe float LireFloat(IntPtr p, int decalage)
        {
            int v = Marshal.ReadInt32(p, decalage);
            return *(float*)&v;
        }
    }

    // ── Structures en virgule flottante ──

    public struct PointF
    {
        public static readonly PointF Empty = new PointF();
        private float _x, _y;
        public PointF(float x, float y) { _x = x; _y = y; }
        public float X { get { return _x; } set { _x = value; } }
        public float Y { get { return _y; } set { _y = value; } }
        public bool IsEmpty { get { return _x == 0f && _y == 0f; } }
        public static bool operator ==(PointF a, PointF b) { return a._x == b._x && a._y == b._y; }
        public static bool operator !=(PointF a, PointF b) { return !(a == b); }
        public static implicit operator PointF(Point p) { return new PointF(p.X, p.Y); }
        public override bool Equals(object obj) { return obj is PointF && this == (PointF)obj; }
        public override int GetHashCode() { return _x.GetHashCode() ^ _y.GetHashCode(); }
        public override string ToString() { return "{X=" + _x + ", Y=" + _y + "}"; }
    }

    public struct RectangleF
    {
        public static readonly RectangleF Empty = new RectangleF();
        private float _x, _y, _w, _h;
        public RectangleF(float x, float y, float width, float height) { _x = x; _y = y; _w = width; _h = height; }
        public RectangleF(PointF location, SizeF size) { _x = location.X; _y = location.Y; _w = size.Width; _h = size.Height; }
        public float X { get { return _x; } set { _x = value; } }
        public float Y { get { return _y; } set { _y = value; } }
        public float Width { get { return _w; } set { _w = value; } }
        public float Height { get { return _h; } set { _h = value; } }
        public float Left { get { return _x; } }
        public float Top { get { return _y; } }
        public float Right { get { return _x + _w; } }
        public float Bottom { get { return _y + _h; } }
        public PointF Location { get { return new PointF(_x, _y); } set { _x = value.X; _y = value.Y; } }
        public SizeF Size { get { return new SizeF(_w, _h); } set { _w = value.Width; _h = value.Height; } }
        public bool IsEmpty { get { return _w <= 0f || _h <= 0f; } }
        public static RectangleF FromLTRB(float l, float t, float r, float b) { return new RectangleF(l, t, r - l, b - t); }
        public bool Contains(float x, float y) { return x >= _x && x < _x + _w && y >= _y && y < _y + _h; }
        public bool Contains(PointF pt) { return Contains(pt.X, pt.Y); }
        public void Inflate(float x, float y) { _x -= x; _y -= y; _w += 2 * x; _h += 2 * y; }
        public void Offset(float x, float y) { _x += x; _y += y; }
        public bool IntersectsWith(RectangleF r) { return r._x < _x + _w && _x < r._x + r._w && r._y < _y + _h && _y < r._y + r._h; }

        public static RectangleF Intersect(RectangleF a, RectangleF b)
        {
            float l = Math.Max(a._x, b._x), r = Math.Min(a.Right, b.Right);
            float t = Math.Max(a._y, b._y), bo = Math.Min(a.Bottom, b.Bottom);
            if (r >= l && bo >= t) return new RectangleF(l, t, r - l, bo - t);
            return Empty;
        }

        public static RectangleF Union(RectangleF a, RectangleF b)
        {
            return FromLTRB(Math.Min(a._x, b._x), Math.Min(a._y, b._y), Math.Max(a.Right, b.Right), Math.Max(a.Bottom, b.Bottom));
        }

        public static implicit operator RectangleF(Rectangle r) { return new RectangleF(r.X, r.Y, r.Width, r.Height); }
        public static bool operator ==(RectangleF a, RectangleF b) { return a._x == b._x && a._y == b._y && a._w == b._w && a._h == b._h; }
        public static bool operator !=(RectangleF a, RectangleF b) { return !(a == b); }
        public override bool Equals(object obj) { return obj is RectangleF && this == (RectangleF)obj; }
        public override int GetHashCode() { return _x.GetHashCode() ^ _y.GetHashCode() ^ _w.GetHashCode() ^ _h.GetHashCode(); }
        public override string ToString() { return "{X=" + _x + ",Y=" + _y + ",Width=" + _w + ",Height=" + _h + "}"; }
    }

    public enum ContentAlignment
    {
        TopLeft = 1, TopCenter = 2, TopRight = 4, MiddleLeft = 16, MiddleCenter = 32, MiddleRight = 64,
        BottomLeft = 256, BottomCenter = 512, BottomRight = 1024
    }

    public enum StringAlignment { Near = 0, Center = 1, Far = 2 }

    public enum StringTrimming { None = 0, Character = 1, Word = 2, EllipsisCharacter = 3, EllipsisWord = 4, EllipsisPath = 5 }

    [Flags]
    public enum StringFormatFlags
    {
        DirectionRightToLeft = 0x1, DirectionVertical = 0x2, FitBlackBox = 0x4, DisplayFormatControl = 0x20,
        NoFontFallback = 0x400, MeasureTrailingSpaces = 0x800, NoWrap = 0x1000, LineLimit = 0x2000, NoClip = 0x4000
    }

    public enum RotateFlipType
    {
        RotateNoneFlipNone = 0, Rotate90FlipNone = 1, Rotate180FlipNone = 2, Rotate270FlipNone = 3,
        RotateNoneFlipX = 4, Rotate90FlipX = 5, Rotate180FlipX = 6, Rotate270FlipX = 7,
        RotateNoneFlipY = 6, Rotate90FlipY = 7, Rotate180FlipY = 4, Rotate270FlipY = 5,
        RotateNoneFlipXY = 2, Rotate90FlipXY = 3, Rotate180FlipXY = 0, Rotate270FlipXY = 1
    }

    // Learn « IDeviceContext » : Graphics le fournit à TextRenderer et aux
    // rendus des styles visuels.
    public interface IDeviceContext : IDisposable
    {
        IntPtr GetHdc();
        void ReleaseHdc();
    }

    // ── Pinceaux ──

    public abstract class Brush : MarshalByRefObject, ICloneable, IDisposable
    {
        internal IntPtr _natif;

        internal IntPtr Natif { get { return _natif; } }

        public abstract object Clone();

        public void Dispose() { Dispose(true); }

        protected virtual void Dispose(bool disposing)
        {
            if (_natif != IntPtr.Zero) { Gdip.GdipDeleteBrush(_natif); _natif = IntPtr.Zero; }
        }

        ~Brush() { Dispose(false); }
    }

    public sealed class SolidBrush : Brush
    {
        private Color _couleur;
        private readonly bool _immuable;

        public SolidBrush(Color color) : this(color, false) { }

        internal SolidBrush(Color color, bool immuable)
        {
            Gdip.Demarrer();
            _couleur = color;
            _immuable = immuable;
            IntPtr b;
            Gdip.Verifier(Gdip.GdipCreateSolidFill(color.ToArgb(), out b));
            _natif = b;
        }

        public Color Color
        {
            get { return _couleur; }
            set
            {
                if (_immuable) throw new ArgumentException("Changes cannot be made to Brush because permissions are not valid.");
                _couleur = value;
                Gdip.GdipSetSolidFillColor(_natif, value.ToArgb());
            }
        }

        public override object Clone() { return new SolidBrush(_couleur); }

        protected override void Dispose(bool disposing)
        {
            // Learn : les pinceaux de Brushes et SystemBrushes ne se libèrent pas.
            if (_immuable && disposing) throw new ArgumentException("Changes cannot be made to Brush because permissions are not valid.");
            base.Dispose(disposing);
        }
    }

    public sealed class TextureBrush : Brush
    {
        private readonly Image _image;

        public TextureBrush(Image bitmap) : this(bitmap, WrapMode.Tile) { }

        public TextureBrush(Image image, WrapMode wrapMode)
        {
            if (image == null) throw new ArgumentNullException("image");
            Gdip.Demarrer();
            _image = image;
            IntPtr b;
            Gdip.Verifier(Gdip.GdipCreateTexture(image.Natif, (int)wrapMode, out b));
            _natif = b;
        }

        public Image Image { get { return _image; } }
        public override object Clone() { return new TextureBrush(_image); }
    }

    // Learn « Brushes Class » : un pinceau par couleur nommée, gardé.
    public sealed class Brushes
    {
        private static readonly Dictionary<int, Brush> s_cache = new Dictionary<int, Brush>();

        private Brushes() { }

        internal static Brush De(KnownColor k)
        {
            lock (s_cache)
            {
                Brush b;
                if (!s_cache.TryGetValue((int)k, out b))
                {
                    b = new SolidBrush(Color.FromKnownColor(k), true);
                    s_cache[(int)k] = b;
                }
                return b;
            }
        }

        public static Brush Transparent { get { return De(KnownColor.Transparent); } }
        public static Brush Black { get { return De(KnownColor.Black); } }
        public static Brush White { get { return De(KnownColor.White); } }
        public static Brush Gray { get { return De(KnownColor.Gray); } }
        public static Brush DarkGray { get { return De(KnownColor.DarkGray); } }
        public static Brush LightGray { get { return De(KnownColor.LightGray); } }
        public static Brush Red { get { return De(KnownColor.Red); } }
        public static Brush Green { get { return De(KnownColor.Green); } }
        public static Brush Blue { get { return De(KnownColor.Blue); } }
        public static Brush Yellow { get { return De(KnownColor.Yellow); } }
        public static Brush Orange { get { return De(KnownColor.Orange); } }
        public static Brush Navy { get { return De(KnownColor.Navy); } }
        public static Brush DarkBlue { get { return De(KnownColor.DarkBlue); } }
        public static Brush DarkGreen { get { return De(KnownColor.DarkGreen); } }
        public static Brush DarkRed { get { return De(KnownColor.DarkRed); } }
        public static Brush Silver { get { return De(KnownColor.Silver); } }
        public static Brush WhiteSmoke { get { return De(KnownColor.WhiteSmoke); } }
    }

    public sealed class SystemBrushes
    {
        private SystemBrushes() { }

        public static Brush FromSystemColor(Color c)
        {
            if (!c.IsSystemColor) throw new ArgumentException("The color " + c.ToString() + " is not a system color.");
            return Brushes.De(c.ToKnownColor());
        }

        public static Brush Control { get { return Brushes.De(KnownColor.Control); } }
        public static Brush ControlDark { get { return Brushes.De(KnownColor.ControlDark); } }
        public static Brush ControlLight { get { return Brushes.De(KnownColor.ControlLight); } }
        public static Brush ControlText { get { return Brushes.De(KnownColor.ControlText); } }
        public static Brush GrayText { get { return Brushes.De(KnownColor.GrayText); } }
        public static Brush Highlight { get { return Brushes.De(KnownColor.Highlight); } }
        public static Brush HighlightText { get { return Brushes.De(KnownColor.HighlightText); } }
        public static Brush Info { get { return Brushes.De(KnownColor.Info); } }
        public static Brush InfoText { get { return Brushes.De(KnownColor.InfoText); } }
        public static Brush Menu { get { return Brushes.De(KnownColor.Menu); } }
        public static Brush MenuText { get { return Brushes.De(KnownColor.MenuText); } }
        public static Brush Window { get { return Brushes.De(KnownColor.Window); } }
        public static Brush WindowText { get { return Brushes.De(KnownColor.WindowText); } }
        public static Brush ButtonFace { get { return Brushes.De(KnownColor.ButtonFace); } }
        public static Brush ButtonShadow { get { return Brushes.De(KnownColor.ButtonShadow); } }
    }

    // ── Stylos ──

    public sealed class Pen : MarshalByRefObject, ICloneable, IDisposable
    {
        private IntPtr _natif;
        private Color _couleur;
        private float _largeur;
        private DashStyle _tirets;
        private readonly bool _immuable;

        public Pen(Color color) : this(color, 1f) { }

        public Pen(Color color, float width) : this(color, width, false) { }

        internal Pen(Color color, float width, bool immuable)
        {
            Gdip.Demarrer();
            _couleur = color;
            _largeur = width;
            _immuable = immuable;
            IntPtr p;
            Gdip.Verifier(Gdip.GdipCreatePen1(color.ToArgb(), width, 0, out p));
            _natif = p;
        }

        public Pen(Brush brush) : this(brush, 1f) { }

        public Pen(Brush brush, float width)
        {
            if (brush == null) throw new ArgumentNullException("brush");
            Gdip.Demarrer();
            SolidBrush s = brush as SolidBrush;
            _couleur = s != null ? s.Color : Color.Black;
            _largeur = width;
            IntPtr p;
            Gdip.Verifier(Gdip.GdipCreatePen2(brush.Natif, width, 0, out p));
            _natif = p;
        }

        internal IntPtr Natif { get { return _natif; } }

        public Color Color
        {
            get { return _couleur; }
            set { Modifiable(); _couleur = value; Gdip.GdipSetPenColor(_natif, value.ToArgb()); }
        }

        public float Width
        {
            get { return _largeur; }
            set { Modifiable(); _largeur = value; Gdip.GdipSetPenWidth(_natif, value); }
        }

        public DashStyle DashStyle
        {
            get { return _tirets; }
            set { Modifiable(); _tirets = value; Gdip.GdipSetPenDashStyle(_natif, (int)value); }
        }

        private void Modifiable()
        {
            if (_immuable) throw new ArgumentException("Changes cannot be made to Pen because permissions are not valid.");
        }

        public object Clone() { Pen p = new Pen(_couleur, _largeur); p.DashStyle = _tirets; return p; }

        public void Dispose()
        {
            if (_immuable) throw new ArgumentException("Changes cannot be made to Pen because permissions are not valid.");
            Liberer();
            GC.SuppressFinalize(this);
        }

        private void Liberer()
        {
            if (_natif != IntPtr.Zero) { Gdip.GdipDeletePen(_natif); _natif = IntPtr.Zero; }
        }

        ~Pen() { Liberer(); }
    }

    public sealed class Pens
    {
        private static readonly Dictionary<int, Pen> s_cache = new Dictionary<int, Pen>();

        private Pens() { }

        internal static Pen De(KnownColor k)
        {
            lock (s_cache)
            {
                Pen p;
                if (!s_cache.TryGetValue((int)k, out p))
                {
                    p = new Pen(Color.FromKnownColor(k), 1f, true);
                    s_cache[(int)k] = p;
                }
                return p;
            }
        }

        public static Pen Transparent { get { return De(KnownColor.Transparent); } }
        public static Pen Black { get { return De(KnownColor.Black); } }
        public static Pen White { get { return De(KnownColor.White); } }
        public static Pen Gray { get { return De(KnownColor.Gray); } }
        public static Pen DarkGray { get { return De(KnownColor.DarkGray); } }
        public static Pen LightGray { get { return De(KnownColor.LightGray); } }
        public static Pen Red { get { return De(KnownColor.Red); } }
        public static Pen Green { get { return De(KnownColor.Green); } }
        public static Pen Blue { get { return De(KnownColor.Blue); } }
        public static Pen Silver { get { return De(KnownColor.Silver); } }
    }

    public sealed class SystemPens
    {
        private SystemPens() { }

        public static Pen FromSystemColor(Color c)
        {
            if (!c.IsSystemColor) throw new ArgumentException("The color " + c.ToString() + " is not a system color.");
            return Pens.De(c.ToKnownColor());
        }

        public static Pen Control { get { return Pens.De(KnownColor.Control); } }
        public static Pen ControlDark { get { return Pens.De(KnownColor.ControlDark); } }
        public static Pen ControlDarkDark { get { return Pens.De(KnownColor.ControlDarkDark); } }
        public static Pen ControlLight { get { return Pens.De(KnownColor.ControlLight); } }
        public static Pen ControlLightLight { get { return Pens.De(KnownColor.ControlLightLight); } }
        public static Pen ControlText { get { return Pens.De(KnownColor.ControlText); } }
        public static Pen GrayText { get { return Pens.De(KnownColor.GrayText); } }
        public static Pen Highlight { get { return Pens.De(KnownColor.Highlight); } }
        public static Pen WindowFrame { get { return Pens.De(KnownColor.WindowFrame); } }
        public static Pen WindowText { get { return Pens.De(KnownColor.WindowText); } }
    }

    // ── StringFormat ──

    public sealed class StringFormat : MarshalByRefObject, ICloneable, IDisposable
    {
        private IntPtr _natif;
        private StringAlignment _align, _ligne;
        private StringTrimming _coupe = StringTrimming.Character;
        private StringFormatFlags _drapeaux;
        private HotkeyPrefix _prefixe;

        public StringFormat() : this((StringFormatFlags)0, 0) { }
        public StringFormat(StringFormatFlags options) : this(options, 0) { }

        public StringFormat(StringFormatFlags options, int language)
        {
            Gdip.Demarrer();
            _drapeaux = options;
            IntPtr f;
            Gdip.Verifier(Gdip.GdipCreateStringFormat((int)options, language, out f));
            _natif = f;
        }

        public StringFormat(StringFormat format) : this(format._drapeaux, 0)
        {
            Alignment = format._align;
            LineAlignment = format._ligne;
            Trimming = format._coupe;
            HotkeyPrefix = format._prefixe;
        }

        internal IntPtr Natif { get { return _natif; } }

        // Learn : GenericDefault et GenericTypographic, nouvelles copies.
        public static StringFormat GenericDefault { get { return new StringFormat(); } }

        public static StringFormat GenericTypographic
        {
            get
            {
                StringFormat f = new StringFormat(StringFormatFlags.FitBlackBox | StringFormatFlags.LineLimit | StringFormatFlags.NoClip);
                f.Trimming = StringTrimming.None;
                return f;
            }
        }

        public StringAlignment Alignment
        {
            get { return _align; }
            set { _align = value; Gdip.GdipSetStringFormatAlign(_natif, (int)value); }
        }

        public StringAlignment LineAlignment
        {
            get { return _ligne; }
            set { _ligne = value; Gdip.GdipSetStringFormatLineAlign(_natif, (int)value); }
        }

        public StringTrimming Trimming
        {
            get { return _coupe; }
            set { _coupe = value; Gdip.GdipSetStringFormatTrimming(_natif, (int)value); }
        }

        public StringFormatFlags FormatFlags
        {
            get { return _drapeaux; }
            set { _drapeaux = value; Gdip.GdipSetStringFormatFlags(_natif, (int)value); }
        }

        public HotkeyPrefix HotkeyPrefix
        {
            get { return _prefixe; }
            set { _prefixe = value; Gdip.GdipSetStringFormatHotkeyPrefix(_natif, (int)value); }
        }

        public object Clone() { return new StringFormat(this); }

        public void Dispose()
        {
            if (_natif != IntPtr.Zero) { Gdip.GdipDeleteStringFormat(_natif); _natif = IntPtr.Zero; }
            GC.SuppressFinalize(this);
        }

        ~StringFormat() { if (_natif != IntPtr.Zero) Gdip.GdipDeleteStringFormat(_natif); }
    }

    // ── Images ──

    public abstract class Image : MarshalByRefObject, ICloneable, IDisposable
    {
        internal IntPtr _natif;
        private object _tag;

        internal IntPtr Natif
        {
            get
            {
                if (_natif == IntPtr.Zero) throw new ArgumentException("Parameter is not valid.");
                return _natif;
            }
        }

        internal static Image Envelopper(IntPtr natif)
        {
            Bitmap b = new Bitmap();
            b._natif = natif;
            return b;
        }

        public static Image FromFile(string filename)
        {
            if (filename == null) throw new ArgumentNullException("filename");
            if (!File.Exists(filename)) throw new FileNotFoundException(filename);
            Gdip.Demarrer();
            IntPtr img;
            Gdip.Verifier(Gdip.GdipLoadImageFromFile(Path.GetFullPath(filename), out img));
            return Envelopper(img);
        }

        public static Image FromFile(string filename, bool useEmbeddedColorManagement) { return FromFile(filename); }

        // Learn : l'image lue depuis un flux (PNG, JPEG, BMP, GIF, ICO…).
        public static Image FromStream(Stream stream) { return Bitmap.DepuisFlux(stream); }
        public static Image FromStream(Stream stream, bool useEmbeddedColorManagement) { return FromStream(stream); }
        public static Image FromStream(Stream stream, bool useEmbeddedColorManagement, bool validateImageData) { return FromStream(stream); }

        public static Bitmap FromHbitmap(IntPtr hbitmap)
        {
            Gdip.Demarrer();
            IntPtr b;
            Gdip.Verifier(Gdip.GdipCreateBitmapFromHBITMAP(hbitmap, IntPtr.Zero, out b));
            Bitmap r = new Bitmap();
            r._natif = b;
            return r;
        }

        public int Width { get { int w; Gdip.Verifier(Gdip.GdipGetImageWidth(Natif, out w)); return w; } }
        public int Height { get { int h; Gdip.Verifier(Gdip.GdipGetImageHeight(Natif, out h)); return h; } }
        public Size Size { get { return new Size(Width, Height); } }
        public SizeF PhysicalDimension { get { return new SizeF(Width, Height); } }

        public float HorizontalResolution { get { float r; Gdip.GdipGetImageHorizontalResolution(Natif, out r); return r; } }
        public float VerticalResolution { get { float r; Gdip.GdipGetImageVerticalResolution(Natif, out r); return r; } }

        public PixelFormat PixelFormat { get { int f; Gdip.GdipGetImagePixelFormat(Natif, out f); return (PixelFormat)f; } }

        public int Flags { get { int f; Gdip.GdipGetImageFlags(Natif, out f); return f; } }

        public object Tag { get { return _tag; } set { _tag = value; } }

        public ImageFormat RawFormat
        {
            get
            {
                IntPtr g = Marshal.AllocHGlobal(16);
                try
                {
                    Gdip.GdipGetImageRawFormat(Natif, g);
                    byte[] b = new byte[16];
                    Marshal.Copy(g, b, 0, 16);
                    return new ImageFormat(new Guid(b));
                }
                finally { Marshal.FreeHGlobal(g); }
            }
        }

        // Learn « PropertyItems » : les métadonnées EXIF ; aucune ici.
        public int[] PropertyIdList { get { return new int[0]; } }
        public PropertyItem[] PropertyItems { get { return new PropertyItem[0]; } }
        public PropertyItem GetPropertyItem(int propid) { throw new ArgumentException("Property cannot be found."); }
        public void RemovePropertyItem(int propid) { throw new ArgumentException("Property cannot be found."); }
        public void SetPropertyItem(PropertyItem propitem) { }

        public RectangleF GetBounds(ref GraphicsUnit pageUnit)
        {
            pageUnit = GraphicsUnit.Pixel;
            return new RectangleF(0, 0, Width, Height);
        }

        public void RotateFlip(RotateFlipType rotateFlipType) { Gdip.Verifier(Gdip.GdipImageRotateFlip(Natif, (int)rotateFlipType)); }

        public delegate bool GetThumbnailImageAbort();

        public Image GetThumbnailImage(int thumbWidth, int thumbHeight, GetThumbnailImageAbort callback, IntPtr callbackData)
        {
            IntPtr t;
            Gdip.Verifier(Gdip.GdipGetImageThumbnail(Natif, thumbWidth, thumbHeight, out t, IntPtr.Zero, IntPtr.Zero));
            return Envelopper(t);
        }

        public void Save(string filename) { Save(filename, ImageFormat.Png); }

        public void Save(string filename, ImageFormat format)
        {
            if (filename == null) throw new ArgumentNullException("filename");
            IntPtr codec = ImageFormat.Codec(format);
            try { Gdip.Verifier(Gdip.GdipSaveImageToFile(Natif, Path.GetFullPath(filename), codec, IntPtr.Zero)); }
            finally { Marshal.FreeHGlobal(codec); }
        }

        // Learn « Save(Stream, ImageFormat) » : écrit l'image codée dans le
        // flux (ici par un fichier temporaire, notre gdiplus codant vers un
        // fichier).
        public void Save(Stream stream, ImageFormat format)
        {
            if (stream == null) throw new ArgumentNullException("stream");
            string tmp = Path.GetTempFileName();
            try
            {
                Save(tmp, format);
                byte[] b = File.ReadAllBytes(tmp);
                stream.Write(b, 0, b.Length);
            }
            finally { try { File.Delete(tmp); } catch (IOException) { } }
        }

        public object Clone()
        {
            IntPtr c;
            Gdip.Verifier(Gdip.GdipCloneImage(Natif, out c));
            return Envelopper(c);
        }

        public void Dispose() { Dispose(true); GC.SuppressFinalize(this); }

        protected virtual void Dispose(bool disposing)
        {
            if (_natif != IntPtr.Zero) { Gdip.GdipDisposeImage(_natif); _natif = IntPtr.Zero; }
        }

        ~Image() { Dispose(false); }
    }

    public sealed class Bitmap : Image
    {
        internal Bitmap() { Gdip.Demarrer(); }

        public Bitmap(int width, int height) : this(width, height, PixelFormat.Format32bppArgb) { }

        public Bitmap(int width, int height, PixelFormat format) : this()
        {
            if (width <= 0 || height <= 0) throw new ArgumentException("Parameter is not valid.");
            IntPtr b;
            Gdip.Verifier(Gdip.GdipCreateBitmapFromScan0(width, height, 0, (int)format, IntPtr.Zero, out b));
            _natif = b;
        }

        public Bitmap(int width, int height, Graphics g) : this(width, height) { }

        public Bitmap(Image original) : this(original, original.Width, original.Height) { }
        public Bitmap(Image original, Size newSize) : this(original, newSize.Width, newSize.Height) { }

        // Learn : copie de l'image, mise à l'échelle.
        public Bitmap(Image original, int width, int height) : this(width, height)
        {
            if (original == null) throw new ArgumentNullException("original");
            using (Graphics g = Graphics.FromImage(this))
            {
                g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                g.DrawImage(original, 0, 0, width, height);
            }
        }

        public Bitmap(string filename) : this()
        {
            Image i = FromFile(filename);
            _natif = i._natif;
            i._natif = IntPtr.Zero;
        }

        public Bitmap(Stream stream) : this()
        {
            Image i = DepuisFlux(stream);
            _natif = i._natif;
            i._natif = IntPtr.Zero;
        }

        public Bitmap(Stream stream, bool useIcm) : this(stream) { }

        // Learn « Bitmap(Type, String) » : ressource incorporée de l'assembly
        // du type.
        public Bitmap(Type type, string resource) : this(type.Assembly.GetManifestResourceStream(type, resource)) { }

        // Flux lu entièrement puis décodé par notre gdiplus depuis un
        // fichier temporaire.
        internal static Image DepuisFlux(Stream stream)
        {
            if (stream == null) throw new ArgumentException("Value cannot be null.");
            MemoryStream m = new MemoryStream();
            byte[] tampon = new byte[65536];
            int n;
            while ((n = stream.Read(tampon, 0, tampon.Length)) > 0) m.Write(tampon, 0, n);
            string tmp = Path.GetTempFileName();
            try
            {
                File.WriteAllBytes(tmp, m.ToArray());
                Gdip.Demarrer();
                IntPtr img;
                int st = Gdip.GdipLoadImageFromFile(tmp, out img);
                if (st != 0) throw new ArgumentException("Parameter is not valid.");
                Bitmap b = new Bitmap();
                b._natif = img;
                return b;
            }
            finally { try { File.Delete(tmp); } catch (IOException) { } }
        }

        public static Bitmap FromHicon(IntPtr hicon)
        {
            Gdip.Demarrer();
            IntPtr b;
            Gdip.Verifier(Gdip.GdipCreateBitmapFromHICON(hicon, out b));
            Bitmap r = new Bitmap();
            r._natif = b;
            return r;
        }

        public Color GetPixel(int x, int y)
        {
            if (x < 0 || x >= Width) throw new ArgumentOutOfRangeException("x");
            if (y < 0 || y >= Height) throw new ArgumentOutOfRangeException("y");
            int argb;
            Gdip.Verifier(Gdip.GdipBitmapGetPixel(Natif, x, y, out argb));
            return Color.FromArgb(argb);
        }

        public void SetPixel(int x, int y, Color color)
        {
            if (x < 0 || x >= Width) throw new ArgumentOutOfRangeException("x");
            if (y < 0 || y >= Height) throw new ArgumentOutOfRangeException("y");
            Gdip.Verifier(Gdip.GdipBitmapSetPixel(Natif, x, y, color.ToArgb()));
        }

        public void SetResolution(float xDpi, float yDpi) { Gdip.Verifier(Gdip.GdipBitmapSetResolution(Natif, xDpi, yDpi)); }

        public IntPtr GetHicon()
        {
            IntPtr h;
            Gdip.Verifier(Gdip.GdipCreateHICONFromBitmap(Natif, out h));
            return h;
        }

        public IntPtr GetHbitmap() { return GetHbitmap(Color.LightGray); }

        public IntPtr GetHbitmap(Color background)
        {
            IntPtr h;
            Gdip.Verifier(Gdip.GdipCreateHBITMAPFromBitmap(Natif, out h, background.ToArgb()));
            return h;
        }

        // Learn : rend transparente la couleur du pixel en bas à gauche, ou
        // celle donnée.
        public void MakeTransparent() { MakeTransparent(GetPixel(0, Height - 1)); }

        public void MakeTransparent(Color transparentColor)
        {
            int cible = transparentColor.ToArgb() | unchecked((int)0xFF000000);
            for (int y = 0; y < Height; y++)
                for (int x = 0; x < Width; x++)
                {
                    int argb;
                    Gdip.GdipBitmapGetPixel(Natif, x, y, out argb);
                    if ((argb | unchecked((int)0xFF000000)) == cible && ((uint)argb >> 24) != 0)
                        Gdip.GdipBitmapSetPixel(Natif, x, y, 0);
                }
        }

        // BitmapData (Learn) : Width, Height, Stride, PixelFormat, Scan0,
        // Reserved ; 32 octets en 64 bits.
        public BitmapData LockBits(Rectangle rect, ImageLockMode flags, PixelFormat format)
        {
            BitmapData d = new BitmapData();
            return LockBits(rect, flags, format, d);
        }

        public BitmapData LockBits(Rectangle rect, ImageLockMode flags, PixelFormat format, BitmapData bitmapData)
        {
            IntPtr r = Marshal.AllocHGlobal(16);
            IntPtr bd = Marshal.AllocHGlobal(32);
            try
            {
                Marshal.WriteInt32(r, 0, rect.X); Marshal.WriteInt32(r, 4, rect.Y);
                Marshal.WriteInt32(r, 8, rect.Width); Marshal.WriteInt32(r, 12, rect.Height);
                for (int i = 0; i < 32; i += 4) Marshal.WriteInt32(bd, i, 0);
                Gdip.Verifier(Gdip.GdipBitmapLockBits(Natif, r, (int)flags, (int)format, bd));
                bitmapData.Width = Marshal.ReadInt32(bd, 0);
                bitmapData.Height = Marshal.ReadInt32(bd, 4);
                bitmapData.Stride = Marshal.ReadInt32(bd, 8);
                bitmapData.PixelFormat = (PixelFormat)Marshal.ReadInt32(bd, 12);
                bitmapData.Scan0 = Marshal.ReadIntPtr(bd, 16);
                bitmapData.Reserved = Marshal.ReadInt32(bd, 24);
                bitmapData._natif = bd;
                bd = IntPtr.Zero;
                return bitmapData;
            }
            finally
            {
                Marshal.FreeHGlobal(r);
                if (bd != IntPtr.Zero) Marshal.FreeHGlobal(bd);
            }
        }

        public void UnlockBits(BitmapData bitmapdata)
        {
            if (bitmapdata == null || bitmapdata._natif == IntPtr.Zero) throw new ArgumentException("Parameter is not valid.");
            int st = Gdip.GdipBitmapUnlockBits(Natif, bitmapdata._natif);
            Marshal.FreeHGlobal(bitmapdata._natif);
            bitmapdata._natif = IntPtr.Zero;
            Gdip.Verifier(st);
        }

        public Bitmap Clone(Rectangle rect, PixelFormat format)
        {
            Bitmap b = new Bitmap(rect.Width, rect.Height, format);
            using (Graphics g = Graphics.FromImage(b))
                g.DrawImage(this, new Rectangle(0, 0, rect.Width, rect.Height), rect, GraphicsUnit.Pixel);
            return b;
        }
    }

    // ── Graphics ──

    public sealed class Graphics : MarshalByRefObject, IDeviceContext, IDisposable
    {
        private IntPtr _natif;
        private IntPtr _hdc;
        private readonly IntPtr _hdcSource;
        private readonly IntPtr _fenetreDc;

        private Graphics(IntPtr natif, IntPtr hdcSource, IntPtr fenetreDc)
        {
            _natif = natif;
            _hdcSource = hdcSource;
            _fenetreDc = fenetreDc;
        }

        internal IntPtr Natif
        {
            get
            {
                if (_natif == IntPtr.Zero) throw new ArgumentException("Parameter is not valid.");
                return _natif;
            }
        }

        // HDC d'origine (dessin GDI direct pour TextRenderer et les contrôles).
        internal IntPtr HdcSource { get { return _hdcSource; } }

        [DllImport("user32.dll")] private static extern IntPtr GetDC(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr hwnd, IntPtr hdc);

        public static Graphics FromHdc(IntPtr hdc)
        {
            if (hdc == IntPtr.Zero) throw new ArgumentNullException("hdc");
            Gdip.Demarrer();
            IntPtr g;
            Gdip.Verifier(Gdip.GdipCreateFromHDC(hdc, out g));
            return new Graphics(g, hdc, IntPtr.Zero);
        }

        public static Graphics FromHdcInternal(IntPtr hdc) { return FromHdc(hdc); }

        // Learn : un Graphics sur la zone cliente de la fenêtre (ou de
        // l'écran pour IntPtr.Zero).
        public static Graphics FromHwnd(IntPtr hwnd)
        {
            Gdip.Demarrer();
            IntPtr hdc = GetDC(hwnd);
            IntPtr g;
            Gdip.Verifier(Gdip.GdipCreateFromHDC(hdc, out g));
            Graphics r = new Graphics(g, hdc, hwnd == IntPtr.Zero ? new IntPtr(-1) : hwnd);
            return r;
        }

        public static Graphics FromHwndInternal(IntPtr hwnd) { return FromHwnd(hwnd); }

        public static Graphics FromImage(Image image)
        {
            if (image == null) throw new ArgumentNullException("image");
            IntPtr g;
            Gdip.Verifier(Gdip.GdipGetImageGraphicsContext(image.Natif, out g));
            return new Graphics(g, IntPtr.Zero, IntPtr.Zero);
        }

        public IntPtr GetHdc()
        {
            IntPtr hdc;
            Gdip.Verifier(Gdip.GdipGetDC(Natif, out hdc));
            _hdc = hdc;
            return hdc;
        }

        public void ReleaseHdc(IntPtr hdc) { Gdip.GdipReleaseDC(Natif, hdc); _hdc = IntPtr.Zero; }
        public void ReleaseHdc() { if (_hdc != IntPtr.Zero) ReleaseHdc(_hdc); }

        public GraphicsUnit PageUnit
        {
            get { int u; Gdip.Verifier(Gdip.GdipGetPageUnit(Natif, out u)); return (GraphicsUnit)u; }
            set { Gdip.Verifier(Gdip.GdipSetPageUnit(Natif, (int)value)); }
        }

        // Learn « CopyFromScreen » : copie de l'écran (BitBlt depuis le DC
        // de l'écran de notre user32/gdi32).
        public void CopyFromScreen(Point upperLeftSource, Point upperLeftDestination, Size blockRegionSize)
        {
            CopyFromScreen(upperLeftSource.X, upperLeftSource.Y, upperLeftDestination.X, upperLeftDestination.Y, blockRegionSize, CopyPixelOperation.SourceCopy);
        }

        public void CopyFromScreen(Point upperLeftSource, Point upperLeftDestination, Size blockRegionSize, CopyPixelOperation copyPixelOperation)
        {
            CopyFromScreen(upperLeftSource.X, upperLeftSource.Y, upperLeftDestination.X, upperLeftDestination.Y, blockRegionSize, copyPixelOperation);
        }

        public void CopyFromScreen(int sourceX, int sourceY, int destinationX, int destinationY, Size blockRegionSize)
        {
            CopyFromScreen(sourceX, sourceY, destinationX, destinationY, blockRegionSize, CopyPixelOperation.SourceCopy);
        }

        public void CopyFromScreen(int sourceX, int sourceY, int destinationX, int destinationY, Size blockRegionSize, CopyPixelOperation copyPixelOperation)
        {
            IntPtr ecran = EcranDc.GetDC(IntPtr.Zero);
            IntPtr hdc = GetHdc();
            try { EcranDc.BitBlt(hdc, destinationX, destinationY, blockRegionSize.Width, blockRegionSize.Height, ecran, sourceX, sourceY, (int)copyPixelOperation); }
            finally { ReleaseHdc(hdc); EcranDc.ReleaseDC(IntPtr.Zero, ecran); }
        }

        private static class EcranDc
        {
            [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr hwnd);
            [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr hwnd, IntPtr hdc);
            [DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr dst, int x, int y, int w, int h, IntPtr src, int sx, int sy, int rop);
        }
        public void ReleaseHdcInternal(IntPtr hdc) { ReleaseHdc(hdc); }

        public void Dispose()
        {
            if (_natif != IntPtr.Zero)
            {
                if (_hdc != IntPtr.Zero) ReleaseHdc();
                Gdip.GdipDeleteGraphics(_natif);
                _natif = IntPtr.Zero;
                if (_fenetreDc != IntPtr.Zero)
                    ReleaseDC(_fenetreDc == new IntPtr(-1) ? IntPtr.Zero : _fenetreDc, _hdcSource);
            }
            GC.SuppressFinalize(this);
        }

        ~Graphics() { if (_natif != IntPtr.Zero) Gdip.GdipDeleteGraphics(_natif); }

        public void Flush() { Gdip.GdipFlush(Natif, 0); }

        // ── Réglages ──

        public SmoothingMode SmoothingMode
        {
            get { int m; Gdip.GdipGetSmoothingMode(Natif, out m); return (SmoothingMode)m; }
            set { Gdip.GdipSetSmoothingMode(Natif, (int)value); }
        }

        public InterpolationMode InterpolationMode
        {
            get { int m; Gdip.GdipGetInterpolationMode(Natif, out m); return (InterpolationMode)m; }
            set { Gdip.GdipSetInterpolationMode(Natif, (int)value); }
        }

        public TextRenderingHint TextRenderingHint
        {
            get { int m; Gdip.GdipGetTextRenderingHint(Natif, out m); return (TextRenderingHint)m; }
            set { Gdip.GdipSetTextRenderingHint(Natif, (int)value); }
        }

        public CompositingQuality CompositingQuality
        {
            get { int m; Gdip.GdipGetCompositingQuality(Natif, out m); return (CompositingQuality)m; }
            set { Gdip.GdipSetCompositingQuality(Natif, (int)value); }
        }

        private CompositingMode _composition;
        public CompositingMode CompositingMode
        {
            get { return _composition; }
            set { _composition = value; Gdip.GdipSetCompositingMode(Natif, (int)value); }
        }

        public PixelOffsetMode PixelOffsetMode
        {
            get { int m; Gdip.GdipGetPixelOffsetMode(Natif, out m); return (PixelOffsetMode)m; }
            set { Gdip.GdipSetPixelOffsetMode(Natif, (int)value); }
        }

        public float DpiX { get { float d; Gdip.GdipGetDpiX(Natif, out d); return d > 0 ? d : 96f; } }
        public float DpiY { get { float d; Gdip.GdipGetDpiY(Natif, out d); return d > 0 ? d : 96f; } }

        public void TranslateTransform(float dx, float dy) { Gdip.GdipTranslateWorldTransform(Natif, dx, dy, 0); }
        public void ScaleTransform(float sx, float sy) { Gdip.GdipScaleWorldTransform(Natif, sx, sy, 0); }
        public void RotateTransform(float angle) { Gdip.GdipRotateWorldTransform(Natif, angle, 0); }
        public void ResetTransform() { Gdip.GdipResetWorldTransform(Natif); }

        public GraphicsState Save() { int s; Gdip.GdipSaveGraphics(Natif, out s); return new GraphicsState(s); }
        public void Restore(GraphicsState gstate) { Gdip.GdipRestoreGraphics(Natif, gstate._etat); }

        // ── Découpe ──

        public void SetClip(Rectangle rect) { SetClip((RectangleF)rect, CombineMode.Replace); }
        public void SetClip(RectangleF rect) { SetClip(rect, CombineMode.Replace); }
        public void SetClip(RectangleF rect, CombineMode mode) { Gdip.GdipSetClipRect(Natif, rect.X, rect.Y, rect.Width, rect.Height, (int)mode); }
        public void SetClip(GraphicsPath path) { Gdip.GdipSetClipPath(Natif, path.Natif, 0); }
        public void SetClip(Region region, CombineMode mode) { Gdip.GdipSetClipRegion(Natif, region.Natif, (int)mode); }
        public void IntersectClip(Rectangle rect) { SetClip((RectangleF)rect, CombineMode.Intersect); }
        public void IntersectClip(RectangleF rect) { SetClip(rect, CombineMode.Intersect); }
        public void ExcludeClip(Rectangle rect) { SetClip((RectangleF)rect, CombineMode.Exclude); }
        public void ResetClip() { Gdip.GdipResetClip(Natif); }

        public Region Clip
        {
            get { return new Region(ClipBounds); }
            set { SetClip(value, CombineMode.Replace); }
        }

        public RectangleF ClipBounds
        {
            get
            {
                IntPtr r = Marshal.AllocHGlobal(16);
                try { Gdip.GdipGetClipBounds(Natif, r); return Gdip.LireRect(r); }
                finally { Marshal.FreeHGlobal(r); }
            }
        }

        public RectangleF VisibleClipBounds
        {
            get
            {
                IntPtr r = Marshal.AllocHGlobal(16);
                try { Gdip.GdipGetVisibleClipBounds(Natif, r); return Gdip.LireRect(r); }
                finally { Marshal.FreeHGlobal(r); }
            }
        }

        // ── Dessin ──

        public void Clear(Color color) { Gdip.Verifier(Gdip.GdipGraphicsClear(Natif, color.ToArgb())); }

        public void DrawLine(Pen pen, int x1, int y1, int x2, int y2) { DrawLine(pen, (float)x1, y1, x2, y2); }
        public void DrawLine(Pen pen, Point pt1, Point pt2) { DrawLine(pen, pt1.X, pt1.Y, pt2.X, pt2.Y); }
        public void DrawLine(Pen pen, PointF pt1, PointF pt2) { DrawLine(pen, pt1.X, pt1.Y, pt2.X, pt2.Y); }

        public void DrawLine(Pen pen, float x1, float y1, float x2, float y2)
        {
            if (pen == null) throw new ArgumentNullException("pen");
            Gdip.Verifier(Gdip.GdipDrawLine(Natif, pen.Natif, x1, y1, x2, y2));
        }

        public void DrawLines(Pen pen, Point[] points) { Lignes(pen, Gdip.Points(points), points.Length); }
        public void DrawLines(Pen pen, PointF[] points) { Lignes(pen, Gdip.Points(points), points.Length); }

        private void Lignes(Pen pen, IntPtr p, int n)
        {
            try { Gdip.Verifier(Gdip.GdipDrawLines(Natif, pen.Natif, p, n)); }
            finally { Marshal.FreeHGlobal(p); }
        }

        public void DrawRectangle(Pen pen, Rectangle rect) { DrawRectangle(pen, (float)rect.X, rect.Y, rect.Width, rect.Height); }
        public void DrawRectangle(Pen pen, int x, int y, int width, int height) { DrawRectangle(pen, (float)x, y, width, height); }

        public void DrawRectangle(Pen pen, float x, float y, float width, float height)
        {
            if (pen == null) throw new ArgumentNullException("pen");
            Gdip.Verifier(Gdip.GdipDrawRectangle(Natif, pen.Natif, x, y, width, height));
        }

        public void FillRectangle(Brush brush, Rectangle rect) { FillRectangle(brush, (float)rect.X, rect.Y, rect.Width, rect.Height); }
        public void FillRectangle(Brush brush, RectangleF rect) { FillRectangle(brush, rect.X, rect.Y, rect.Width, rect.Height); }
        public void FillRectangle(Brush brush, int x, int y, int width, int height) { FillRectangle(brush, (float)x, y, width, height); }

        public void FillRectangle(Brush brush, float x, float y, float width, float height)
        {
            if (brush == null) throw new ArgumentNullException("brush");
            Gdip.Verifier(Gdip.GdipFillRectangle(Natif, brush.Natif, x, y, width, height));
        }

        public void DrawEllipse(Pen pen, Rectangle rect) { DrawEllipse(pen, (float)rect.X, rect.Y, rect.Width, rect.Height); }
        public void DrawEllipse(Pen pen, RectangleF rect) { DrawEllipse(pen, rect.X, rect.Y, rect.Width, rect.Height); }
        public void DrawEllipse(Pen pen, int x, int y, int width, int height) { DrawEllipse(pen, (float)x, y, width, height); }
        public void DrawEllipse(Pen pen, float x, float y, float width, float height) { Gdip.Verifier(Gdip.GdipDrawEllipse(Natif, pen.Natif, x, y, width, height)); }
        public void FillEllipse(Brush brush, Rectangle rect) { FillEllipse(brush, (float)rect.X, rect.Y, rect.Width, rect.Height); }
        public void FillEllipse(Brush brush, RectangleF rect) { FillEllipse(brush, rect.X, rect.Y, rect.Width, rect.Height); }
        public void FillEllipse(Brush brush, int x, int y, int width, int height) { FillEllipse(brush, (float)x, y, width, height); }
        public void FillEllipse(Brush brush, float x, float y, float width, float height) { Gdip.Verifier(Gdip.GdipFillEllipse(Natif, brush.Natif, x, y, width, height)); }

        public void DrawArc(Pen pen, Rectangle rect, float startAngle, float sweepAngle)
        {
            Gdip.Verifier(Gdip.GdipDrawArc(Natif, pen.Natif, rect.X, rect.Y, rect.Width, rect.Height, startAngle, sweepAngle));
        }

        public void DrawArc(Pen pen, float x, float y, float width, float height, float startAngle, float sweepAngle)
        {
            Gdip.Verifier(Gdip.GdipDrawArc(Natif, pen.Natif, x, y, width, height, startAngle, sweepAngle));
        }

        public void DrawPie(Pen pen, Rectangle rect, float startAngle, float sweepAngle)
        {
            Gdip.Verifier(Gdip.GdipDrawPie(Natif, pen.Natif, rect.X, rect.Y, rect.Width, rect.Height, startAngle, sweepAngle));
        }

        public void FillPie(Brush brush, Rectangle rect, float startAngle, float sweepAngle)
        {
            Gdip.Verifier(Gdip.GdipFillPie(Natif, brush.Natif, rect.X, rect.Y, rect.Width, rect.Height, startAngle, sweepAngle));
        }

        public void DrawPolygon(Pen pen, Point[] points) { Polygone(pen, Gdip.Points(points), points.Length); }
        public void DrawPolygon(Pen pen, PointF[] points) { Polygone(pen, Gdip.Points(points), points.Length); }

        private void Polygone(Pen pen, IntPtr p, int n)
        {
            try { Gdip.Verifier(Gdip.GdipDrawPolygon(Natif, pen.Natif, p, n)); }
            finally { Marshal.FreeHGlobal(p); }
        }

        public void FillPolygon(Brush brush, Point[] points) { Remplir(brush, Gdip.Points(points), points.Length, FillMode.Alternate); }
        public void FillPolygon(Brush brush, PointF[] points) { Remplir(brush, Gdip.Points(points), points.Length, FillMode.Alternate); }
        public void FillPolygon(Brush brush, Point[] points, FillMode fillMode) { Remplir(brush, Gdip.Points(points), points.Length, fillMode); }

        private void Remplir(Brush brush, IntPtr p, int n, FillMode mode)
        {
            try { Gdip.Verifier(Gdip.GdipFillPolygon(Natif, brush.Natif, p, n, (int)mode)); }
            finally { Marshal.FreeHGlobal(p); }
        }

        public void DrawBezier(Pen pen, PointF pt1, PointF pt2, PointF pt3, PointF pt4)
        {
            Gdip.Verifier(Gdip.GdipDrawBezier(Natif, pen.Natif, pt1.X, pt1.Y, pt2.X, pt2.Y, pt3.X, pt3.Y, pt4.X, pt4.Y));
        }

        public void DrawPath(Pen pen, GraphicsPath path) { Gdip.Verifier(Gdip.GdipDrawPath(Natif, pen.Natif, path.Natif)); }
        public void FillPath(Brush brush, GraphicsPath path) { Gdip.Verifier(Gdip.GdipFillPath(Natif, brush.Natif, path.Natif)); }
        public void FillRegion(Brush brush, Region region) { Gdip.Verifier(Gdip.GdipFillRegion(Natif, brush.Natif, region.Natif)); }

        // ── Images ──

        public void DrawImage(Image image, Point point) { DrawImage(image, (float)point.X, point.Y); }
        public void DrawImage(Image image, PointF point) { DrawImage(image, point.X, point.Y); }
        public void DrawImage(Image image, int x, int y) { DrawImage(image, (float)x, y); }

        public void DrawImage(Image image, float x, float y)
        {
            if (image == null) throw new ArgumentNullException("image");
            Gdip.Verifier(Gdip.GdipDrawImage(Natif, image.Natif, x, y));
        }

        public void DrawImage(Image image, Rectangle rect) { DrawImage(image, (float)rect.X, rect.Y, rect.Width, rect.Height); }
        public void DrawImage(Image image, RectangleF rect) { DrawImage(image, rect.X, rect.Y, rect.Width, rect.Height); }
        public void DrawImage(Image image, int x, int y, int width, int height) { DrawImage(image, (float)x, y, width, height); }

        public void DrawImage(Image image, float x, float y, float width, float height)
        {
            if (image == null) throw new ArgumentNullException("image");
            Gdip.Verifier(Gdip.GdipDrawImageRect(Natif, image.Natif, x, y, width, height));
        }

        public void DrawImageUnscaled(Image image, Point point) { DrawImage(image, point.X, point.Y, image.Width, image.Height); }
        public void DrawImageUnscaled(Image image, int x, int y) { DrawImage(image, x, y, image.Width, image.Height); }
        public void DrawImageUnscaled(Image image, Rectangle rect) { DrawImage(image, rect.X, rect.Y, image.Width, image.Height); }
        public void DrawImageUnscaledAndClipped(Image image, Rectangle rect)
        {
            DrawImage(image, rect, new Rectangle(0, 0, Math.Min(rect.Width, image.Width), Math.Min(rect.Height, image.Height)), GraphicsUnit.Pixel);
        }

        public void DrawImage(Image image, Rectangle destRect, Rectangle srcRect, GraphicsUnit srcUnit)
        {
            DrawImage(image, destRect, srcRect.X, srcRect.Y, srcRect.Width, srcRect.Height, srcUnit, null);
        }

        public void DrawImage(Image image, RectangleF destRect, RectangleF srcRect, GraphicsUnit srcUnit)
        {
            if (image == null) throw new ArgumentNullException("image");
            Gdip.Verifier(Gdip.GdipDrawImageRectRect(Natif, image.Natif, destRect.X, destRect.Y, destRect.Width, destRect.Height,
                srcRect.X, srcRect.Y, srcRect.Width, srcRect.Height, (int)srcUnit, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero));
        }

        public void DrawImage(Image image, Rectangle destRect, int srcX, int srcY, int srcWidth, int srcHeight, GraphicsUnit srcUnit)
        {
            DrawImage(image, destRect, srcX, srcY, srcWidth, srcHeight, srcUnit, null);
        }

        public void DrawImage(Image image, Rectangle destRect, int srcX, int srcY, int srcWidth, int srcHeight, GraphicsUnit srcUnit,
            ImageAttributes imageAttr)
        {
            if (image == null) throw new ArgumentNullException("image");
            Gdip.Verifier(Gdip.GdipDrawImageRectRect(Natif, image.Natif, destRect.X, destRect.Y, destRect.Width, destRect.Height,
                srcX, srcY, srcWidth, srcHeight, (int)srcUnit, imageAttr != null ? imageAttr.Natif : IntPtr.Zero, IntPtr.Zero, IntPtr.Zero));
        }

        public void DrawIcon(Icon icon, int x, int y)
        {
            if (icon == null) throw new ArgumentNullException("icon");
            using (Bitmap b = icon.ToBitmap()) DrawImage(b, x, y, b.Width, b.Height);
        }

        public void DrawIcon(Icon icon, Rectangle targetRect)
        {
            if (icon == null) throw new ArgumentNullException("icon");
            using (Bitmap b = icon.ToBitmap()) DrawImage(b, targetRect);
        }

        public void DrawIconUnstretched(Icon icon, Rectangle targetRect) { DrawIcon(icon, targetRect.X, targetRect.Y); }

        // ── Texte ──

        public void DrawString(string s, Font font, Brush brush, float x, float y) { DrawString(s, font, brush, new RectangleF(x, y, 0, 0), null); }
        public void DrawString(string s, Font font, Brush brush, PointF point) { DrawString(s, font, brush, new RectangleF(point.X, point.Y, 0, 0), null); }
        public void DrawString(string s, Font font, Brush brush, float x, float y, StringFormat format) { DrawString(s, font, brush, new RectangleF(x, y, 0, 0), format); }
        public void DrawString(string s, Font font, Brush brush, PointF point, StringFormat format) { DrawString(s, font, brush, new RectangleF(point.X, point.Y, 0, 0), format); }
        public void DrawString(string s, Font font, Brush brush, RectangleF layoutRectangle) { DrawString(s, font, brush, layoutRectangle, null); }

        public void DrawString(string s, Font font, Brush brush, RectangleF layoutRectangle, StringFormat format)
        {
            if (brush == null) throw new ArgumentNullException("brush");
            if (font == null) throw new ArgumentNullException("font");
            if (string.IsNullOrEmpty(s)) return;
            IntPtr r = Gdip.Rect(layoutRectangle);
            try
            {
                Gdip.Verifier(Gdip.GdipDrawString(Natif, s, s.Length, font.Gdip, r, format != null ? format.Natif : IntPtr.Zero, brush.Natif));
            }
            finally { Marshal.FreeHGlobal(r); }
        }

        public SizeF MeasureString(string text, Font font) { return MeasureString(text, font, new SizeF(0, 0), null); }
        public SizeF MeasureString(string text, Font font, int width) { return MeasureString(text, font, new SizeF(width, 0), null); }
        public SizeF MeasureString(string text, Font font, SizeF layoutArea) { return MeasureString(text, font, layoutArea, null); }
        public SizeF MeasureString(string text, Font font, int width, StringFormat format) { return MeasureString(text, font, new SizeF(width, 0), format); }
        public SizeF MeasureString(string text, Font font, PointF origin, StringFormat stringFormat) { return MeasureString(text, font, new SizeF(0, 0), stringFormat); }

        public SizeF MeasureString(string text, Font font, SizeF layoutArea, StringFormat stringFormat)
        {
            if (font == null) throw new ArgumentNullException("font");
            if (string.IsNullOrEmpty(text)) return SizeF.Empty;
            IntPtr r = Gdip.Rect(new RectangleF(0, 0, layoutArea.Width, layoutArea.Height));
            IntPtr b = Marshal.AllocHGlobal(16);
            try
            {
                int cp, lignes;
                Gdip.Verifier(Gdip.GdipMeasureString(Natif, text, text.Length, font.Gdip, r,
                    stringFormat != null ? stringFormat.Natif : IntPtr.Zero, b, out cp, out lignes));
                RectangleF res = Gdip.LireRect(b);
                return res.Size;
            }
            finally { Marshal.FreeHGlobal(r); Marshal.FreeHGlobal(b); }
        }
    }

    public sealed class GraphicsState : MarshalByRefObject
    {
        internal readonly int _etat;
        internal GraphicsState(int etat) { _etat = etat; }
    }

    // ── Régions ──

    public sealed class Region : MarshalByRefObject, IDisposable
    {
        private IntPtr _natif;

        public Region()
        {
            Gdip.Demarrer();
            Gdip.Verifier(Gdip.GdipCreateRegion(out _natif));
        }

        public Region(Rectangle rect) : this((RectangleF)rect) { }

        public Region(RectangleF rect)
        {
            Gdip.Demarrer();
            IntPtr r = Gdip.Rect(rect);
            try { Gdip.Verifier(Gdip.GdipCreateRegionRect(r, out _natif)); }
            finally { Marshal.FreeHGlobal(r); }
        }

        public Region(GraphicsPath path)
        {
            Gdip.Demarrer();
            Gdip.Verifier(Gdip.GdipCreateRegionPath(path.Natif, out _natif));
        }

        internal IntPtr Natif { get { return _natif; } }

        public IntPtr GetHrgn(Graphics g)
        {
            IntPtr h;
            Gdip.Verifier(Gdip.GdipGetRegionHRgn(_natif, g != null ? g.Natif : IntPtr.Zero, out h));
            return h;
        }

        public void Dispose()
        {
            if (_natif != IntPtr.Zero) { Gdip.GdipDeleteRegion(_natif); _natif = IntPtr.Zero; }
            GC.SuppressFinalize(this);
        }

        ~Region() { if (_natif != IntPtr.Zero) Gdip.GdipDeleteRegion(_natif); }
    }

    // ── Icônes système (Learn « SystemIcons ») ──

    public sealed class SystemIcons
    {
        [DllImport("user32.dll")]
        private static extern IntPtr LoadIconW(IntPtr instance, IntPtr name);

        private static readonly Dictionary<int, Icon> s_icones = new Dictionary<int, Icon>();

        private SystemIcons() { }

        private static Icon De(int id)
        {
            lock (s_icones)
            {
                Icon i;
                if (!s_icones.TryGetValue(id, out i))
                {
                    i = Icon.FromHandle(LoadIconW(IntPtr.Zero, new IntPtr(id)));
                    s_icones[id] = i;
                }
                return i;
            }
        }

        public static Icon Application { get { return De(32512); } }
        public static Icon Hand { get { return De(32513); } }
        public static Icon Error { get { return De(32513); } }
        public static Icon Question { get { return De(32514); } }
        public static Icon Exclamation { get { return De(32515); } }
        public static Icon Warning { get { return De(32515); } }
        public static Icon Asterisk { get { return De(32516); } }
        public static Icon Information { get { return De(32516); } }
        public static Icon WinLogo { get { return De(32517); } }
        public static Icon Shield { get { return De(32518); } }
    }
}

namespace System.Drawing.Drawing2D
{
    public enum SmoothingMode { Invalid = -1, Default = 0, HighSpeed = 1, HighQuality = 2, None = 3, AntiAlias = 4 }

    public enum InterpolationMode
    {
        Invalid = -1, Default = 0, Low = 1, High = 2, Bilinear = 3, Bicubic = 4, NearestNeighbor = 5,
        HighQualityBilinear = 6, HighQualityBicubic = 7
    }

    public enum CompositingQuality { Invalid = -1, Default = 0, HighSpeed = 1, HighQuality = 2, GammaCorrected = 3, AssumeLinear = 4 }
    public enum CompositingMode { SourceOver = 0, SourceCopy = 1 }
    public enum PixelOffsetMode { Invalid = -1, Default = 0, HighSpeed = 1, HighQuality = 2, None = 3, Half = 4 }
    public enum CombineMode { Replace = 0, Intersect = 1, Union = 2, Xor = 3, Exclude = 4, Complement = 5 }
    public enum FillMode { Alternate = 0, Winding = 1 }
    public enum WrapMode { Tile = 0, TileFlipX = 1, TileFlipY = 2, TileFlipXY = 3, Clamp = 4 }
    public enum DashStyle { Solid = 0, Dash = 1, Dot = 2, DashDot = 3, DashDotDot = 4, Custom = 5 }
    public enum LinearGradientMode { Horizontal = 0, Vertical = 1, ForwardDiagonal = 2, BackwardDiagonal = 3 }

    public enum HatchStyle
    {
        Horizontal = 0, Vertical = 1, ForwardDiagonal = 2, BackwardDiagonal = 3, Cross = 4, DiagonalCross = 5,
        Percent05 = 6, Percent10 = 7, Percent20 = 8, Percent25 = 9, Percent30 = 10, Percent40 = 11, Percent50 = 12
    }

    public sealed class ColorBlend
    {
        private Color[] _couleurs;
        private float[] _positions;

        public ColorBlend() : this(1) { }
        public ColorBlend(int count) { _couleurs = new Color[count]; _positions = new float[count]; }

        public Color[] Colors { get { return _couleurs; } set { _couleurs = value; } }
        public float[] Positions { get { return _positions; } set { _positions = value; } }
    }

    public sealed class LinearGradientBrush : Brush
    {
        private Color _c1, _c2;
        private ColorBlend _melange;

        public LinearGradientBrush(Rectangle rect, Color color1, Color color2, LinearGradientMode linearGradientMode)
            : this((RectangleF)rect, color1, color2, linearGradientMode) { }

        public LinearGradientBrush(RectangleF rect, Color color1, Color color2, LinearGradientMode linearGradientMode)
        {
            Gdip.Demarrer();
            _c1 = color1; _c2 = color2;
            IntPtr r = Gdip.Rect(rect);
            try
            {
                IntPtr b;
                Gdip.Verifier(Gdip.GdipCreateLineBrushFromRect(r, color1.ToArgb(), color2.ToArgb(), (int)linearGradientMode, 0, out b));
                _natif = b;
            }
            finally { Marshal.FreeHGlobal(r); }
        }

        // Dégradé d'un point à l'autre (#850) : GdipCreateLineBrush.
        public LinearGradientBrush(Point point1, Point point2, Color color1, Color color2)
            : this(new PointF(point1.X, point1.Y), new PointF(point2.X, point2.Y), color1, color2) { }

        public LinearGradientBrush(PointF point1, PointF point2, Color color1, Color color2)
        {
            Gdip.Demarrer();
            _c1 = color1; _c2 = color2;
            IntPtr p = Marshal.AllocHGlobal(16);
            try
            {
                Gdip.EcrireFloat(p, 0, point1.X); Gdip.EcrireFloat(p, 4, point1.Y);
                Gdip.EcrireFloat(p, 8, point2.X); Gdip.EcrireFloat(p, 12, point2.Y);
                IntPtr b;
                Gdip.Verifier(Gdip.GdipCreateLineBrush(p, new IntPtr(p.ToInt64() + 8), color1.ToArgb(), color2.ToArgb(), 0, out b));
                _natif = b;
            }
            finally { Marshal.FreeHGlobal(p); }
        }

        public LinearGradientBrush(Rectangle rect, Color color1, Color color2, float angle) : this((RectangleF)rect, color1, color2, angle, false) { }
        public LinearGradientBrush(RectangleF rect, Color color1, Color color2, float angle) : this(rect, color1, color2, angle, false) { }
        public LinearGradientBrush(Rectangle rect, Color color1, Color color2, float angle, bool isAngleScaleable)
            : this((RectangleF)rect, color1, color2, angle, isAngleScaleable) { }

        public LinearGradientBrush(RectangleF rect, Color color1, Color color2, float angle, bool isAngleScaleable)
        {
            Gdip.Demarrer();
            _c1 = color1; _c2 = color2;
            IntPtr r = Gdip.Rect(rect);
            try
            {
                IntPtr b;
                Gdip.Verifier(Gdip.GdipCreateLineBrushFromRectWithAngle(r, color1.ToArgb(), color2.ToArgb(), angle, isAngleScaleable, 0, out b));
                _natif = b;
            }
            finally { Marshal.FreeHGlobal(r); }
        }

        public Color[] LinearColors { get { return new Color[] { _c1, _c2 }; } }

        public ColorBlend InterpolationColors
        {
            get { return _melange; }
            set
            {
                _melange = value;
                if (value == null) return;
                int n = value.Colors.Length;
                IntPtr c = Marshal.AllocHGlobal(n * 4), p = Marshal.AllocHGlobal(n * 4);
                try
                {
                    for (int i = 0; i < n; i++)
                    {
                        Marshal.WriteInt32(c, i * 4, value.Colors[i].ToArgb());
                        Gdip.EcrireFloat(p, i * 4, value.Positions[i]);
                    }
                    Gdip.GdipSetLinePresetBlend(_natif, c, p, n);
                }
                finally { Marshal.FreeHGlobal(c); Marshal.FreeHGlobal(p); }
            }
        }

        public override object Clone() { return new LinearGradientBrush(new RectangleF(0, 0, 1, 1), _c1, _c2, 0f); }
    }

    public sealed class PathGradientBrush : Brush
    {
        private Color _centre;
        private Color[] _autour = new Color[0];
        private PointF _point;
        private ColorBlend _melange;

        public PathGradientBrush(GraphicsPath path)
        {
            Gdip.Demarrer();
            IntPtr b;
            Gdip.Verifier(Gdip.GdipCreatePathGradientFromPath(path.Natif, out b));
            _natif = b;
        }

        public PathGradientBrush(PointF[] points)
        {
            Gdip.Demarrer();
            IntPtr p = Gdip.Points(points);
            try
            {
                IntPtr b;
                Gdip.Verifier(Gdip.GdipCreatePathGradient(p, points.Length, 4, out b));
                _natif = b;
            }
            finally { Marshal.FreeHGlobal(p); }
        }

        public Color CenterColor
        {
            get { return _centre; }
            set { _centre = value; Gdip.GdipSetPathGradientCenterColor(_natif, value.ToArgb()); }
        }

        public Color[] SurroundColors
        {
            get { return _autour; }
            set
            {
                _autour = value;
                int n = value.Length;
                IntPtr c = Marshal.AllocHGlobal(Math.Max(1, n) * 4);
                try
                {
                    for (int i = 0; i < n; i++) Marshal.WriteInt32(c, i * 4, value[i].ToArgb());
                    Gdip.GdipSetPathGradientSurroundColorsWithCount(_natif, c, ref n);
                }
                finally { Marshal.FreeHGlobal(c); }
            }
        }

        public PointF CenterPoint
        {
            get { return _point; }
            set
            {
                _point = value;
                IntPtr p = Gdip.Points(new PointF[] { value });
                try { Gdip.GdipSetPathGradientCenterPoint(_natif, p); }
                finally { Marshal.FreeHGlobal(p); }
            }
        }

        public ColorBlend InterpolationColors
        {
            get { return _melange; }
            set
            {
                _melange = value;
                if (value == null) return;
                int n = value.Colors.Length;
                IntPtr c = Marshal.AllocHGlobal(n * 4), p = Marshal.AllocHGlobal(n * 4);
                try
                {
                    for (int i = 0; i < n; i++)
                    {
                        Marshal.WriteInt32(c, i * 4, value.Colors[i].ToArgb());
                        Gdip.EcrireFloat(p, i * 4, value.Positions[i]);
                    }
                    Gdip.GdipSetPathGradientPresetBlend(_natif, c, p, n);
                }
                finally { Marshal.FreeHGlobal(c); Marshal.FreeHGlobal(p); }
            }
        }

        public override object Clone() { throw new NotSupportedException(); }
    }

    public sealed class HatchBrush : Brush
    {
        private readonly HatchStyle _style;
        private readonly Color _avant, _fond;

        public HatchBrush(HatchStyle hatchstyle, Color foreColor) : this(hatchstyle, foreColor, Color.Black) { }

        public HatchBrush(HatchStyle hatchstyle, Color foreColor, Color backColor)
        {
            Gdip.Demarrer();
            _style = hatchstyle; _avant = foreColor; _fond = backColor;
            IntPtr b;
            Gdip.Verifier(Gdip.GdipCreateHatchBrush((int)hatchstyle, foreColor.ToArgb(), backColor.ToArgb(), out b));
            _natif = b;
        }

        public HatchStyle HatchStyle { get { return _style; } }
        public Color ForegroundColor { get { return _avant; } }
        public Color BackgroundColor { get { return _fond; } }
        public override object Clone() { return new HatchBrush(_style, _avant, _fond); }
    }

    public sealed class GraphicsPath : MarshalByRefObject, ICloneable, IDisposable
    {
        private IntPtr _natif;

        public GraphicsPath() : this(FillMode.Alternate) { }

        public GraphicsPath(FillMode fillMode)
        {
            Gdip.Demarrer();
            Gdip.Verifier(Gdip.GdipCreatePath((int)fillMode, out _natif));
        }

        internal IntPtr Natif { get { return _natif; } }

        public void AddLine(float x1, float y1, float x2, float y2) { Gdip.Verifier(Gdip.GdipAddPathLine(_natif, x1, y1, x2, y2)); }
        public void AddLine(int x1, int y1, int x2, int y2) { AddLine((float)x1, y1, x2, y2); }
        public void AddLine(Point pt1, Point pt2) { AddLine(pt1.X, pt1.Y, pt2.X, pt2.Y); }
        public void AddArc(float x, float y, float width, float height, float startAngle, float sweepAngle)
        {
            Gdip.Verifier(Gdip.GdipAddPathArc(_natif, x, y, width, height, startAngle, sweepAngle));
        }
        public void AddArc(Rectangle rect, float startAngle, float sweepAngle) { AddArc(rect.X, rect.Y, rect.Width, rect.Height, startAngle, sweepAngle); }
        public void AddArc(int x, int y, int width, int height, float startAngle, float sweepAngle) { AddArc((float)x, y, width, height, startAngle, sweepAngle); }
        public void AddRectangle(Rectangle rect) { AddRectangle((RectangleF)rect); }
        public void AddRectangle(RectangleF rect) { Gdip.Verifier(Gdip.GdipAddPathRectangle(_natif, rect.X, rect.Y, rect.Width, rect.Height)); }
        public void AddEllipse(Rectangle rect) { AddEllipse((float)rect.X, rect.Y, rect.Width, rect.Height); }
        public void AddEllipse(float x, float y, float width, float height) { Gdip.Verifier(Gdip.GdipAddPathEllipse(_natif, x, y, width, height)); }
        public void AddEllipse(int x, int y, int width, int height) { AddEllipse((float)x, y, width, height); }
        public void AddBezier(float x1, float y1, float x2, float y2, float x3, float y3, float x4, float y4)
        {
            Gdip.Verifier(Gdip.GdipAddPathBezier(_natif, x1, y1, x2, y2, x3, y3, x4, y4));
        }

        public void AddPolygon(Point[] points) { Polygone(Gdip.Points(points), points.Length); }
        public void AddPolygon(PointF[] points) { Polygone(Gdip.Points(points), points.Length); }

        private void Polygone(IntPtr p, int n)
        {
            try { Gdip.Verifier(Gdip.GdipAddPathPolygon(_natif, p, n)); }
            finally { Marshal.FreeHGlobal(p); }
        }

        public void CloseFigure() { Gdip.Verifier(Gdip.GdipClosePathFigure(_natif)); }
        public void CloseAllFigures() { CloseFigure(); }
        public void StartFigure() { Gdip.Verifier(Gdip.GdipStartPathFigure(_natif)); }
        public void Reset() { Gdip.Verifier(Gdip.GdipResetPath(_natif)); }

        public object Clone() { throw new NotSupportedException(); }

        public void Dispose()
        {
            if (_natif != IntPtr.Zero) { Gdip.GdipDeletePath(_natif); _natif = IntPtr.Zero; }
            GC.SuppressFinalize(this);
        }

        ~GraphicsPath() { if (_natif != IntPtr.Zero) Gdip.GdipDeletePath(_natif); }
    }
}

namespace System.Drawing.Text
{
    public enum TextRenderingHint
    {
        SystemDefault = 0, SingleBitPerPixelGridFit = 1, SingleBitPerPixel = 2, AntiAliasGridFit = 3, AntiAlias = 4,
        ClearTypeGridFit = 5
    }

    public enum HotkeyPrefix { None = 0, Show = 1, Hide = 2 }

    // Learn « FontCollection » / « InstalledFontCollection » : les familles
    // de polices installées (celles que nos gdi32 énumèrent).
    public abstract class FontCollection : IDisposable
    {
        public abstract FontFamily[] Families { get; }
        public void Dispose() { }
    }

    public sealed class InstalledFontCollection : FontCollection
    {
        private delegate int RappelPolice(IntPtr logfont, IntPtr metrics, int type, IntPtr param);

        [DllImport("gdi32.dll", CharSet = CharSet.Unicode)]
        private static extern int EnumFontFamiliesExW(IntPtr hdc, IntPtr logfont, RappelPolice proc, IntPtr param, int flags);
        [DllImport("user32.dll")] private static extern IntPtr GetDC(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr hwnd, IntPtr hdc);

        public override FontFamily[] Families
        {
            get
            {
                List<string> noms = new List<string>();
                IntPtr hdc = GetDC(IntPtr.Zero);
                IntPtr lf = Marshal.AllocHGlobal(92);
                for (int i = 0; i < 92; i += 4) Marshal.WriteInt32(lf, i, 0);
                Marshal.WriteByte(lf, 23, 1); // DEFAULT_CHARSET
                RappelPolice rappel = delegate (IntPtr logfont, IntPtr metrics, int type, IntPtr param)
                {
                    string n = Marshal.PtrToStringUni(new IntPtr(logfont.ToInt64() + 28));
                    if (!string.IsNullOrEmpty(n) && n[0] != '@' && !noms.Contains(n)) noms.Add(n);
                    return 1;
                };
                EnumFontFamiliesExW(hdc, lf, rappel, IntPtr.Zero, 0);
                Marshal.FreeHGlobal(lf);
                ReleaseDC(IntPtr.Zero, hdc);
                noms.Sort(StringComparer.OrdinalIgnoreCase);
                FontFamily[] r = new FontFamily[noms.Count];
                for (int i = 0; i < r.Length; i++) r[i] = new FontFamily(noms[i]);
                return r;
            }
        }
    }
}

namespace System.Drawing.Imaging
{
    // Learn « PixelFormat Enum » (valeurs de GDI+).
    public enum PixelFormat
    {
        Undefined = 0, DontCare = 0, Indexed = 0x10000, Gdi = 0x20000, Alpha = 0x40000, PAlpha = 0x80000,
        Extended = 0x100000, Canonical = 0x200000,
        Format1bppIndexed = 0x30101, Format4bppIndexed = 0x30402, Format8bppIndexed = 0x30803,
        Format16bppGrayScale = 0x101004, Format16bppRgb555 = 0x21005, Format16bppRgb565 = 0x21006,
        Format16bppArgb1555 = 0x61007, Format24bppRgb = 0x21808, Format32bppRgb = 0x22009,
        Format32bppArgb = 0x26200A, Format32bppPArgb = 0xE200B, Format48bppRgb = 0x10300C,
        Format64bppArgb = 0x34400D, Format64bppPArgb = 0x1A400E
    }

    [Flags]
    public enum ImageLockMode { ReadOnly = 1, WriteOnly = 2, ReadWrite = 3, UserInputBuffer = 4 }

    public sealed class BitmapData
    {
        internal IntPtr _natif;
        public int Width { get; set; }
        public int Height { get; set; }
        public int Stride { get; set; }
        public PixelFormat PixelFormat { get; set; }
        public IntPtr Scan0 { get; set; }
        public int Reserved { get; set; }
    }

    // Learn « ImageFormat » : GUID des formats de GDI+ ; Codec donne le
    // CLSID du codeur que notre gdiplus reconnaît.
    public sealed class ImageFormat
    {
        private readonly Guid _guid;

        public ImageFormat(Guid guid) { _guid = guid; }

        public Guid Guid { get { return _guid; } }

        public static ImageFormat MemoryBmp { get { return new ImageFormat(new Guid("b96b3caa-0728-11d3-9d7b-0000f81ef32e")); } }
        public static ImageFormat Bmp { get { return new ImageFormat(new Guid("b96b3cab-0728-11d3-9d7b-0000f81ef32e")); } }
        public static ImageFormat Emf { get { return new ImageFormat(new Guid("b96b3cac-0728-11d3-9d7b-0000f81ef32e")); } }
        public static ImageFormat Wmf { get { return new ImageFormat(new Guid("b96b3cad-0728-11d3-9d7b-0000f81ef32e")); } }
        public static ImageFormat Jpeg { get { return new ImageFormat(new Guid("b96b3cae-0728-11d3-9d7b-0000f81ef32e")); } }
        public static ImageFormat Png { get { return new ImageFormat(new Guid("b96b3caf-0728-11d3-9d7b-0000f81ef32e")); } }
        public static ImageFormat Gif { get { return new ImageFormat(new Guid("b96b3cb0-0728-11d3-9d7b-0000f81ef32e")); } }
        public static ImageFormat Tiff { get { return new ImageFormat(new Guid("b96b3cb1-0728-11d3-9d7b-0000f81ef32e")); } }
        public static ImageFormat Exif { get { return new ImageFormat(new Guid("b96b3cb2-0728-11d3-9d7b-0000f81ef32e")); } }
        public static ImageFormat Icon { get { return new ImageFormat(new Guid("b96b3cb5-0728-11d3-9d7b-0000f81ef32e")); } }

        // CLSID des codeurs intégrés de GDI+ (557CF400-1A04-11D3-9A73-0000F81EF32E
        // et suivants : BMP 400, JPEG 401, GIF 402, TIFF 405, PNG 406).
        internal static IntPtr Codec(ImageFormat format)
        {
            int n = 6;
            if (format != null)
            {
                if (format.Equals(Bmp) || format.Equals(MemoryBmp)) n = 0;
                else if (format.Equals(Jpeg)) n = 1;
                else if (format.Equals(Gif)) n = 2;
                else if (format.Equals(Tiff)) n = 5;
            }
            Guid g = new Guid("557cf40" + n + "-1a04-11d3-9a73-0000f81ef32e");
            IntPtr p = Marshal.AllocHGlobal(16);
            Marshal.Copy(g.ToByteArray(), 0, p, 16);
            return p;
        }

        public override bool Equals(object o) { ImageFormat f = o as ImageFormat; return f != null && f._guid == _guid; }
        public override int GetHashCode() { return _guid.GetHashCode(); }

        public override string ToString()
        {
            if (Equals(Png)) return "Png";
            if (Equals(Bmp)) return "Bmp";
            if (Equals(Jpeg)) return "Jpeg";
            if (Equals(Gif)) return "Gif";
            if (Equals(Icon)) return "Icon";
            if (Equals(MemoryBmp)) return "MemoryBMP";
            if (Equals(Tiff)) return "Tiff";
            return "[ImageFormat: " + _guid + "]";
        }
    }

    public sealed class PropertyItem
    {
        public int Id { get; set; }
        public int Len { get; set; }
        public short Type { get; set; }
        public byte[] Value { get; set; }
    }

    public enum ColorAdjustType { Default = 0, Bitmap = 1, Brush = 2, Pen = 3, Text = 4 }
    public enum ColorMatrixFlag { Default = 0, SkipGrays = 1, AltGrays = 2 }

    // Learn « ColorMatrix » : matrice 5 × 5 de transformation des couleurs.
    public sealed class ColorMatrix
    {
        private readonly float[,] _m = new float[5, 5];

        public ColorMatrix()
        {
            for (int i = 0; i < 5; i++) _m[i, i] = 1f;
        }

        public ColorMatrix(float[][] newColorMatrix)
        {
            for (int i = 0; i < 5; i++)
                for (int j = 0; j < 5; j++)
                    _m[i, j] = i < newColorMatrix.Length && j < newColorMatrix[i].Length ? newColorMatrix[i][j] : 0f;
        }

        public float this[int row, int column] { get { return _m[row, column]; } set { _m[row, column] = value; } }

        public float Matrix00 { get { return _m[0, 0]; } set { _m[0, 0] = value; } }
        public float Matrix11 { get { return _m[1, 1]; } set { _m[1, 1] = value; } }
        public float Matrix22 { get { return _m[2, 2]; } set { _m[2, 2] = value; } }
        public float Matrix33 { get { return _m[3, 3]; } set { _m[3, 3] = value; } }
        public float Matrix44 { get { return _m[4, 4]; } set { _m[4, 4] = value; } }

        internal IntPtr Natif()
        {
            IntPtr p = Marshal.AllocHGlobal(100);
            for (int i = 0; i < 5; i++)
                for (int j = 0; j < 5; j++)
                    Gdip.EcrireFloat(p, (i * 5 + j) * 4, _m[i, j]);
            return p;
        }
    }

    public sealed class ImageAttributes : ICloneable, IDisposable
    {
        private IntPtr _natif;

        public ImageAttributes()
        {
            Gdip.Demarrer();
            Gdip.Verifier(Gdip.GdipCreateImageAttributes(out _natif));
        }

        internal IntPtr Natif { get { return _natif; } }

        public void SetColorMatrix(ColorMatrix newColorMatrix) { SetColorMatrix(newColorMatrix, ColorMatrixFlag.Default, ColorAdjustType.Default); }
        public void SetColorMatrix(ColorMatrix newColorMatrix, ColorMatrixFlag flags) { SetColorMatrix(newColorMatrix, flags, ColorAdjustType.Default); }

        public void SetColorMatrix(ColorMatrix newColorMatrix, ColorMatrixFlag mode, ColorAdjustType type)
        {
            IntPtr m = newColorMatrix.Natif();
            try { Gdip.Verifier(Gdip.GdipSetImageAttributesColorMatrix(_natif, (int)type, true, m, IntPtr.Zero, (int)mode)); }
            finally { Marshal.FreeHGlobal(m); }
        }

        public object Clone() { throw new NotSupportedException(); }

        public void Dispose()
        {
            if (_natif != IntPtr.Zero) { Gdip.GdipDisposeImageAttributes(_natif); _natif = IntPtr.Zero; }
            GC.SuppressFinalize(this);
        }

        ~ImageAttributes() { if (_natif != IntPtr.Zero) Gdip.GdipDisposeImageAttributes(_natif); }
    }
}

namespace System.Drawing
{
    public enum CopyPixelOperation
    {
        Blackness = 0x00000042, CaptureBlt = 0x40000000, DestinationInvert = 0x00550009, MergeCopy = 0x00C000CA,
        MergePaint = 0x00BB0226, NoMirrorBitmap = unchecked((int)0x80000000), NotSourceCopy = 0x00330008,
        NotSourceErase = 0x001100A6, PatCopy = 0x00F00021, PatInvert = 0x005A0049, PatPaint = 0x00FB0A09,
        SourceAnd = 0x008800C6, SourceCopy = 0x00CC0020, SourceErase = 0x00440328, SourceInvert = 0x00660046,
        SourcePaint = 0x00EE0086, Whiteness = 0x00FF0062
    }
}
