using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;

///
/// GDI+ ItemTooltip raster ground truth (#17 item 01).
///
/// Original sources (C:\Users\jwseo\puhaha\WzComparerR2):
/// - WzComparerR2/CharaSimControl/GearGraphics.cs — fonts, colors, DrawString,
///   EnlargeBitmap, DrawNewTooltipBack.
/// - ItemTooltipRender22.cs was referenced by the task but does NOT exist in
///   the original repo; the actual render path is
///   WzComparerR2/CharaSimControl/ItemTooltipRender2.cs (RenderItem geometry).
///
/// Full DLL reuse of ItemTooltipRender2.Render() was considered and skipped:
/// it needs an `Item` + `StringLinker` + `PluginManager.FindWz` (WZ data) +
/// `CharaSimResource.Resource` 9-patch brushes (Frame2_n/ne/e/...) + WzLib
/// BitmapOrigin. A faithful reconstruction is used instead, following the
/// original geometry step by step (title y=10/22, attr 19/31, expire 16,
/// +1 if both, iconX=14, body x=100, right = width-18, req at 97 with
/// AntiAliasGridFit, desc height 16, desc_leftalign at 14). Documented
/// deviations are recorded per-case in `notes` and at the end of this class.
///
/// Canvas is always 300x235 (uint). Background: opaque (24,26,36) like the
/// Rust straight-alpha canvas, NOT the Frame2 9-patch texture; this keeps the
/// GDI+ premultiplied-vs-straight comparison focused on glyph AA coverage
/// and synthetic-icon alpha. For `semi_shadow` cases the icon block area is
/// left transparent before compositing so semi-transparent pixels survive
/// into the final Bitmap (on an opaque background source-over would be
/// opaque). No PNG is written by the harness — only SHA-256 hex values.
///
/// `sha256`            — GDI+ Format32bppArgb premultiplied BGRA bytes.
/// `straight_alpha_sha256` — same pixels demultiplied to straight-alpha
///   (R = min(255, C*255/A)), the alpha model Rust fontdue uses.
///   For fully opaque pixels the two are identical; they differ wherever
///   0<A<255 (AA fringes, semi-transparent icon, shadow).
/// `layout_sha256`     — host-independent SHA-256 over the canonical layout
///   string `title|attr|desc|expire|req|font_title|font_body|icon_kind|300|235`,
///   recomputed by the Rust regression test.
///

internal static class GdiTooltipCapture
{
    private const int CanvasW = 300;
    private const int CanvasH = 235;

    private static readonly Color BgColor = Color.FromArgb(255, 24, 26, 36);
    private static readonly Color BorderColor = Color.FromArgb(255, 90, 110, 150);
    private static readonly Color AttrColor = Color.FromArgb(255, 136, 17);   // GearNameBrushC #FF8811
    private static readonly Color RichCColor = Color.FromArgb(255, 204, 0);   // item22ColorTable c #FFCC00
    private static readonly Color RichRColor = Color.FromArgb(255, 138, 24);  // $r #FF8A18
    private static readonly Color RichGColor = Color.FromArgb(255, 0xCC, 0xFF, 0x00); // $g #CCFF00
    private static readonly Color RichSColor = Color.FromArgb(255, 0x77, 0xCC, 0xFF); // $S #77CCFF

    private sealed class CaseSpec
    {
        public string Name;
        public string Title = "";
        public string Attr = "";
        public string Desc = "";
        public string Expire = "";
        public string ReqLevel = "";
        public string FontTitle = "宋体";
        public string FontBody = "宋体";
        public string IconKind = "opaque"; // opaque | semi_shadow
        public string Notes = "";
    }

    public static object Run()
    {
        var specs = new[]
        {
            new CaseSpec
            {
                Name = "title_gulim_opaque",
                Title = "결속의 반지",
                FontTitle = "굴림",
                FontBody = "굴림",
                IconKind = "opaque",
                Notes = "Title only (Gulim 14 Bold center, white), opaque synthetic icon at (20,iconY+6). " +
                        "Background solid (24,26,36); Frame2 9-patch replaced (documented).",
            },
            new CaseSpec
            {
                Name = "title_simsun_attr",
                Title = "전설의 검",
                Attr = "교환 불가",
                FontTitle = "宋体",
                FontBody = "宋体",
                IconKind = "opaque",
                Notes = "Title SimSun 14 Bold + attr SimSun 12 centered in GearNameBrushC #FF8811. " +
                        "Original attr offset 19px (no newline). Opaque icon.",
            },
            new CaseSpec
            {
                Name = "desc_rich_simsun",
                Title = "마법 부츠",
                Desc = "#c공격력 : +15# 방어력 : +8",
                FontTitle = "宋体",
                FontBody = "宋体",
                IconKind = "opaque",
                Notes = "Body at x=100 via GearGraphics-style GenericTypographic DrawString; '#c..#' in item22 c #FFCC00. " +
                        "Rich runs measured with same StringFormat for cursor advance.",
            },
            new CaseSpec
            {
                Name = "expire_simsun",
                Title = "기간제 목걸이",
                Expire = "기간 경과 (2026-12-01 00:00)",
                FontTitle = "宋体",
                FontBody = "宋体",
                IconKind = "opaque",
                Notes = "Expire line centered white SimSun 12 (+16px). Original used DateTime.Now; fixed string here for determinism.",
            },
            new CaseSpec
            {
                Name = "icon_semi_shadow",
                Title = "반투명 테스트",
                Desc = "아이콘 반투명 합성",
                FontTitle = "宋体",
                FontBody = "宋体",
                IconKind = "semi_shadow",
                Notes = "Semi icon (A=128 right half) + semi shadow (A=96 offset +4,+4) composited onto transparent icon region " +
                        "so 0<A<255 survives; premultiplied composite recorded in alpha_stats.",
            },
            new CaseSpec
            {
                Name = "req_trade_gulim",
                Title = "캐시 아이템",
                Desc = "#c교환 불가#",
                ReqLevel = "요구레벨 : 10",
                FontTitle = "굴림",
                FontBody = "굴림",
                IconKind = "opaque",
                Notes = "Req line SimSun 11 at (97,iconY+6) with explicit AntiAliasGridFit + HighQuality offset then reset to SystemDefault " +
                        "(ItemTooltipRender2 RenderItem). Gulim title/body for CJK comparison.",
            },
            new CaseSpec
            {
                Name = "rich_full_simsun",
                Title = "풀 리치",
                Attr = "퀘스트 아이템",
                Desc = "#c공격력 : +15# $r사망 시 부활 불가$ $g민팅 가능$ $S계정 공유$",
                Expire = "기간 경과 (2026-12-01 00:00)",
                FontTitle = "宋体",
                FontBody = "宋体",
                IconKind = "semi_shadow",
                Notes = "Title+attr+desc+expire with item22 rich tags (c/$r/$g/$S) and semi icon+shadow. " +
                        "Covers title/attr/desc/expire + semi-transparent case in one canvas.",
            },
        };

        var cases = new List<object>();
        for (int i = 0; i < specs.Length; i++)
            cases.Add(RenderOne(specs[i], i));
        return cases.ToArray();
    }

    private static object RenderOne(CaseSpec spec, int id)
    {
        string titleActual = spec.FontTitle;
        string bodyActual = spec.FontBody;
        using var bmp = new Bitmap(CanvasW, CanvasH, PixelFormat.Format32bppArgb);
        using (var g = Graphics.FromImage(bmp))
        {
            g.PageUnit = GraphicsUnit.Pixel;
            g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;
            g.SmoothingMode = SmoothingMode.HighQuality;
            g.PixelOffsetMode = PixelOffsetMode.HighQuality;
            g.CompositingMode = CompositingMode.SourceOver;

            bool semi = spec.IconKind == "semi_shadow";

            // Layout heights exactly as ItemTooltipRender2.RenderItem:
            // picH=10, title +22, attr +19/+31, expire +16, +1 if both.
            int picH = 10;
            int iconYForBg = picH + 22;
            if (!string.IsNullOrEmpty(spec.Attr))
                iconYForBg += spec.Attr.Contains("\n") ? 31 : 19;
            if (!string.IsNullOrEmpty(spec.Expire))
                iconYForBg += 16;
            if (!string.IsNullOrEmpty(spec.Attr) && !string.IsNullOrEmpty(spec.Expire))
                iconYForBg += 1;
            if (!string.IsNullOrEmpty(spec.ReqLevel))
                iconYForBg += 0; // req is drawn at iconY (does not advance iconY)
            // (TimeLimited branch omitted — no fixture case uses it.)

            // 1. Background: solid opaque, EXCEPT semi cases leave the icon
            //    block transparent so icon/shadow alpha survives.
            if (semi)
            {
                using var bg = new SolidBrush(BgColor);
                // Fill top band above icon block
                g.FillRectangle(bg, 0, 0, CanvasW, iconYForBg + 6);
                // Fill right body band below
                g.FillRectangle(bg, 0, iconYForBg + 6 + 70, CanvasW, CanvasH - (iconYForBg + 6 + 70));
                // Fill left strip left of icon
                g.FillRectangle(bg, 0, iconYForBg + 6, 14, 70);
                // Fill right of icon block (icon + body text stay opaque)
                g.FillRectangle(bg, 14 + 76, iconYForBg + 6, CanvasW - (14 + 76), 70);
                // Icon block (14..90, iconY+6..+76) stays transparent.
                using var borderPen = new Pen(BorderColor);
                g.DrawRectangle(borderPen, 0, 0, CanvasW - 1, CanvasH - 1);
            }
            else
            {
                g.Clear(BgColor);
                using var borderPen = new Pen(BorderColor);
                g.DrawRectangle(borderPen, 0, 0, CanvasW - 1, CanvasH - 1);
            }

            // 2. Fonts (pixel units, as GearGraphics: GraphicsUnit.Pixel).
            using var titleFont = new Font(spec.FontTitle, 14f, FontStyle.Bold, GraphicsUnit.Pixel);
            using var bodyFont = new Font(spec.FontBody, 12f, FontStyle.Regular, GraphicsUnit.Pixel);
            using var reqFont = new Font("宋体", 11f, FontStyle.Regular, GraphicsUnit.Pixel);

            titleActual = titleFont.FontFamily.Name;
            bodyActual = bodyFont.FontFamily.Name;

            // 3. Title (GenericDefault centered like RenderItem).
            using (var fmtCenter = (StringFormat)StringFormat.GenericDefault.Clone())
            {
                fmtCenter.Alignment = StringAlignment.Center;
                g.DrawString(spec.Title, titleFont, Brushes.White, CanvasW / 2, picH, fmtCenter);
            }
            picH += 22;

            // 4. Attr (centered, GearNameBrushC).
            if (!string.IsNullOrEmpty(spec.Attr))
            {
                using var fmtCenter = (StringFormat)StringFormat.GenericDefault.Clone();
                fmtCenter.Alignment = StringAlignment.Center;
                using var attrBrush = new SolidBrush(AttrColor);
                g.DrawString(spec.Attr, bodyFont, attrBrush, CanvasW / 2, picH, fmtCenter);
                picH += spec.Attr.Contains("\n") ? 31 : 19;
            }

            // 5. Expire (centered white 12px).
            if (!string.IsNullOrEmpty(spec.Expire))
            {
                using var fmtCenter = (StringFormat)StringFormat.GenericDefault.Clone();
                fmtCenter.Alignment = StringAlignment.Center;
                g.DrawString(spec.Expire, bodyFont, Brushes.White, CanvasW / 2, picH, fmtCenter);
                picH += 16;
            }

            int iconY = picH; // == iconYForBg computed above (kept for clarity)

            // 6. Icon block: synthetic 16x16 source -> EnlargeBitmap 2x nearest
            //    (GearGraphics.EnlargeBitmap algorithm), drawn at (20, iconY+6)
            //    matching iconX(14)+6 with synthetic origin (0,33) to reproduce
            //    the original (1-origin.X)*2 / (33-origin.Y)*2 = +6 offsets.
            using var small = MakeSyntheticIcon(semi);
            using var big = EnlargeBitmap(small);
            int iconX = 14;
            int drawIx = iconX + 6; // synthetic origin (0,33) => +6 columns/rows
            int drawIy = iconY + 6;
            if (semi)
            {
                // Shadow: semi-transparent black offset (+4,+4), onto transparent.
                using var shadowBrush = new SolidBrush(Color.FromArgb(96, 0, 0, 0));
                g.FillRectangle(shadowBrush, drawIx + 4, drawIy + 4, big.Width, big.Height);
            }
            g.DrawImage(big, drawIx, drawIy);

            // 7. Req level (explicit AntiAliasGridFit block, then reset).
            if (!string.IsNullOrEmpty(spec.ReqLevel))
            {
                g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;
                g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                g.DrawString(spec.ReqLevel, reqFont, Brushes.White, 97, iconY + 6);
                g.TextRenderingHint = TextRenderingHint.SystemDefault;
            }

            // 8. Body desc at (100, iconY+6) left-aligned, height 16 per line,
            //    via GearGraphics-style GenericTypographic DrawString.
            //    (Original measures per 32-range batch with MeasureCharacterRanges;
            //    raster is identical for a single line — see notes.)
            int bodyY = iconY + 6;
            if (!string.IsNullOrEmpty(spec.Desc))
            {
                foreach (var line in spec.Desc.Split('\n'))
                {
                    using var fmtTypo = (StringFormat)StringFormat.GenericTypographic.Clone();
                    DrawRichLine(g, line, bodyFont, 100, bodyY, fmtTypo);
                    bodyY += 16;
                }
            }

            // 9. Separator line below icon block (RenderItem recipe divider at
            //    max(iconY+94) is outside 235 canvas for these cases; a single
            //    1px white rule at iconY+92 documents geometry without overflow).
            using (var pen = new Pen(Color.White))
            {
                int sy = Math.Min(iconY + 92, CanvasH - 2);
                g.DrawLine(pen, 6, sy, CanvasW - 17, sy);
            }
        }

        var (sha256, straightSha, alphaStats) = ComputeHashesAndStats(bmp);

        string reqForCanonical = spec.ReqLevel ?? "";
        string canonical = string.Join("|",
            spec.Title, spec.Attr, spec.Desc, spec.Expire, reqForCanonical,
            spec.FontTitle, spec.FontBody, spec.IconKind, "300", "235");
        string layoutSha = Sha256Hex(canonical);

        return new
        {
            id,
            name = spec.Name,
            title = spec.Title,
            attr = spec.Attr,
            desc = spec.Desc,
            expire = spec.Expire,
            req_level = reqForCanonical,
            font_title = spec.FontTitle,
            font_title_actual = titleActual,
            font_body = spec.FontBody,
            font_body_actual = bodyActual,
            icon_kind = spec.IconKind,
            width = CanvasW,
            height = CanvasH,
            sha256,
            straight_alpha_sha256 = straightSha,
            layout_sha256 = layoutSha,
            canonical,
            alpha_stats = alphaStats,
            notes = spec.Notes +
                " Fonts: ItemNameFont2=宋体 14 Bold (or 굴림 for CJK compare), body 12 Regular; " +
                "GenericTypographic for body, GenericDefault centered for title/attr/expire; " +
                "AntiAliasGridFit + HighQuality smoothing/offset. Full ItemTooltipRender2.Render() reuse skipped " +
                "(needs Item/StringLinker/FindWz/Resource 9-patch); geometry from ItemTooltipRender2.cs + GearGraphics.cs. " +
                "ItemTooltipRender22.cs not found in original repo (actual file ItemTooltipRender2.cs).",
        };
    }

    private static void DrawRichLine(Graphics g, string s, Font font, int x, int y, StringFormat fmt)
    {
        // Item22 rich tags: "#c" opens #FFCC00 until "#", "$r" #FF8A18, "$g" #CCFF00,
        // "$S" #77CCFF until "$". Default white. Cursor advances by
        // MeasureString with the same GenericTypographic format used for drawing.
        int cx = x;
        var buf = new StringBuilder();
        Color cur = Color.White;
        Action flush = () =>
        {
            if (buf.Length == 0) return;
            string seg = buf.ToString();
            float w = g.MeasureString(seg, font, PointF.Empty, fmt).Width;
            using var b = new SolidBrush(cur);
            g.DrawString(seg, font, b, cx, y, fmt);
            cx += (int)Math.Round(w);
            buf.Clear();
        };

        for (int i = 0; i < s.Length; i++)
        {
            if (i + 1 < s.Length && s[i] == '#' && s[i + 1] == 'c')
            {
                flush();
                cur = RichCColor;
                i++;
                continue;
            }
            if (i + 1 < s.Length && s[i] == '$')
            {
                char k = s[i + 1];
                if (k == 'r' || k == 'g' || k == 'S')
                {
                    flush();
                    cur = k == 'r' ? RichRColor : k == 'g' ? RichGColor : RichSColor;
                    i++;
                    continue;
                }
            }
            if (s[i] == '#' || s[i] == '$')
            {
                flush();
                cur = Color.White;
                continue;
            }
            buf.Append(s[i]);
        }
        flush();
    }

    private static Bitmap MakeSyntheticIcon(bool semi)
    {
        // 16x16 Format32bppArgb: left half opaque, right half semi/opaque.
        // Pattern is deterministic so the 2x nearest enlargement is stable.
        var bmp = new Bitmap(16, 16, PixelFormat.Format32bppArgb);
        using (var g = Graphics.FromImage(bmp))
        {
            g.Clear(Color.Transparent);
            using (var left = new SolidBrush(Color.FromArgb(255, 200, 40, 40)))
            using (var right = semi
                ? new SolidBrush(Color.FromArgb(128, 40, 40, 200))
                : new SolidBrush(Color.FromArgb(255, 40, 160, 40)))
            using (var border = new Pen(Color.White, 1f))
            {
                g.FillRectangle(left, 0, 0, 8, 16);
                g.FillRectangle(right, 8, 0, 8, 16);
                g.DrawRectangle(border, 0, 0, 15, 15);
            }
        }
        return bmp;
    }

    private static Bitmap EnlargeBitmap(Bitmap bitmap)
    {
        // Faithful port of GearGraphics.EnlargeBitmap (2x nearest).
        var rect = new Rectangle(0, 0, bitmap.Width, bitmap.Height);
        var data = bitmap.LockBits(rect, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
        int w = bitmap.Width, h = bitmap.Height;
        byte[] origin = new byte[w * h * 4];
        for (int y = 0; y < h; y++)
            Marshal.Copy(IntPtr.Add(data.Scan0, y * data.Stride), origin, y * w * 4, w * 4);
        bitmap.UnlockBits(data);

        int nw = w * 2, nh = h * 2;
        byte[] next = new byte[nw * nh * 4];
        for (int y = 0; y < h; y++)
        {
            for (int x = 0; x < w; x++)
            {
                int si = (y * w + x) * 4;
                byte b = origin[si], gg = origin[si + 1], r = origin[si + 2], a = origin[si + 3];
                for (int dy = 0; dy < 2; dy++)
                {
                    int row = (2 * y + dy) * nw * 4;
                    int col = (2 * x) * 4;
                    next[row + col] = b; next[row + col + 1] = gg; next[row + col + 2] = r; next[row + col + 3] = a;
                    next[row + col + 4] = b; next[row + col + 5] = gg; next[row + col + 6] = r; next[row + col + 7] = a;
                }
            }
        }
        var outBmp = new Bitmap(nw, nh, PixelFormat.Format32bppArgb);
        var outData = outBmp.LockBits(new Rectangle(0, 0, nw, nh), ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
        for (int y = 0; y < nh; y++)
            Marshal.Copy(next, y * nw * 4, IntPtr.Add(outData.Scan0, y * outData.Stride), nw * 4);
        outBmp.UnlockBits(outData);
        return outBmp;
    }

    private static (string sha, string straightSha, object stats) ComputeHashesAndStats(Bitmap bmp)
    {
        var rect = new Rectangle(0, 0, bmp.Width, bmp.Height);
        var data = bmp.LockBits(rect, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
        int w = bmp.Width, h = bmp.Height;
        byte[] prem = new byte[w * h * 4];
        for (int y = 0; y < h; y++)
            Marshal.Copy(IntPtr.Add(data.Scan0, y * data.Stride), prem, y * w * 4, w * 4);
        bmp.UnlockBits(data);

        // Straight-alpha (fontdue model): demultiply stored premultiplied RGB.
        byte[] straight = new byte[prem.Length];
        long total = 0, transparent = 0, semi = 0, opaque = 0;
        long sumA = 0, sumB = 0, sumG = 0, sumR = 0;
        int[] semiPrem = null, semiStraight = null;
        for (int i = 0; i < prem.Length; i += 4)
        {
            byte pb = prem[i], pg = prem[i + 1], pr = prem[i + 2], a = prem[i + 3];
            total++;
            sumA += a; sumB += pb; sumG += pg; sumR += pr;
            if (a == 0) transparent++;
            else if (a == 255) opaque++;
            else semi++;

            byte sb, sg, sr;
            if (a == 0) { sb = 0; sg = 0; sr = 0; }
            else if (a == 255) { sb = pb; sg = pg; sr = pr; }
            else
            {
                sb = (byte)Math.Min(255, (pb * 255 + a / 2) / a);
                sg = (byte)Math.Min(255, (pg * 255 + a / 2) / a);
                sr = (byte)Math.Min(255, (pr * 255 + a / 2) / a);
            }
            straight[i] = sb; straight[i + 1] = sg; straight[i + 2] = sr; straight[i + 3] = a;
            if (a > 0 && a < 255 && semiPrem == null)
            {
                semiPrem = new[] { (int)pr, (int)pg, (int)pb, (int)a };     // premultiplied sample as stored
                semiStraight = new[] { (int)sr, (int)sg, (int)sb, (int)a }; // demultiplied
            }
        }

        string sha = Sha256Bytes(prem);
        string straightSha = Sha256Bytes(straight);
        double inv = total == 0 ? 0 : 1.0 / total;
        var stats = new
        {
            total,
            transparent,
            semi_transparent = semi,
            opaque,
            avg_alpha = sumA * inv,
            avg_r = sumR * inv,
            avg_g = sumG * inv,
            avg_b = sumB * inv,
            semi_sample_rgba_premultiplied = semiPrem ?? new[] { 0, 0, 0, 0 },
            semi_sample_rgba_straight = semiStraight ?? new[] { 0, 0, 0, 0 },
        };
        return (sha, straightSha, stats);
    }

    private static string Sha256Bytes(byte[] bytes)
    {
        using var sha = SHA256.Create();
        byte[] hash = sha.ComputeHash(bytes);
        var sb = new StringBuilder(hash.Length * 2);
        foreach (byte b in hash)
            sb.Append(b.ToString("x2", CultureInfo.InvariantCulture));
        return sb.ToString();
    }

    private static string Sha256Hex(string s)
    {
        return Sha256Bytes(Encoding.UTF8.GetBytes(s));
    }
}
