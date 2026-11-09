using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Text;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Windows.Forms;
using TextFormatFlags = System.Windows.Forms.TextFormatFlags;

/// <summary>
/// Windows 전용 캡처 하네스 (#17 Windows 호스트 파리티 검증 캠페인).
///
/// macOS에서는 원본 GDI+ 결과를 만들 수 없으므로, 이 하네스는 Windows 호스트에서만
/// 실행되는 기준값 캡처기다. 출력은 항상 `{ mode, host, cases }` JSON이다.
///
/// 구현됨:
///   measuretext — GDI+ MeasureString / MeasureCharacterRanges /
///                 WinForms TextRenderer.MeasureText(NoPadding | NoPrefix) 기준값.
///   gdiptooltip — ItemTooltip GDI+ 래스터 (300x235 canvas, premultiplied SHA).
///   winformdump — WinForms 컨트롤 인스턴스화/이벤트/Invalidate/Paint 덤프
///                 (#17 검증 항목 03).
///   controlbitmap — WinForms DrawToBitmap 결합 텍스처 (320x240, 6종 컨트롤).
///   pluginribbonlive — 실제 DevComponents RibbonBar + PluginContext.AddRibbonBar
///                      주입 (RibbonTabItem/RibbonPanelItem·ButtonItem 순서,
///                      OnLoad 예외 부분 상태, 클릭→이벤트→Invalidate 순서).
///   luaeditor — ICSharpCode.TextEditor 단어별 강조 세그먼트 +
///                 캐럿/선택/스크롤 + FrmConsole 레이아웃/폰트/색 +
///                 NLua RegisterLuaDelegateType 실제 실행 (#17 항목 06).
/// 나중에 추가 예정:
///   없음 (6모드 모두 구현 완료. 메인/비교 창 목표는 #17 항목 07, docs/windows-capture.md 참조)
///   (자세한 항목 목록은 docs/windows-capture.md 참조).
/// </summary>
internal static class Program
{
    private const int NotImplemented = 7;

    private static int Main(string[] args)
    {
        if (args.Length == 0 || args[0] == "help" || args[0] == "--help")
        {
            Console.WriteLine("usage: WindowsCapture <mode> [out.json]");
            Console.WriteLine("  measuretext [out.json]  GDI+/WinForms 텍스트 측정 기준값");
            Console.WriteLine("  gdiptooltip [out.json] GDI+ ItemTooltip 래스터 기준값 (300x235 canvas)");
            Console.WriteLine("  winformdump [out.json]  WinForms 컨트롤 트리/이벤트/Invalidate 덤프");
            Console.WriteLine("  controlbitmap [out.json]  WinForms DrawToBitmap 결합 텍스처 (320x240)");
            Console.WriteLine("  pluginribbonlive [out.json]  실제 RibbonBar/AddRibbonBar/OnLoad 주입");
            Console.WriteLine("  luaeditor [out.json]    LuaConsole TextEditor 강조 세그먼트/캐럿/선택/스크롤 + NLua 델리게이트");
            return args.Length == 0 ? 2 : 0;
        }

        string mode = args[0];
        string outArg = args.Length > 1 ? args[1] : null;

        try
        {
            switch (mode)
            {
                case "measuretext":
                    return Emit("measuretext", MeasureTextCapture.Run(), outArg);
                case "pluginribbonlive":
#if PLUGINRIBBONLIVE_AVAILABLE
                    return Emit("pluginribbonlive", PluginRibbonLiveCapture.Run(), outArg);
#else
                    Console.Error.WriteLine(
                        "WindowsCapture: mode 'pluginribbonlive' needs the original repo " +
                        "(References\\DevComponents.DotNetBar2.dll + WzComparerR2.PluginBase.dll); " +
                        "its references are conditionally disabled when they are absent " +
                        "(see WindowsCapture.csproj / README).");
                    return NotImplemented;
#endif
                case "gdiptooltip":
                    return Emit("gdiptooltip", GdiTooltipCapture.Run(), outArg);
                case "winformdump":
                    return Emit("winformdump", WinformDumpCapture.Run(), outArg);
                case "controlbitmap":
                    return Emit("controlbitmap", ControlBitmapCapture.Run(), outArg);
                case "luaeditor":
                    return Emit("luaeditor", LuaEditorCapture.Run(), outArg);
                default:
                    Console.Error.WriteLine($"unknown mode: {mode}");
                    return 2;
            }
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"WindowsCapture {mode} failed: {ex}");
            return 1;
        }
    }

    private static int Emit(string mode, object payload, string outArg)
    {
        var jsonOut = new Dictionary<string, object>
        {
            ["mode"] = mode,
            ["host"] = MeasureTextCapture.HostInfo(),
            ["cases"] = payload,
        };
        string json = JsonSerializer.Serialize(jsonOut, new JsonSerializerOptions
        {
            WriteIndented = true,
            Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
        });
        if (string.IsNullOrEmpty(outArg))
        {
            Console.WriteLine(json);
        }
        else
        {
            Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(outArg)) ?? ".");
            File.WriteAllText(outArg, json + "\r\n", new UTF8Encoding(encoderShouldEmitUTF8Identifier: false));
            Console.Error.WriteLine($"wrote {outArg}");
        }
        return 0;
    }
}

/// <summary>
/// `TextRenderer.MeasureText` 기준값 캡처 (#17 검증 항목 02).
///
/// 원본 측정 경로:
///   - GearGraphics.FormattedTextRenderer : TextRenderer&lt;Font&gt;.
///     Graphics.MeasureCharacterRanges(infinityRect, GenericTypographic) 를
///     최대 32개 범위씩 배치하고 Math.Round(은행가 반올림)로 정수화한다.
///   - GearGraphics.DrawString 의 Flush 시 TR.DrawText / g.DrawString 이다.
/// 여기서는 한 케이스마다 세 갈래를 모두 담는다:
///   1. graphics_typographic — Graphics.MeasureString(GenericTypographic, PointF.Empty)
///   2. graphics_default     — Graphics.MeasureString(GenericDefault, PointF.Empty)
///   3. ranges_total         — MeasureCharacterRanges 전체 1범위 GetBounds
///   4. forms_noprefix_nopadding — WinForms TextRenderer.MeasureText(NoPadding | NoPrefix)
///   5. forms_plain_left     — WinForms TextRenderer.MeasureText(Left) (대조용)
/// </summary>
internal static class MeasureTextCapture
{
    public static object HostInfo()
    {
        using var bmp = new Bitmap(1, 1);
        using var g = Graphics.FromImage(bmp);
        var installed = InstalledFamilies();
        string[] wanted = { "굴림", "Gulim", "돋움", "Dotum", "SimSun", "宋体", "Tahoma", "Malgun Gothic", "맑은 고딕", "Batang", "바탕" };
        var present = new List<string>();
        foreach (var w in wanted)
            if (installed.Contains(w))
                present.Add(w);
        return new
        {
            os = Environment.OSVersion.ToString(),
            framework = RuntimeInformation.FrameworkDescription,
            dap_x = g.DpiX,
            dpi_y = g.DpiY,
            culture = CultureInfo.CurrentCulture.Name,
            fonts_present = present.ToArray(),
        };
    }

    private static HashSet<string> InstalledFamilies()
    {
        var set = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        try
        {
            using var fc = new InstalledFontCollection();
            foreach (var f in fc.Families)
                set.Add(f.Name);
        }
        catch
        {
            // 레지스트리 조회 실패는 하네스 실패가 아니다.
        }
        return set;
    }

    private static FontStyle ParseStyle(string style) =>
        style == "Bold" ? FontStyle.Bold : FontStyle.Regular;

    public static object Run()
    {
        // 문자열 셋: 한글/영문/숫자/기호/공백/전각, 1~200자, #c 태그 라인,
        // 실사용 레이블 + 줄바꿈 경계 케이스. (GitHub #17 검증 항목 02)
        string[] texts =
        {
            "",
            " ",
            "가",
            "A",
            "1",
            "Ａ",
            "결속의 반지",
            " 공격력 : +15 ",
            "#c공격력 : +15#",
            "#c교환 불가#",
            "한글ABC123가나다라마",
            "Hello World 1234567890",
            " 공격력 : +15 (최대 5회) ",
            "ａｂｃ１２３",
            " 한글 English 숫자 123 기호 !@#$%^&*()_+-=[]{};:,.<>?/ ",
            "착용 레벨 : 0",
            "업그레이드 가능 횟수 : 8",
            "STR : +1",
            "사용 기간 : 2024년 01월 02일 03시 04분",
            "줄바꿈\n다음줄",
            "a\tb",
            new string('한', 1),
            new string('한', 10),
            new string('한', 50),
            "한글 테스트 ",
            new string('A', 100),
            new string('한', 200),
            "공격력 : +15 공격력 : +15 공격력 : +15 공격력 : +15",
            "#c공격력#c : #c+15#",
            "HP + 1,234 / MP + 5,678",
            "· 스킬 1레벨 이상",
            "< 사용 제한조건 >",
            "要求等级 : 10",
            "10,000,000 메소",
            "가나다라마바사 아자차카타파하",
        };

        // 원본에서 실제로 쓰는 폰트 규격 + 이슈 전제(굴림/돋움) + 폴백 감지용.
        //   ItemNameFont2       = 宋体 14 Bold
        //   ItemDetailFont2     = 宋体 12 Regular
        //   ItemDetailFont      = 宋体 12 Regular
        //   ItemReqLevelFont    = 宋体 11 Regular
        //   EpicGearDetailFont  = 宋体 12 Bold
        //   TahomaFont          = Tahoma 12 Regular
        var fontSpecs = new (string Name, float Size, string Style)[]
        {
            ("굴림", 12f, "Regular"),
            ("굴림", 14f, "Bold"),
            ("돋움", 12f, "Regular"),
            ("돋움", 11f, "Regular"),
            ("宋体", 12f, "Regular"),
            ("宋体", 14f, "Bold"),
            ("Tahoma", 12f, "Regular"),
            ("맑은 고딕", 12f, "Regular"),
        };

        var cases = new List<object>();
        int id = 0;
        foreach (var (fontName, size, style) in fontSpecs)
        {
            foreach (var text in texts)
            {
                cases.Add(MeasureOne(text, fontName, size, style, id++));
            }
        }
        return cases.ToArray();
    }

    private static object MeasureOne(string text, string fontName, float size, string style, int id)
    {
        using var bmp = new Bitmap(1, 1);
        using var g = Graphics.FromImage(bmp);
        g.PageUnit = GraphicsUnit.Pixel;
        g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;
        g.SmoothingMode = SmoothingMode.HighQuality;

        float lineHeight = LineHeight(text, fontName, size, style);
        var infinityRect = new RectangleF(0, 0, ushort.MaxValue, Math.Max(1, lineHeight));

        using var fmtTypo = (StringFormat)StringFormat.GenericTypographic.Clone();
        using var fmtDefault = (StringFormat)StringFormat.GenericDefault.Clone();

        using var font = new Font(fontName, size, ParseStyle(style), GraphicsUnit.Pixel);
        bool isFallback = !string.Equals(font.FontFamily.Name, fontName, StringComparison.OrdinalIgnoreCase);

        SizeF measureTypo = new SizeF(0, 0);
        SizeF measureDefault = new SizeF(0, 0);
        RectangleF ranges = new RectangleF(0, 0, 0, 0);
        try
        {
            measureTypo = text.Length == 0 ? new SizeF(0, 0) : g.MeasureString(text, font, PointF.Empty, fmtTypo);
            measureDefault = text.Length == 0 ? new SizeF(0, 0) : g.MeasureString(text, font, PointF.Empty, fmtDefault);
            if (text.Length > 0)
            {
                using var fmtRanges = (StringFormat)StringFormat.GenericTypographic.Clone();
                fmtRanges.SetMeasurableCharacterRanges(new[] { new CharacterRange(0, text.Length) });
                var regions = g.MeasureCharacterRanges(text, font, infinityRect, fmtRanges);
                if (regions != null && regions.Length > 0)
                {
                    ranges = regions[0].GetBounds(g);
                    foreach (var r in regions)
                        r.Dispose();
                }
            }
        }
        catch
        {
            // GDI 측정 예외는 케이스 값으로 남긴다 (Rust에서 스킵/기록).
        }

        Size formsNoPrefix = new Size(0, 0);
        Size formsPlain = new Size(0, 0);
        RunOnSta(() =>
        {
            void Do()
            {
                formsNoPrefix = TextRenderer.MeasureText(
                    text, font, new Size(ushort.MaxValue, 1000),
                    TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix);
                formsPlain = TextRenderer.MeasureText(
                    text, font, new Size(ushort.MaxValue, 1000),
                    TextFormatFlags.Left);
            }
            if (text.Length == 0)
            {
                formsNoPrefix = new Size(0, 0);
                formsPlain = new Size(0, 0);
            }
            else
            {
                Do();
            }
        });

        int wTypo = (int)Math.Round(measureTypo.Width);
        int hTypo = (int)Math.Round(measureTypo.Height);
        int wDefault = (int)Math.Round(measureDefault.Width);
        int hDefault = (int)Math.Round(measureDefault.Height);
        int wRanges = (int)Math.Round(ranges.Width);
        int hRanges = (int)Math.Round(ranges.Height);
        int wRangesLeft = (int)Math.Round(ranges.Left);

        string canonical = string.Join("|",
            fontName, size.ToString(CultureInfo.InvariantCulture), style, text,
            wTypo.ToString(CultureInfo.InvariantCulture),
            hTypo.ToString(CultureInfo.InvariantCulture));
        string sha = Sha256Hex(canonical);

        return new
        {
            id,
            text,
            text_utf16_len = text.Length,
            font = fontName,
            font_actual = font.FontFamily.Name,
            font_is_fallback = isFallback,
            size,
            style,
            graphics_typographic = new
            {
                width = wTypo,
                height = hTypo,
                width_float = measureTypo.Width,
                height_float = measureTypo.Height,
            },
            graphics_default = new
            {
                width = wDefault,
                height = hDefault,
                width_float = measureDefault.Width,
                height_float = measureDefault.Height,
            },
            ranges_total = new
            {
                left = wRangesLeft,
                width = wRanges,
                height = hRanges,
                width_float = ranges.Width,
                height_float = ranges.Height,
            },
            forms_noprefix_nopadding = new
            {
                width = formsNoPrefix.Width,
                height = formsNoPrefix.Height,
            },
            forms_plain_left = new
            {
                width = formsPlain.Width,
                height = formsPlain.Height,
            },
            sha256 = sha,
        };
    }

    private static float LineHeight(string text, string fontName, float size, string style)
    {
        try
        {
            using var f = new Font(fontName, size, ParseStyle(style), GraphicsUnit.Pixel);
            var ff = f.FontFamily;
            return (float)Math.Ceiling(1.0 * f.Height * ff.GetLineSpacing(f.Style) / ff.GetEmHeight(f.Style));
        }
        catch
        {
            return size;
        }
    }

    private static void RunOnSta(Action action)
    {
        Exception captured = null;
        var t = new Thread(() =>
        {
            try { action(); }
            catch (Exception ex) { captured = ex; }
        });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        if (captured != null)
        {
            // WinForms 측정 실패는 빈 값으로 남긴다 (0/0 시그널). 스택트레이스는 콘솔에만.
            Console.Error.WriteLine($"TextRenderer.MeasureText failed (kept 0/0): {captured.Message}");
        }
    }

    private static string Sha256Hex(string s)
    {
        using var sha = SHA256.Create();
        byte[] bytes = sha.ComputeHash(Encoding.UTF8.GetBytes(s));
        var sb = new StringBuilder(bytes.Length * 2);
        foreach (byte b in bytes)
            sb.Append(b.ToString("x2", CultureInfo.InvariantCulture));
        return sb.ToString();
    }
}
