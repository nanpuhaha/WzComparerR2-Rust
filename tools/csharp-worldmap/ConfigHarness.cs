// System.Configuration 기반 Config 직렬화 검증 모드 (`config`).
//
// 이 모드는 ConfigReference.cs 의 참조 구현(원본 소스에서 WinForms/DevComponents
// 의존성만 제거)을 실제 ConfigurationManager 로 저장/재로드하여,
// Setting.config XML 의 구조와 값 변환을 macOS 에서 그대로 재현한다.
//
// 출력 JSON 은 Rust `wz-config` 크레이트의 `ConfigDocument::to_json` 과
// 같은 모양이어야 한다(테스트에서 serde_json::Value 로 비교):
//   - ConfigItem<T> 는 값으로 펼친다 (기본값 포함)
//   - 열거형은 이름 문자열, Color 는 "#AARRGGBB"(Empty 는 null)
//   - float 는 .NET "R" 서식의 문자열 (1.0 -> "1")
//   - int? 는 null 가능
//   - 컬렉션은 배열

using System.Collections;
using System.Configuration;
using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using HC = WzComparerR2Harness.Config;

static class ConfigHarness
{
    static readonly string[] SectionOrder =
    {
        "WcR2",
        "WcR2.CharaSim",
        "WcR2.CustomCSS",
        "WcR2.ImageHandler",
        "WcR2.UIState",
        "WcR2.MapRender",
        "WcR2.LuaConsole",
    };

    public static void Run(string[] args)
    {
        if (args.Length < 2)
        {
            Console.Error.WriteLine("usage: config <defaults|write|read|roundtrip> <path> [out]");
            return;
        }

        switch (args[1])
        {
            case "defaults":
                Generate(args[2], sample: false);
                break;
            case "write":
                Generate(args[2], sample: true);
                break;
            case "read":
                ReadFile(args[2]);
                break;
            case "roundtrip":
                Roundtrip(args[2], args[3]);
                break;
            default:
                Console.Error.WriteLine("unknown config subcommand: " + args[1]);
                break;
        }
    }

    static void Generate(string path, bool sample)
    {
        path = Path.GetFullPath(path);
        if (File.Exists(path)) File.Delete(path);
        HC.ConfigManager.SetPath(path);
        HC.ConfigManager.RegisterAllSection(typeof(ConfigHarness).Assembly);
        if (sample) ApplySampleValues();
        HC.ConfigManager.Save();

        // 저장된 파일을 다시 열어 읽은 값을 출력한다 — C# 측 round-trip 증거.
        HC.ConfigManager.SetPath(path);
        var model = new Dictionary<string, object>();
        foreach (var name in SectionOrder)
        {
            var section = HC.ConfigManager.ConfigFile.GetSection(name);
            if (section == null)
            {
                model[name] = null;
                continue;
            }
            model[name] = Flatten(section);
        }
        Console.WriteLine(JsonSerializer.Serialize(model));
    }

    static void ReadFile(string path)
    {
        string normalized = NormalizeTypes(path);
        HC.ConfigManager.SetPath(normalized);
        var model = new Dictionary<string, object>();
        foreach (var name in SectionOrder)
        {
            var section = HC.ConfigManager.ConfigFile.GetSection(name);
            model[name] = section == null ? null : Flatten(section);
        }
        Console.WriteLine(JsonSerializer.Serialize(model));
        if (normalized != path) File.Delete(normalized);
    }

    static void Roundtrip(string input, string output)
    {
        string normalized = NormalizeTypes(input);
        if (normalized == input)
        {
            normalized = Path.Combine(Path.GetTempPath(), "wzcfg_" + Guid.NewGuid().ToString("N") + ".config");
            File.Copy(input, normalized, overwrite: true);
        }
        HC.ConfigManager.SetPath(normalized);
        // 모든 섹션을 한 번 읽어 값 모델을 확정한 뒤 그대로 저장한다.
        foreach (var name in SectionOrder) _ = HC.ConfigManager.ConfigFile.GetSection(name);
        HC.ConfigManager.Save();

        // Save 는 normalized 경로에 쓰므로 출력 경로로 복사한다.
        File.Copy(normalized, Path.GetFullPath(output), overwrite: true);
        HC.ConfigManager.SetPath(Path.GetFullPath(output));
        var model = new Dictionary<string, object>();
        foreach (var name in SectionOrder)
        {
            var section = HC.ConfigManager.ConfigFile.GetSection(name);
            model[name] = section == null ? null : Flatten(section);
        }
        Console.WriteLine(JsonSerializer.Serialize(model));
        if (normalized != input) File.Delete(normalized);
    }

    // 실제 WzComparerR2 가 만든 Setting.config 의 configSections 타입 이름을
    // 이 하네스의 참조 구현 타입으로 바꾼 임시 파일을 만든다.
    static string NormalizeTypes(string path)
    {
        string text = File.ReadAllText(path);
        string rewritten = Regex.Replace(text,
            "type=\"WzComparerR2(?:\\.MapRender|\\.LuaConsole)?\\.Config\\.([A-Za-z0-9_]+), [^\"]+\"",
            "type=\"WzComparerR2Harness.Config.$1, WorldMapHarness\"");
        if (rewritten == text) return path;
        string tmp = Path.Combine(Path.GetTempPath(), "wzcfg_" + Guid.NewGuid().ToString("N") + ".config");
        File.WriteAllText(tmp, rewritten);
        return tmp;
    }

    static void ApplySampleValues()
    {
        var wcr2 = (HC.WcR2Config)HC.ConfigManager.ConfigFile.GetSection("WcR2");
        wcr2.MainStyle = HC.EStyle.Office2013;
        wcr2.MainStyleColor = System.Drawing.Color.FromArgb(255, 1, 2, 3);
        wcr2.ComparerOutputFolder = "C:\\출력 <&> \"x\"\n둘째줄\ttab";
        wcr2.SortWzOnOpened = false;
        wcr2.SortWzByImgID = true;
        wcr2.WzEncoding = 949;
        wcr2.AutoDetectExtFiles = false;
        wcr2.ImgCheckDisabled = true;
        wcr2.NexonOpenAPIKey = "key-한글-<>&";
        wcr2.PreferredLanguage = "ko-KR";
        wcr2.RecentDocuments.Add("a<b&c>.wz");
        wcr2.RecentDocuments.Add("둘째 파일.wz");
        var docHash = Guid.Parse("11111111-2222-3333-4444-555555555555");
        var docHash2 = Guid.Parse("66666666-7777-8888-9999-aaaaaaaaaaaa");
        wcr2.RecentDocuments.GetItem(0).Hash = docHash;
        wcr2.RecentDocuments.GetItem(1).Hash = docHash2;

        var p1 = new HC.PatcherSetting("srv1", "http://patch/{0}.patch", 2)
        {
            Versions = new[] { 100, 101 },
            Version0 = 99,
        };
        var p2 = new HC.PatcherSetting("srv2", "https://x/{0}/{1}", 2)
        {
            Versions = new[] { 7, 8 },
        };
        wcr2.PatcherSettings.Add(p1);
        wcr2.PatcherSettings.Add(p2);

        var cs = (HC.CharaSimConfig)HC.ConfigManager.ConfigFile.GetSection("WcR2.CharaSim");
        cs.SelectedFontIndex = 3;
        cs.AutoQuickView = true;
        cs.Skill.ShowID = false;
        cs.Skill.ShowProperties = false;
        cs.Skill.DefaultLevel = HC.DefaultLevel.LevelMaxWithCO;
        cs.Skill.IntervalLevel = 5;
        cs.Skill.SkillLevelViewMode = 2;
        cs.Gear.ShowMedalTag = true;
        cs.Gear.MaxStar25 = true;
        cs.Item.CosmeticHairColor = 12345;
        cs.Item.ShowPurchasePrice = false;
        cs.Recipe.ShowID = false;
        cs.Map.ShowMiniMap = false;
        cs.Mob.ShowID = false;
        cs.Npc.ShowAllIllustAtOnce = true;
        cs.Npc.ShowNpcQuotes = false;
        cs.Quest.DefaultState = 2;
        cs.Quest.ShowAllStates = true;
        cs.Misc.PreferredStringCopyMethod = 2;
        cs.Misc.Enable22AniStyle = false;
        cs.DamageSkin.UseMiniSize = true;
        cs.DamageSkin.DamageSkinNumber = 9876543210L;

        var css = (HC.CustomCSSConfig)HC.ConfigManager.ConfigFile.GetSection("WcR2.CustomCSS");
        css.BackgroundColor = System.Drawing.Color.FromArgb(255, 1, 2, 3);
        css.NormalTextColor = System.Drawing.Color.FromName("LightGoldenrodYellow");
        css.HyperlinkColor = System.Drawing.Color.FromArgb(128, 255, 0, 0);

        var ih = (HC.ImageHandlerConfig)HC.ConfigManager.ConfigFile.GetSection("WcR2.ImageHandler");
        ih.AutoSavePictureFolder = "D:\\스크린샷";
        ih.AutoSaveEnabled = true;
        ih.SavePngFramesEnabled = true;
        ih.GifEncoder = 2;
        ih.BackgroundType = HC.ImageBackgroundType.Mosaic;
        ih.BackgroundColor = System.Drawing.Color.FromArgb(255, 255, 255);
        ih.MinMixedAlpha = 30;
        ih.MinDelay = 10;
        ih.MosaicInfo.Color0 = System.Drawing.Color.FromName("DimGray");
        ih.MosaicInfo.Color1 = System.Drawing.Color.FromArgb(255, 1, 2, 3);
        ih.MosaicInfo.BlockSize = 8;
        ih.ImageNameMethod = HC.ImageNameMethod.PathToWz;
        ih.PaletteOptimized = true;
        ih.OverlayRectAlpha = 100;
        ih.FFmpegBinPath = "/usr/local/bin/ffmpeg";
        ih.FFmpegArgument = "-y -i {0}";
        ih.FFmpegOutputFileExtension = "mp4";

        var ui = (HC.UIStateConfig)HC.ConfigManager.ConfigFile.GetSection("WcR2.UIState");
        ui.WindowState = 2;
        ui.WindowWidth = 1280;
        ui.WindowHeight = 720;
        ui.RibbonExpanded = true;
        ui.SelectedRibbonTabIndex = 4;
        ui.SplitterPosition1 = 300;
        ui.SplitterPosition2 = 900;
        ui.ColumnWidth3 = 31;
        ui.ColumnWidth4 = 32;
        ui.ColumnWidth5 = 33;
        ui.ColumnWidth6 = 34;
        ui.ColumnWidth7 = 35;
        ui.ColumnWidth8 = 36;
        ui.ColumnWidth9 = 37;
        ui.BarLayout = "layout<&>";

        var mr = (HC.MapRenderConfig)HC.ConfigManager.ConfigFile.GetSection("WcR2.MapRender");
        mr.Volume = 0.5f;
        mr.MuteOnLeaveFocus = false;
        mr.DefaultFontIndex = 2;
        mr.ClipMapRegion = false;
        mr.UseD2dRenderer = true;
        mr.TopBarVisible = false;
        mr.MinimapCameraRegionVisible = true;
        mr.WorldMapUseImageNameAsInfoName = true;
        mr.ScreenshotBackgroundColor = "#010203";
        mr.ForceCaptureWithResolution = true;
        mr.ShowFootholdBoundary = true;
        mr.EnableMobMovement = false;

        var lua = (HC.LuaConsoleConfig)HC.ConfigManager.ConfigFile.GetSection("WcR2.LuaConsole");
        lua.RecentDocuments.Add("script.lua");
        lua.RecentDocuments.GetItem(0).Hash = Guid.Parse("bbbbbbbb-cccc-dddd-eeee-ffffffffffff");
    }

    // ── 값 모델 → JSON ─────────────────────────────────────────────────
    static object Flatten(ConfigurationElement element)
    {
        var obj = new Dictionary<string, object>();
        foreach (PropertyInformation prop in element.ElementInformation.Properties)
        {
            obj[prop.Name] = FlattenValue(prop.Value, prop.Type);
        }
        return obj;
    }

    static object FlattenValue(object value, Type declared)
    {
        if (value == null) return null;

        // ConfigItem<T> 는 내부 값을 그대로 펼친다.
        if (declared.IsGenericType && declared.GetGenericTypeDefinition() == typeof(HC.ConfigItem<>))
        {
            var pi = ((ConfigurationElement)value).ElementInformation.Properties["value"];
            return FlattenScalar(pi.Value, pi.Type);
        }

        if (value is ConfigurationElementCollection collection)
        {
            var list = new List<object>();
            foreach (object child in (IEnumerable)collection)
                list.Add(Flatten((ConfigurationElement)child));
            return list;
        }

        if (value is ConfigurationElement nested) return Flatten(nested);

        return FlattenScalar(value, declared);
    }

    static object FlattenScalar(object value, Type declared)
    {
        if (value == null) return null;
        if (declared == typeof(bool)) return (bool)value;
        if (declared == typeof(int)) return (int)value;
        if (declared == typeof(long)) return (long)value;
        if (declared == typeof(float)) return ((float)value).ToString("R", CultureInfo.InvariantCulture);
        if (declared == typeof(string)) return (string)value;
        if (declared == typeof(int?)) return ((int?)value).Value;
        if (declared == typeof(System.Drawing.Color))
        {
            var c = (System.Drawing.Color)value;
            return c.IsEmpty ? null : "#" + c.ToArgb().ToString("X8", CultureInfo.InvariantCulture);
        }
        if (declared == typeof(Guid)) return ((Guid)value).ToString("D");
        if (declared == typeof(int[]))
        {
            var array = (int[])value;
            return array.Select(v => (object)v).ToList();
        }
        if (declared.IsEnum) return value.ToString();
        return Convert.ToString(value, CultureInfo.InvariantCulture);
    }
}
