using System.Text.Json;
using System.IO.Compression;
using System.Security.Cryptography;
using WzComparerR2.WzLib;
using WzComparerR2.Common;
using WzComparerR2.CharaSim;
using System.Globalization;
using System.Reflection;
using System.Text;

class Program
{
    static Wz_Node N(string name, object value = null)
    {
        var n = new Wz_Node(name);
        n.Value = value;
        return n;
    }
    internal static Wz_Node Build(JsonElement e)
    {
        var n = N(e.GetProperty("name").GetString());
        if (e.TryGetProperty("value", out var v))
        {
            if (v.TryGetProperty("Str", out var s)) n.Value = s.GetString();
            else if (v.TryGetProperty("Int", out var i)) n.Value = i.GetInt32();
            else if (v.TryGetProperty("Long", out var l)) n.Value = l.GetInt64();
            else if (v.TryGetProperty("Float", out var f)) n.Value = (float)f.GetDouble();
            else if (v.TryGetProperty("Vector", out var vec))
                n.Value = new Wz_Vector(vec[0].GetInt32(), vec[1].GetInt32());
            else if (v.TryGetProperty("Uol", out var uol)) n.Value = new Wz_Uol(uol.GetString());
            else if (v.TryGetProperty("Png", out var pngSpec))
            {
                // 2D 캔버스. 픽셀 데이터는 없다 (`ExtractPng` 를 부르지 않는다).
                int w = pngSpec[0].GetInt32(), h = pngSpec[1].GetInt32();
                n.Value = new Wz_Png(w, h, 0, (Wz_TextureFormat)1, 0, 0, 0, 0, null);
            }
        }
        if (e.TryGetProperty("children", out var children))
            foreach (var c in children.EnumerateArray()) n.Nodes.Add(Build(c));
        return n;
    }
    static int IntNode(Wz_Node n, string name, int def = 0)
    {
        var c = n?.Nodes[name];
        if (c?.Value == null) return def;
        return Convert.ToInt32(c.Value);
    }
    static object LoadQuest(Wz_Node node)
    {
        var open = new List<int>();
        var close = new List<int>();
        for (int i = 0; ; i++)
        {
            var sub = node.Nodes["openMap"]?.Nodes[i.ToString()];
            if (sub == null) break;
            open.Add(Convert.ToInt32(sub.Value));
        }
        for (int i = 0; ; i++)
        {
            var sub = node.Nodes["closeMap"]?.Nodes[i.ToString()];
            if (sub == null) break;
            close.Add(Convert.ToInt32(sub.Value));
        }
        return new {
            name = node.Text,
            open_maps = open,
            close_maps = close,
            is_default = IntNode(node, "default") != 0,
            quest = IntNode(node, "quest"),
            state = IntNode(node, "state"),
        };
    }
    static object LoadFog(Wz_Node node) => new {
        name = node.Text,
        quest = IntNode(node, "quest"),
        state = IntNode(node, "qState"),
    };
    static void Fixture(string path)
    {
        var root = Build(JsonDocument.Parse(File.ReadAllText(path)).RootElement);
        var quests = new List<object>();
        var ql = root.Nodes["QuestLimit"];
        if (ql != null)
        {
            if (ql.Nodes["default"] != null) quests.Add(LoadQuest(ql.Nodes["default"]));
            for (int i = 0; ; i++)
            {
                var q = ql.Nodes[i.ToString()];
                if (q == null) break;
                quests.Add(LoadQuest(q));
            }
        }
        var fogs = new List<object>();
        var fog = root.Nodes["Fog"];
        if (fog != null)
            for (int i = 0; ; i++)
            {
                var f = fog.Nodes[i.ToString()];
                if (f == null) break;
                fogs.Add(LoadFog(f));
            }
        var spots = new List<object>();
        var ml = root.Nodes["MapList"];
        if (ml != null)
        {
            var indices = ml.Nodes.Select(n => int.TryParse(n.Text, out var x) ? x : -1)
                .Where(x => x >= 0).OrderBy(x => x);
            foreach (var i in indices)
            {
                var s = ml.Nodes[i.ToString()];
                var pos = s.Nodes["spot"]?.Value as Wz_Vector;
                var mapNos = new List<int>();
                var mn = s.Nodes["mapNo"];
                if (mn != null)
                    for (int j = 0; ; j++)
                    {
                        var c = mn.Nodes[j.ToString()];
                        if (c == null) break;
                        mapNos.Add(Convert.ToInt32(c.Value));
                    }
                spots.Add(new {
                    x = pos?.X ?? 0, y = pos?.Y ?? 0,
                    type = IntNode(s, "type"), map_nos = mapNos,
                });
            }
        }
        var display = root.Nodes["info"]?.Nodes["WorldMap"]?.Value as string ?? "WorldMapFixture";
        Console.WriteLine(JsonSerializer.Serialize(new { display_name = display, quests, fogs, spots },
            new JsonSerializerOptions { WriteIndented = true }));
    }
    static void CalcExpr(string expr, string argText)
    {
        var args = argText.Length == 0
            ? Array.Empty<decimal>()
            : argText.Split(',').Select(s => decimal.Parse(s.Trim(), CultureInfo.InvariantCulture)).ToArray();
        object result;
        try
        {
            decimal value = WzComparerR2.Calculator.Parse(expr, args);
            result = new
            {
                expr,
                args = args.Select(a => a.ToString(CultureInfo.InvariantCulture)).ToArray(),
                ok = true,
                value = value.ToString(CultureInfo.InvariantCulture),
                asDouble = (double)value,
            };
        }
        catch (Exception ex)
        {
            result = new
            {
                expr,
                args = args.Select(a => a.ToString(CultureInfo.InvariantCulture)).ToArray(),
                ok = false,
                exception = ex.GetType().Name,
                message = ex.Message,
            };
        }
        Console.WriteLine(JsonSerializer.Serialize(result));
    }

    static void DiffData()
    {
        var cases = new List<object>();
        void Add(string name, object a, object b)
        {
            var results = new Dictionary<string, object>();
            foreach (var mode in new[]
            {
                WzComparerR2.Comparer.WzPngComparison.SizeOnly,
                WzComparerR2.Comparer.WzPngComparison.SizeAndDataLength,
                WzComparerR2.Comparer.WzPngComparison.Pixel,
            })
            {
                var comparer = new WzComparerR2.Comparer.WzFileComparer { PngComparison = mode };
                try
                {
                    results[mode.ToString()] = comparer.CompareData(a, b);
                }
                catch (Exception ex)
                {
                    // 합성 Wz_Png 는 WzImage 가 없어 Pixel 모드의 GetRawData 가 실패한다.
                    results[mode.ToString()] = null;
                }
            }
            cases.Add(new { name, results });
        }

        Wz_Png Png(int w, int h, int len, int fmt, int scale, int pages = 1, uint off = 0)
            => new Wz_Png(w, h, len, (Wz_TextureFormat)fmt, scale, pages, 0, off, null);

        // PNG: 기본값 SizeAndDataLength 는 offset/format/scale/pages 를 무시한다.
        Add("png_flags_only", Png(10, 20, 100, 1, 0), Png(10, 20, 100, 2, 1, 2, 999));
        Add("png_size_diff", Png(10, 20, 100, 1, 0), Png(11, 20, 100, 1, 0));
        Add("png_len_diff", Png(10, 20, 100, 1, 0), Png(10, 20, 101, 1, 0));
        Add("png_format_diff", Png(10, 20, 100, 1, 0), Png(10, 20, 100, 2, 0));
        Add("png_scale_diff", Png(10, 20, 100, 1, 0), Png(10, 20, 100, 1, 1));

        // 스칼라/문자열/UOL/벡터.
        Add("str_same", "abc", "abc");
        Add("str_diff", "abc", "abd");
        Add("int_same", 7, 7);
        Add("int_diff", 7, 8);
        Add("int_vs_str", 7, "7");
        Add("vector_same", new Wz_Vector(1, 2), new Wz_Vector(1, 2));
        Add("vector_diff", new Wz_Vector(1, 2), new Wz_Vector(2, 1));
        Add("uol_same", new Wz_Uol("a/b"), new Wz_Uol("a/b"));
        Add("uol_diff", new Wz_Uol("a/b"), new Wz_Uol("a/c"));

        // 사운드는 offset 을 무시하고 ms/dataLength 만 본다.
        Add("sound_same", new Wz_Sound(0, 1600, 500, null, null), new Wz_Sound(9999, 1600, 500, null, null));
        Add("sound_ms_diff", new Wz_Sound(0, 1600, 500, null, null), new Wz_Sound(0, 1600, 501, null, null));
        Add("sound_len_diff", new Wz_Sound(0, 1600, 500, null, null), new Wz_Sound(0, 1601, 500, null, null));

        // Convex 는 점 개수 + 좌표.
        Add("convex_same",
            new Wz_Convex(new[] { new Wz_Vector(1, 2), new Wz_Vector(3, 4) }),
            new Wz_Convex(new[] { new Wz_Vector(1, 2), new Wz_Vector(3, 4) }));
        Add("convex_diff",
            new Wz_Convex(new[] { new Wz_Vector(1, 2), new Wz_Vector(3, 4) }),
            new Wz_Convex(new[] { new Wz_Vector(1, 2), new Wz_Vector(3, 5) }));
        Add("convex_len_diff",
            new Wz_Convex(new[] { new Wz_Vector(1, 2) }),
            new Wz_Convex(new[] { new Wz_Vector(1, 2), new Wz_Vector(3, 4) }));

        // RawData/Video 는 length 만, offset 은 무시.
        Add("raw_same", new Wz_RawData(0, 64, null), new Wz_RawData(9999, 64, null));
        Add("raw_len_diff", new Wz_RawData(0, 64, null), new Wz_RawData(0, 65, null));
        Add("video_same", new Wz_Video(0, 128, null), new Wz_Video(9999, 128, null));
        Add("video_len_diff", new Wz_Video(0, 128, null), new Wz_Video(0, 129, null));

        // null 조합.
        Add("null_null", null, null);
        Add("null_str", null, "x");

        Console.WriteLine(JsonSerializer.Serialize(cases));
    }

    sealed class CanvasInfo
    {
        public string Image;
        public long ImageOffset;
        public string IndexPath;
        public Wz_Png Png;
        public byte[] Raw;
        public string Meta => $"{Png.Width},{Png.Height},{(int)Png.Format},{Png.Scale}";
    }

    sealed class MemMapleFile : IMapleStoryFile
    {
        public Wz_Structure WzStructure => null;
        public Stream FileStream { get; }
        public object ReadLock { get; } = new object();
        public MemMapleFile(byte[] data) => FileStream = new MemoryStream(data, false);
        public void Dispose() => FileStream.Dispose();
    }

    // 같은 입력 길이 → 같은 zlib(stored) 길이. data_len 충돌 케이스를
    // 결정적으로 만들기 위해 NoCompression 을 쓴다.
    static byte[] ZlibStored(byte[] raw)
    {
        using var ms = new MemoryStream();
        using (var z = new ZLibStream(ms, CompressionLevel.NoCompression, true))
            z.Write(raw, 0, raw.Length);
        var data = ms.ToArray();
        // 원본 `Wz_Png.UnsafeOpenRead` 는 **정확히 78 9C** 일 때만 평문 zlib
        // 경로를 탄다. FLEVEL 비트만 다르므로 헤더 2바이트를 78 9C 로 맞춘다.
        data[0] = 0x78;
        data[1] = 0x9C;
        return data;
    }

    // 실제 바이트가 아닌 합성 캔버스. Wz_Png 가 WzImage 를 통해 페이로드를
    // 읽는 경로를 그대로 타도록 메모리 파일 위에 이미지를 만든다.
    static Wz_Png CraftedPng(byte[] zlib, int w, int h, int fmt, int scale, int pages = 1)
    {
        const int pad = 16;
        // Wz_Png.Offset 은 **플래그 바이트**를 가리키고, 그 다음부터 zlib 다.
        var bytes = new byte[pad + 1 + zlib.Length];
        Array.Copy(zlib, 0, bytes, pad + 1, zlib.Length);
        var file = new MemMapleFile(bytes);
        var img = new Wz_Image("crafted", bytes.Length, 0, 0, 0, file) { Offset = 0 };
        return new Wz_Png(w, h, 1 + zlib.Length, (Wz_TextureFormat)fmt, scale, pages, 0, pad, img);
    }

    static object CanvasDesc(CanvasInfo c) => new
    {
        image = c.Image,
        image_offset = c.ImageOffset,
        index_path = c.IndexPath,
        width = c.Png.Width,
        height = c.Png.Height,
        format = (int)c.Png.Format,
        scale = c.Png.Scale,
        pages = c.Png.Pages,
        data_len = c.Png.DataLength,
    };

    static void DiffDataPixel(string path)
    {
        var st = new Wz_Structure();
        st.Load(path);
        var canvases = new List<CanvasInfo>();

        const int CanvasCap = 2000;
        // 한 이미지에 작은 캔버스가 수천 개인 경우가 있어, 이미지별로도
        // 표본을 제한해 여러 이미지의 다양한 크기를 모은다.
        const int PerImageCap = 250;
        int imageCount = 0;
        void WalkImage(Wz_Node node, string prefix, Wz_Image img)
        {
            for (int i = 0; i < node.Nodes.Count
                && canvases.Count < CanvasCap && imageCount < PerImageCap; i++)
            {
                var child = node.Nodes[i];
                string p = prefix.Length == 0 ? i.ToString() : prefix + "/" + i.ToString();
                if (child.Value is Wz_Png png)
                {
                    try
                    {
                        var raw = png.GetRawData();
                        canvases.Add(new CanvasInfo
                        {
                            Image = img.Name,
                            ImageOffset = img.Offset,
                            IndexPath = p,
                            Png = png,
                            Raw = raw,
                        });
                        imageCount++;
                    }
                    catch
                    {
                        // 청크 암호화 등 이식되지 않은 페이로드는 건너뛴다.
                    }
                }
                WalkImage(child, p, img);
            }
        }

        void Collect(Wz_Node node)
        {
            if (canvases.Count >= CanvasCap) return;
            if (node.Value is Wz_Image img)
            {
                if (!img.TryExtract()) return;
                imageCount = 0;
                WalkImage(img.Node, "", img);
                return;
            }
            foreach (Wz_Node c in node.Nodes) Collect(c);
        }
        Collect(st.WzNode);

        var cases = new List<object>();
        void AddPair(string name, CanvasInfo a, CanvasInfo b, object oldDesc = null, object newDesc = null)
        {
            var results = new Dictionary<string, object>();
            foreach (var mode in new[]
            {
                WzComparerR2.Comparer.WzPngComparison.SizeOnly,
                WzComparerR2.Comparer.WzPngComparison.SizeAndDataLength,
                WzComparerR2.Comparer.WzPngComparison.Pixel,
            })
            {
                var comparer = new WzComparerR2.Comparer.WzFileComparer { PngComparison = mode };
                try { results[mode.ToString()] = comparer.CompareData(a.Png, b.Png); }
                catch { results[mode.ToString()] = null; }
            }
            cases.Add(new
            {
                name,
                old = oldDesc ?? CanvasDesc(a),
                @new = newDesc ?? CanvasDesc(b),
                results,
            });
        }

        if (canvases.Count == 0)
        {
            Console.WriteLine(JsonSerializer.Serialize(new { error = "no canvases", path }));
            return;
        }

        // 1) 같은 캔버스 vs 자기 자신.
        AddPair("real_pixel_self", canvases[0], canvases[0]);

        // 크기(width/height) 가 다른 쌍.
        var sizeDiff = canvases.FirstOrDefault(a =>
            a.Png.Width != canvases[0].Png.Width || a.Png.Height != canvases[0].Png.Height);
        if (sizeDiff != null) AddPair("real_pixel_size_diff", canvases[0], sizeDiff);

        var groups = canvases.GroupBy(c => c.Meta).ToList();

        // 2) 메타데이터 동일 + 픽셀 다름.
        foreach (var g in groups)
        {
            var list = g.ToList();
            bool found = false;
            for (int i = 0; i < list.Count && !found; i++)
                for (int j = i + 1; j < list.Count && !found; j++)
                    if (!list[i].Raw.AsSpan().SequenceEqual(list[j].Raw))
                    {
                        AddPair("real_pixel_diff", list[i], list[j]);
                        found = true;
                    }
            if (found) break;
        }

        // 3) 메타데이터 동일 + data_len 동일 + 픽셀 다름.
        bool haveDataLenSame = false;
        foreach (var g in groups)
        {
            var list = g.ToList();
            bool found = false;
            for (int i = 0; i < list.Count && !found; i++)
                for (int j = i + 1; j < list.Count && !found; j++)
                    if (list[i].Png.DataLength == list[j].Png.DataLength
                        && !list[i].Raw.AsSpan().SequenceEqual(list[j].Raw))
                    {
                        AddPair("real_pixel_data_len_same", list[i], list[j]);
                        found = true;
                        haveDataLenSame = true;
                    }
            if (found) break;
        }

        // 4) 메타데이터 동일 + 픽셀 동일(중복 스프라이트) → true.
        foreach (var g in groups)
        {
            var list = g.ToList();
            bool found = false;
            for (int i = 0; i < list.Count && !found; i++)
                for (int j = i + 1; j < list.Count && !found; j++)
                    if (list[i].Raw.AsSpan().SequenceEqual(list[j].Raw)
                        && list[i].Png.Offset != list[j].Png.Offset)
                    {
                        AddPair("real_pixel_duplicate_equal", list[i], list[j]);
                        found = true;
                    }
            if (found) break;
        }

        // 5) 자연 쌍이 없으면 합성으로 data_len 동일/픽셀 다름을 보장한다.
        if (!haveDataLenSame)
        {
            // 2x2 ARGB8888 = 16바이트.
            var rawA = new byte[16];
            var rawB = new byte[16];
            rawA[0] = 0x11;
            rawB[0] = 0x22;
            var payA = ZlibStored(rawA);
            var payB = ZlibStored(rawB);
            if (payA.Length != payB.Length)
                throw new Exception($"합성 payload 길이 불일치: {payA.Length} vs {payB.Length}");
            var a = CraftedPng(payA, 2, 2, 2, 0);
            var b = CraftedPng(payB, 2, 2, 2, 0);
            var results = new Dictionary<string, object>();
            foreach (var mode in new[]
            {
                WzComparerR2.Comparer.WzPngComparison.SizeOnly,
                WzComparerR2.Comparer.WzPngComparison.SizeAndDataLength,
                WzComparerR2.Comparer.WzPngComparison.Pixel,
            })
            {
                var comparer = new WzComparerR2.Comparer.WzFileComparer { PngComparison = mode };
                try { results[mode.ToString()] = comparer.CompareData(a, b); }
                catch (Exception ex)
                {
                    Console.Error.WriteLine($"[synthetic/{mode}] {ex.Message}");
                    results[mode.ToString()] = null;
                }
            }
            cases.Add(new
            {
                name = "synthetic_pixel_data_len_same",
                old = new
                {
                    synthetic = true,
                    width = 2,
                    height = 2,
                    format = 2,
                    scale = 0,
                    pages = 1,
                    data_len = payA.Length,
                    payload_hex = Convert.ToHexString(payA),
                },
                @new = new
                {
                    synthetic = true,
                    width = 2,
                    height = 2,
                    format = 2,
                    scale = 0,
                    pages = 1,
                    data_len = payB.Length,
                    payload_hex = Convert.ToHexString(payB),
                },
                results,
            });
        }

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            path,
            canvas_count = canvases.Count,
            cases,
        }));
    }

    static void Commodities(string etcPath)
    {
        var st = new Wz_Structure();
        st.Load(etcPath);
        var root = FindImage(st, "Commodity.img");
        var rows = new List<object>();
        if (root != null)
        {
            foreach (Wz_Node node in root.Nodes)
            {
                if (!int.TryParse(node.Text, out _)) continue;
                var c = Commodity.CreateFromNode(node);
                if (c == null) continue;
                rows.Add(new
                {
                    SN = c.SN,
                    ItemId = c.ItemId,
                    Count = c.Count,
                    Price = c.Price,
                    Bonus = c.Bonus,
                    Period = c.Period,
                    Priority = c.Priority,
                    ReqPOP = c.ReqPOP,
                    ReqLEV = c.ReqLEV,
                    Gender = c.Gender,
                    OnSale = c.OnSale,
                    Class = c.Class,
                    Limit = c.Limit,
                    LimitMax = c.LimitMax,
                    LimitQuestID = c.LimitQuestID,
                    gameWorld = c.gameWorld,
                    gameWorlds = c.gameWorlds,
                    originalPrice = c.originalPrice,
                    discount = c.discount,
                    PbCash = c.PbCash,
                    PbPoint = c.PbPoint,
                    PbGift = c.PbGift,
                    Refundable = c.Refundable,
                    WebShop = c.WebShop,
                    termStart = c.termStart,
                    termEnd = c.termEnd,
                    PriceInfo = new
                    {
                        c.PriceInfo.Count,
                        c.PriceInfo.Price,
                        c.PriceInfo.Meso,
                        c.PriceInfo.Reboot,
                    },
                });
            }
        }
        Console.WriteLine(JsonSerializer.Serialize(rows));
    }

    static void ExclusiveEquips(string etcPath)
    {
        var st = new Wz_Structure();
        st.Load(etcPath);
        var root = FindImage(st, "ExclusiveEquip.img");
        var rows = new List<object>();
        if (root != null)
        {
            foreach (Wz_Node node in root.Nodes)
            {
                if (!int.TryParse(node.Text, out int id)) continue;
                var equip = ExclusiveEquip.CreateFromNode(node);
                if (equip == null) continue;
                rows.Add(new object[]
                {
                    id,
                    new { info = equip.Info, items = equip.Items, msg = equip.Msg },
                });
            }
        }
        Console.WriteLine(JsonSerializer.Serialize(rows));
    }

    static bool IconNodeHasPng(Wz_Node node)
    {
        // macOS 에서는 System.Drawing.Bitmap 생성이 불가능하므로
        // `BitmapOrigin.CreateFromNode` 대신 **같은 해석 경로**만 따라가
        // PNG 값이 있는지 확인한다 (ExtractPng 생략).
        node = node.HandleFullUol(null, null);
        if (node == null) return false;
        var linkNode = node.GetLinkedSourceNode(null, null);
        var png = linkNode?.GetValue<Wz_Png>() ?? node.Value as Wz_Png;
        return png != null;
    }

    static void CashPackages(string itemPath, string etcPath)
    {
        var ist = new Wz_Structure();
        ist.Load(itemPath);
        var itemRoot = FindImage(ist, "0910.img");
        var est = new Wz_Structure();
        est.Load(etcPath);
        var cashRoot = FindImage(est, "CashPackage.img");
        var rows = new List<object>();
        if (itemRoot != null)
        {
            foreach (Wz_Node node in itemRoot.Nodes)
            {
                if (!int.TryParse(node.Text, out int id)) continue;
                var cashNode = cashRoot?.Nodes[id.ToString()];
                var sn = new List<int>();
                if (cashNode?.Nodes["SN"] != null)
                {
                    foreach (Wz_Node sub in cashNode.Nodes["SN"].Nodes)
                    {
                        sn.Add(Convert.ToInt32(sub.Value));
                    }
                }
                string name = null, desc = null;
                int onlyCash = 0;
                bool hasIcon = false;
                foreach (Wz_Node sub in node.Nodes)
                {
                    switch (sub.Text)
                    {
                        case "icon":
                            hasIcon = IconNodeHasPng(sub);
                            break;
                        case "name":
                            name = Convert.ToString(sub.Value);
                            break;
                        case "desc":
                            desc = Convert.ToString(sub.Value);
                            break;
                        case "onlyCash":
                            onlyCash = Convert.ToInt32(sub.Value);
                            break;
                    }
                }
                rows.Add(new
                {
                    ItemID = id,
                    name,
                    desc,
                    onlyCash,
                    SN = sn,
                    has_icon = hasIcon,
                });
            }
        }
        Console.WriteLine(JsonSerializer.Serialize(rows));
    }

    static void CashPackageTooltips(string itemPath, string etcPath, string stringPath)
    {
        var ist = new Wz_Structure(); ist.Load(itemPath);
        var itemRoot = FindImage(ist, "0910.img");
        var est = new Wz_Structure(); est.Load(etcPath);
        var cashRoot = FindImage(est, "CashPackage.img");
        var commodityRoot = FindImage(est, "Commodity.img");
        var str = new Wz_Structure(); str.Load(stringPath);
        var linker = new StringLinker();
        LinkerCompat.Load(linker, str.wz_files[0], null, null);
        CashPackageTooltipReference.Run(itemRoot, cashRoot, commodityRoot, linker);
    }

    static void TooltipHelps(string stringPath)
    {
        var str = new Wz_Structure(); str.Load(stringPath);
        TooltipHelpReference.Run(FindImage(str, "ToolTipHelp.img"));
    }

    static void Real(string path)
    {        var st = new Wz_Structure();
        st.Load(path);
        int images = 0, quest = 0, fog = 0;
        var stack = new Stack<Wz_Node>();
        stack.Push(st.WzNode);
        while (stack.Count > 0)
        {
            var n = stack.Pop();
            if (n.Value is Wz_Image img)
            {
                images++;
                if (img.TryExtract())
                {
                    var s2 = new Stack<Wz_Node>();
                    s2.Push(img.Node);
                    while (s2.Count > 0)
                    {
                        var c = s2.Pop();
                        foreach (Wz_Node ch in c.Nodes)
                        {
                            if (ch.Text == "QuestLimit") quest++;
                            if (ch.Text == "Fog") fog++;
                            s2.Push(ch);
                        }
                    }
                }
            }
            foreach (Wz_Node ch in n.Nodes) stack.Push(ch);
        }
        Console.WriteLine(JsonSerializer.Serialize(new { images, quest, fog }));
    }
    static int CountNodes(Wz_Node n)
    {
        int count = 1;
        foreach (Wz_Node c in n.Nodes) count += CountNodes(c);
        return count;
    }
    static void MapNodes(string path, string imageName)
    {
        var st = new Wz_Structure();
        st.Load(path);
        var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == imageName);
        var img = imgNode?.Value as Wz_Image;
        if (img == null) { Console.WriteLine("{\"error\":\"image not found\"}"); return; }
        img.TryExtract();
        Console.WriteLine(JsonSerializer.Serialize(new { image = imageName, nodes = CountNodes(img.Node) }));
    }
    static void DumpPaths(Wz_Node n, string prefix, List<string> paths)
    {
        paths.Add(prefix);
        foreach (Wz_Node c in n.Nodes)
            DumpPaths(c, prefix + "/" + c.Text, paths);
    }
    static void NodePaths(string path, string imageName)
    {
        var st = new Wz_Structure();
        st.Load(path);
        var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == imageName);
        var img = imgNode?.Value as Wz_Image;
        if (img == null) { Console.WriteLine("{\"error\":\"image not found\"}"); return; }
        img.TryExtract();
        var paths = new List<string>();
        DumpPaths(img.Node, "", paths);
        Console.WriteLine(JsonSerializer.Serialize(paths));
    }
    static string PropLine(string key, long value)
    {
        string sign = value > 0 ? "+" : "";
        return key switch
        {
            "incSTR" => $"STR : {sign}{value}",
            "incDEX" => $"DEX : {sign}{value}",
            "incINT" => $"INT : {sign}{value}",
            "incLUK" => $"LUK : {sign}{value}",
            "incAllStat" or "statR" => $"올스탯 : {sign}{value}",
            "incMHP" => $"최대 HP : {sign}{value}",
            "incMMP" => $"최대 MP : {sign}{value}",
            "incPAD" => $"공격력 : {sign}{value}",
            "incMAD" => $"마력 : {sign}{value}",
            "incPDD" => $"방어력 : {sign}{value}",
            "incMDD" => $"마법방어력 : {sign}{value}",
            "incACC" => $"명중치 : {sign}{value}",
            "incEVA" => $"회피치 : {sign}{value}",
            "incSpeed" => $"이동속도 : {sign}{value}",
            "incJump" => $"점프력 : {sign}{value}",
            "incCraft" => $"손재주 : {sign}{value}",
            "incDAMr" or "damR" => $"데미지 : {sign}{value}%",
            "incCr" => $"크리티컬 확률 : {sign}{value}%",
            "incCDr" => $"크리티컬 데미지 : {sign}{value}%",
            "incBDR" or "bdR" => $"보스 몬스터 공격 시 데미지 +{value}%",
            "incIMDR" or "imdR" => $"몬스터 방어율 무시 : +{value}%",
            "incEXPr" => $"추가 경험치 : {sign}{value}%",
            "tuc" => $"업그레이드 가능 횟수 : {value}",
            "reqLevel" => $"착용 레벨 : {value}",
            "only" when value != 0 => "중복 소지 불가",
            "tradeBlock" when value != 0 => "교환 불가",
            "equipTradeBlock" when value != 0 => "장착 시 교환 불가",
            "accountSharable" when value != 0 => "월드 내 나의 캐릭터 간 이동만 가능",
            "onlyEquip" when value != 0 => "중복 장착 불가",
            "notExtend" when value != 0 => "유효기간 연장 불가",
            "noPotential" when value != 0 => "잠재능력 설정 불가",
            "fixedPotential" when value != 0 => "잠재능력 재설정 불가",
            "superiorEqp" when value != 0 => "아이템 강화 성공시 더욱 높은 효과를 받을 수 있습니다.",
            "blockGoldHammer" when value != 0 => "황금망치 사용 불가",
            "cantRepair" when value != 0 => "수리 불가",
            _ => null,
        };
    }
    static void GearTooltip(string path, string imageName)
    {
        var st = new Wz_Structure();
        st.Load(path);
        var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == imageName);
        var img = imgNode?.Value as Wz_Image;
        if (img == null) { Console.WriteLine("{\"error\":\"image not found\"}"); return; }
        img.TryExtract();
        var info = img.Node.Nodes["info"] ?? img.Node;
        var order = new[] {
            "reqLevel","incSTR","incDEX","incINT","incLUK","incAllStat","statR",
            "incMHP","incMMP","incPAD","incMAD","incPDD","incMDD","incACC","incEVA",
            "incSpeed","incJump","incCraft","incDAMr","incCr","incCDr","incBDR",
            "incIMDR","incEXPr","tuc","only","tradeBlock","equipTradeBlock",
            "accountSharable","onlyEquip","notExtend","noPotential","fixedPotential",
            "superiorEqp","blockGoldHammer","cantRepair"
        };
        var lines = new List<string>();
        foreach (var key in order)
        {
            var c = info.Nodes[key];
            if (c?.Value == null) continue;
            var line = PropLine(key, Convert.ToInt64(c.Value));
            if (line != null) lines.Add(line);
        }
        Console.WriteLine(JsonSerializer.Serialize(lines, new JsonSerializerOptions { WriteIndented = true }));
    }
    static Wz_Node FindImage(Wz_Structure st, string name)
    {
        var stack = new Stack<Wz_Node>();
        stack.Push(st.WzNode);
        while (stack.Count > 0)
        {
            var n = stack.Pop();
            var img = n.Value as Wz_Image;
            if (img != null && img.Name == name && img.TryExtract()) return img.Node;
            foreach (Wz_Node c in n.Nodes) stack.Push(c);
        }
        return null;
    }
    static void SetTooltip(string path, int setId)
    {
        var st = new Wz_Structure(); st.Load(path);
        var root = FindImage(st, "SetItemInfo.img");
        var set = root?.Nodes[setId.ToString()];
        if (set == null) { Console.WriteLine("{\"error\":\"set not found\"}"); return; }
        var effects = new List<object>();
        var effectRoot = set.Nodes["Effect"];
        if (effectRoot != null)
            foreach (Wz_Node e in effectRoot.Nodes)
            {
                var lines = new List<string>();
                foreach (Wz_Node stat in e.Nodes)
                {
                    if (stat.Value == null) continue;
                    var line = PropLine(stat.Text, Convert.ToInt64(stat.Value));
                    if (line != null) lines.Add(line);
                }
                effects.Add(new { count = Convert.ToInt32(e.Text), lines });
            }
        Console.WriteLine(JsonSerializer.Serialize(new {
            name = set.Nodes["setItemName"]?.Value as string,
            complete = Convert.ToInt32(set.Nodes["completeCount"]?.Value ?? 0),
            effects
        }, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void PotentialTooltip(string path, int code, int level)
    {
        var st = new Wz_Structure(); st.Load(path);
        var root = FindImage(st, "ItemOption.img");
        var option = root?.Nodes[$"{code:D6}"]?.Nodes["level"]?.Nodes[level.ToString()];
        if (option == null) { Console.WriteLine("[]"); return; }
        var lines = new List<string>();
        foreach (Wz_Node stat in option.Nodes)
        {
            if (stat.Value == null) continue;
            var line = PropLine(stat.Text, Convert.ToInt64(stat.Value));
            if (line != null) lines.Add(line);
        }
        Console.WriteLine(JsonSerializer.Serialize(lines));
    }
    static string Db2Value(object v)
    {
        if (v == null) return "";
        if (v is Wz_Png p) return $"{p.Width}x{p.Height} format={(int)p.Format} len={p.DataLength}";
        if (v is Wz_Vector vec) return $"{vec.X},{vec.Y}";
        if (v is Wz_Sound snd) return $"sound len={snd.DataLength} duration={snd.Ms}";
        if (v is Wz_Uol uol) return uol.Uol;
        return Convert.ToString(v);
    }
    static string Db2Type(object v)
    {
        if (v == null) return "Directory";
        return v switch
        {
            string => "String",
            int => "Int",
            short => "Short",
            long => "Long",
            uint => "Uint",
            float => "Float",
            double => "Double",
            bool => "Bool",
            Wz_Png => "Canvas",
            Wz_Vector => "Vector",
            Wz_Uol => "UOL",
            Wz_Sound => "Sound",
            _ => v.GetType().Name,
        };
    }
    static void DumpDb2(Wz_Node n, string parent, List<object> rows)
    {
        var path = parent == "" ? n.Text : parent + "/" + n.Text;
        rows.Add(new { path, name = n.Text, node_type = Db2Type(n.Value), value = Db2Value(n.Value), children = n.Nodes.Count });
        foreach (Wz_Node c in n.Nodes) DumpDb2(c, path, rows);
    }
    static void Db2(string path, string imageName)
    {
        var st = new Wz_Structure(); st.Load(path);
        var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == imageName);
        var img = imgNode?.Value as Wz_Image;
        if (img == null) { Console.WriteLine("{\"error\":\"image not found\"}"); return; }
        img.TryExtract();
        var rows = new List<object>();
        DumpDb2(img.Node, "", rows);
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static byte[] PngRgba(Wz_Png p, out int width, out int height)
    {
        width = p.Width; height = p.Height;
        var raw = p.GetRawData();
        if (p.Format == Wz_TextureFormat.ARGB8888)
        {
            var rgba = new byte[width * height * 4];
            for (int i = 0; i < width * height; i++)
            {
                rgba[i*4+0] = raw[i*4+2];
                rgba[i*4+1] = raw[i*4+1];
                rgba[i*4+2] = raw[i*4+0];
                rgba[i*4+3] = raw[i*4+3];
            }
            return rgba;
        }
        // ARGB4444: little-endian ushort, low=ggggbbbb, high=aaaarrrr.
        var out4444 = new byte[width * height * 4];
        for (int i = 0; i < width * height; i++)
        {
            int v = raw[i*2] | (raw[i*2+1] << 8);
            int b = (v & 0xF) * 17;
            int g = ((v >> 4) & 0xF) * 17;
            int r = ((v >> 8) & 0xF) * 17;
            int a = ((v >> 12) & 0xF) * 17;
            out4444[i*4+0] = (byte)r;
            out4444[i*4+1] = (byte)g;
            out4444[i*4+2] = (byte)b;
            out4444[i*4+3] = (byte)a;
        }
        return out4444;
    }
    static void DumpIcons(Wz_Node n, string parent, List<object> rows)
    {
        var path = parent == "" ? n.Text : parent + "/" + n.Text;
        if (n.Value is Wz_Png p && p.ActualScale == 1 && (p.Format == Wz_TextureFormat.ARGB4444 || p.Format == Wz_TextureFormat.ARGB8888))
        {
            var rgba = PngRgba(p, out var w, out var h);
            using var sha = SHA256.Create();
            rows.Add(new { path, width = w, height = h, format = (int)p.Format, sha256 = Convert.ToHexString(sha.ComputeHash(rgba)).ToLowerInvariant() });
        }
        foreach (Wz_Node c in n.Nodes) DumpIcons(c, path, rows);
    }
    static void Icons(string path, string imageName)
    {
        var st = new Wz_Structure(); st.Load(path);
        var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == imageName);
        var img = imgNode?.Value as Wz_Image;
        if (img == null) { Console.WriteLine("{\"error\":\"image not found\"}"); return; }
        img.TryExtract();
        var rows = new List<object>();
        DumpIcons(img.Node, "", rows);
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void ItemGrid(string itemWzPath, string imageName, string stringWzPath)
    {
        var st = new Wz_Structure(); st.Load(itemWzPath);
        var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == imageName);
        var img = imgNode?.Value as Wz_Image;
        if (img == null) { Console.WriteLine("{\"error\":\"image not found\"}"); return; }
        img.TryExtract();

        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        if (!LinkerCompat.Load(linker, str.wz_files[0], null, null))
        {
            Console.WriteLine("{\"error\":\"string linker load failed\"}");
            return;
        }

        var rows = new List<object>();
        foreach (Wz_Node item in img.Node.Nodes)
        {
            int id;
            if (!int.TryParse(item.Text, out id)) continue;
            linker.StringItem.TryGetValue(id, out var sr);
            Wz_Node icon = item.FindNodeByPath("info\\icon");
            rows.Add(new {
                id = item.Text,
                name = string.IsNullOrEmpty(sr?.Name) ? "  " : sr.Name,
                desc = string.IsNullOrEmpty(sr?.Desc) ? "  " : sr.Desc,
                has_icon = icon != null,
            });
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void MapGrid(string mapWzPath, string stringWzPath)
    {
        var st = new Wz_Structure(); st.Load(mapWzPath);
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        if (!LinkerCompat.Load(linker, str.wz_files[0], null, null))
        {
            Console.WriteLine("{\"error\":\"string linker load failed\"}");
            return;
        }
        var rows = new List<object>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            var img = n.Value as Wz_Image;
            if (img == null) continue;
            var id = n.Text.Replace(".img", "");
            if (id.Length == 0 || !id.All(char.IsDigit)) continue;
            int idNum;
            if (!int.TryParse(id, out idNum)) continue;
            linker.StringMap.TryGetValue(idNum, out var sr);
            img.TryExtract();
            var linkNode = img.Node.FindNodeByPath(@"info\link");
            int? link = linkNode?.Value == null ? (int?)null : Convert.ToInt32(linkNode.Value);
            rows.Add(new {
                id,
                street_name = sr?.StreetName ?? "",
                map_name = sr?.MapName ?? "",
                has_minimap = img.Node.FindNodeByPath(@"miniMap\canvas") != null,
                link,
            });
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void MobGrid(string mobWzPath, string stringWzPath)
    {
        var st = new Wz_Structure(); st.Load(mobWzPath);
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        if (!LinkerCompat.Load(linker, str.wz_files[0], null, null))
        {
            Console.WriteLine("{\"error\":\"string linker load failed\"}");
            return;
        }
        var images = new Dictionary<string, Wz_Image>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            if (n.Value is Wz_Image img && n.Text.EndsWith(".img"))
                images[n.Text] = img;
        }
        var rows = new List<object>();
        foreach (var kv in linker.StringMob)
        {
            var id = kv.Key.ToString().PadLeft(7, '0');
            var imageName = id + ".img";
            if (!images.TryGetValue(imageName, out var img)) continue;
            img.TryExtract();
            var node = img.Node;
            var linkNode = node.FindNodeByPath(@"info\link");
            int? link = linkNode?.Value == null ? (int?)null : Convert.ToInt32(linkNode.Value);
            rows.Add(new {
                id,
                name = kv.Value.Name ?? "",
                has_stand = node.Nodes["stand"] != null,
                has_fly = node.Nodes["fly"] != null,
                has_move = node.Nodes["move"] != null,
                has_hit = node.Nodes["hit1"] != null || node.Nodes["hit"] != null,
                has_die = node.Nodes["die1"] != null || node.Nodes["die"] != null,
                has_thumbnail = node.FindNodeByPath(@"info\thumbnail") != null,
                link,
            });
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void SkillGrid(string skillWzPath, string stringWzPath)
    {
        var st = new Wz_Structure(); st.Load(skillWzPath);
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        if (!LinkerCompat.Load(linker, str.wz_files[0], null, null))
        {
            Console.WriteLine("{\"error\":\"string linker load failed\"}");
            return;
        }
        var rows = new List<object>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            var book = n.Text.Replace(".img", "");
            if (book.Length == 0 || !book.All(char.IsDigit)) continue;
            img.TryExtract();
            linker.StringSkill2.TryGetValue(book, out var bookSr);
            rows.Add(new {
                id = book,
                row_type = "book",
                book,
                name = bookSr?["bookName"] ?? "",
                desc = "",
                has_icon = img.Node.FindNodeByPath(@"info\icon") != null,
                has_common = false,
                h_count = 0,
            });
            var skillRoot = img.Node.Nodes["skill"];
            if (skillRoot == null) continue;
            foreach (Wz_Node child in skillRoot.Nodes)
            {
                int id;
                if (!int.TryParse(child.Text, out id)) continue;
                linker.StringSkill.TryGetValue(id, out var sr);
                var ss = sr as StringResultSkill;
                rows.Add(new {
                    id = child.Text,
                    row_type = "skill",
                    book,
                    name = sr?.Name ?? "",
                    desc = sr?.Desc ?? "",
                    has_icon = child.Nodes["icon"] != null,
                    has_common = child.Nodes["common"] != null,
                    h_count = ss?.SkillH.Count ?? 0,
                });
            }
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void NpcGrid(string npcWzPath, string stringWzPath)
    {
        var st = new Wz_Structure(); st.Load(npcWzPath);
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        if (!LinkerCompat.Load(linker, str.wz_files[0], null, null))
        {
            Console.WriteLine("{\"error\":\"string linker load failed\"}");
            return;
        }
        var rows = new List<object>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            var id = n.Text.Replace(".img", "");
            if (id.Length == 0 || !id.All(char.IsDigit)) continue;
            img.TryExtract();
            int idNum;
            if (!int.TryParse(id, out idNum)) continue;
            linker.StringNpc.TryGetValue(idNum, out var sr);
            var linkNode = img.Node.FindNodeByPath(@"info\link");
            int? link = linkNode?.Value == null ? (int?)null : Convert.ToInt32(linkNode.Value);
            rows.Add(new {
                id,
                name = sr?.Name ?? "",
                has_stand_0 = img.Node.FindNodeByPath(@"stand\0") != null,
                has_default_0 = img.Node.FindNodeByPath(@"default\0") != null,
                has_link = linkNode != null,
                link,
            });
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void ReactorGrid(string reactorWzPath)
    {
        var st = new Wz_Structure(); st.Load(reactorWzPath);
        var rows = new List<object>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            var id = n.Text.Replace(".img", "");
            if (id.Length == 0 || !id.All(char.IsDigit)) continue;
            img.TryExtract();
            var info = img.Node.Nodes["info"];
            var linkNode = info?.Nodes["link"];
            int? link = linkNode?.Value == null ? (int?)null : Convert.ToInt32(linkNode.Value);
            rows.Add(new {
                id,
                has_icon = img.Node.FindNodeByPath(@"0\0") != null,
                has_info = info != null,
                has_link = linkNode != null,
                link,
            });
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void AddMusic(Wz_Node node, string prefix, List<object> rows)
    {
        foreach (Wz_Node child in node.Nodes)
        {
            var path = prefix + "/" + child.Text;
            if (child.Value is Wz_Sound snd)
            {
                rows.Add(new { path, data_len = snd.DataLength, duration_ms = snd.Ms });
            }
            else if (child.Nodes.Count > 0)
            {
                AddMusic(child, path, rows);
            }
        }
    }
    static bool IsMusicImage(string name) =>
        name.StartsWith("Bgm") || name.StartsWith("PL_3") || name.StartsWith("PL_B")
        || name.StartsWith("PL_C") || name.StartsWith("PL_M");
    static void MusicGrid(string soundWzPath)
    {
        var st = new Wz_Structure(); st.Load(soundWzPath);
        var root = st.WzNode.Text;
        var rows = new List<object>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            if (!IsMusicImage(n.Text)) continue;
            img.TryExtract();
            AddMusic(img.Node, root + "/" + n.Text, rows);
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("path").GetValue(a),
            (string)b.GetType().GetProperty("path").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static bool IsDamageSkinName(string name) =>
        name.Contains("스킨") || name.Contains("Damage Skin") || name.Contains("字型")
        || name.Contains("ジスキン") || name.Contains("伤害皮肤");
    static void DamageSkinGrid(string consumeWzPath, string stringWzPath)
    {
        var st = new Wz_Structure(); st.Load(consumeWzPath);
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        if (!LinkerCompat.Load(linker, str.wz_files[0], null, null))
        {
            Console.WriteLine("{\"error\":\"string linker load failed\"}");
            return;
        }
        var images = new List<(string name, Wz_Node node)>();
        foreach (var name in new[] { "0243.img", "0263.img" })
        {
            var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == name);
            if (imgNode?.Value is Wz_Image img && img.TryExtract())
                images.Add((name.Replace(".img", ""), img.Node));
        }
        var rows = new List<object>();
        foreach (var kv in linker.StringItem)
        {
            var sr = kv.Value;
            if (!(sr.FullPath ?? "").Contains("Consume.img")) continue;
            if (!IsDamageSkinName(sr.Name ?? "")) continue;
            var id = "0" + kv.Key.ToString();
            string iconImage = null;
            bool hasSample = false;
            foreach (var (imageName, imageNode) in images)
            {
                var item = imageNode.Nodes[id];
                var info = item?.Nodes["info"];
                if (info == null) continue;
                if (info.Nodes["icon"] != null) iconImage = imageName;
                if (info.Nodes["sample"] != null) hasSample = true;
            }
            rows.Add(new {
                id,
                name = sr.Name ?? "",
                desc = sr.Desc ?? "",
                icon_image = iconImage,
                has_sample = hasSample,
            });
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void MorphGrid(string consumeWzPath, string morphWzPath, string stringWzPath)
    {
        var st = new Wz_Structure(); st.Load(consumeWzPath);
        var morphSt = new Wz_Structure(); morphSt.Load(morphWzPath);
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        if (!LinkerCompat.Load(linker, str.wz_files[0], null, null))
        {
            Console.WriteLine("{\"error\":\"string linker load failed\"}");
            return;
        }
        var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == "0221.img");
        if (imgNode?.Value is not Wz_Image items || !items.TryExtract())
        {
            Console.WriteLine("[]");
            return;
        }
        var morphImages = new Dictionary<string, Wz_Image>();
        foreach (Wz_Node n in morphSt.WzNode.Nodes)
        {
            if (n.Value is Wz_Image m && n.Text.EndsWith(".img"))
                morphImages[n.Text] = m;
        }
        var rows = new List<object>();
        foreach (Wz_Node item in items.Node.Nodes)
        {
            int idNum;
            if (!int.TryParse(item.Text, out idNum)) continue;
            linker.StringItem.TryGetValue(idNum, out var sr);
            var morphRaw = item.FindNodeByPath(@"spec\morph")?.Value;
            var morphId = (morphRaw == null ? "" : Convert.ToString(morphRaw)).PadLeft(4, '0');
            bool hasMorph = false;
            if (morphImages.TryGetValue(morphId + ".img", out var morphImage) && morphImage.TryExtract())
                hasMorph = morphImage.Node.FindNodeByPath(@"walk\0") != null;
            rows.Add(new {
                id = item.Text,
                name = sr?.Name ?? "",
                desc = sr?.Desc ?? "",
                morph_id = morphId,
                has_icon = item.FindNodeByPath(@"info\icon") != null,
                has_morph = hasMorph,
            });
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static int ValueInt(Wz_Node node, string key)
    {
        var c = node?.Nodes[key];
        return c?.Value == null ? 0 : Convert.ToInt32(c.Value);
    }
    static string ValueStr(Wz_Node node, string key)
    {
        var c = node?.Nodes[key];
        return c?.Value == null ? "" : Convert.ToString(c.Value);
    }
    static void TamingMobGrid(string tamingWzPath, string stringWzPath)
    {
        var st = new Wz_Structure(); st.Load(tamingWzPath);
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        if (!LinkerCompat.Load(linker, str.wz_files[0], null, null))
        {
            Console.WriteLine("{\"error\":\"string linker load failed\"}");
            return;
        }
        var rows = new List<object>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            if (!n.Text.StartsWith("0")) continue;
            var id = n.Text.Replace(".img", "");
            int idNum;
            if (!int.TryParse(id, out idNum)) continue;
            img.TryExtract();
            linker.StringEqp.TryGetValue(idNum, out var sr);
            var info = img.Node.Nodes["info"];
            rows.Add(new {
                id,
                name = sr?.Name ?? "",
                desc = sr?.Desc ?? "",
                h1 = sr?["h1"] ?? "",
                has_icon = info?.Nodes["icon"] != null,
                req_level = ValueInt(info, "reqLevel"),
                req_job = ValueInt(info, "reqJob"),
                tuc = ValueInt(info, "tuc"),
                islot = ValueStr(info, "islot"),
                taming_mob = ValueInt(info, "tamingMob"),
            });
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void CharacterGrid(string characterWzPath, string stringWzPath)
    {
        var st = new Wz_Structure(); st.Load(characterWzPath);
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        if (!LinkerCompat.Load(linker, str.wz_files[0], null, null))
        {
            Console.WriteLine("{\"error\":\"string linker load failed\"}");
            return;
        }
        var rows = new List<object>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            if (!n.Text.StartsWith("0")) continue;
            var id = n.Text.Replace(".img", "");
            int idNum;
            if (!int.TryParse(id, out idNum)) continue;
            img.TryExtract();
            linker.StringEqp.TryGetValue(idNum, out var sr);
            var info = img.Node.Nodes["info"];
            var defaultNode = img.Node.Nodes["default"];
            var category = new DirectoryInfo(Path.GetDirectoryName(characterWzPath)).Name;
            bool hasIcon = category switch {
                "Hair" => defaultNode?.Nodes["hairOverHead"] != null,
                "Face" => defaultNode?.Nodes["face"] != null,
                _ => info?.Nodes["icon"] != null,
            };
            rows.Add(new {
                id,
                name = sr?.Name ?? "",
                desc = sr?.Desc ?? "",
                h1 = sr?["h1"] ?? "",
                has_icon = hasIcon,
                req_level = ValueInt(info, "reqLevel"),
                req_job = ValueInt(info, "reqJob"),
                tuc = ValueInt(info, "tuc"),
                islot = ValueStr(info, "islot"),
                vslot = ValueStr(info, "vslot"),
                inc_str = ValueInt(info, "incSTR"),
                inc_dex = ValueInt(info, "incDEX"),
                inc_int = ValueInt(info, "incINT"),
                inc_luk = ValueInt(info, "incLUK"),
                inc_pad = ValueInt(info, "incPAD"),
                inc_mad = ValueInt(info, "incMAD"),
                inc_pdd = ValueInt(info, "incPDD"),
                inc_mdd = ValueInt(info, "incMDD"),
            });
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    sealed class NoSkillResolver : WzComparerR2.CharaSim.ISkillPropertyResolver
    {
        public bool TryResolve(string propertyName, int? skillId, int? skillLevel,
            out WzComparerR2.CharaSim.ResolvedSkillProperty value)
        {
            value = default;
            return false;
        }
    }
    static void SkillSummary(string stringWzPath, int limit)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        if (!LinkerCompat.Load(linker, str.wz_files[0], null, null))
        {
            Console.WriteLine("{\"error\":\"string linker load failed\"}");
            return;
        }
        var resolver = new NoSkillResolver();
        var rows = new List<object>();
        foreach (var kv in linker.StringSkill2.OrderBy(k => k.Key, StringComparer.Ordinal))
        {
            var sr = kv.Value as StringResultSkill;
            if (sr == null) continue;
            if (!string.IsNullOrEmpty(sr.Desc))
            {
                rows.Add(new {
                    id = kv.Key,
                    kind = "desc",
                    summary = WzComparerR2.CharaSim.SummaryParser.GetSkillSummary(
                        sr.Desc, 1, resolver, WzComparerR2.CharaSim.SummaryParams.Default),
                });
            }
            for (int i = 0; i < sr.SkillH.Count; i++)
            {
                if (string.IsNullOrEmpty(sr.SkillH[i])) continue;
                rows.Add(new {
                    id = kv.Key,
                    kind = "h" + i.ToString(),
                    summary = WzComparerR2.CharaSim.SummaryParser.GetSkillSummary(
                        sr.SkillH[i], 1, resolver, WzComparerR2.CharaSim.SummaryParams.Default),
                });
            }
            if (rows.Count >= limit) break;
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void ItemTooltip(string itemWzPath, string imageName, string itemId, string stringWzPath)
    {
        var st = new Wz_Structure(); st.Load(itemWzPath);
        var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == imageName);
        var img = imgNode?.Value as Wz_Image;
        if (img == null) { Console.WriteLine("{\"error\":\"image not found\"}"); return; }
        img.TryExtract();
        var item = img.Node.Nodes[itemId];
        if (item == null) { Console.WriteLine("{\"error\":\"item not found\"}"); return; }
        var info = item.Nodes["info"];
        var props = new Dictionary<ItemPropType, long>();
        if (info != null)
            foreach (Wz_Node c in info.Nodes)
            {
                if (c.Value == null || !Enum.TryParse(c.Text, out ItemPropType type)) continue;
                try { props[type] = Convert.ToInt64(c.Value); } catch { }
            }
        var tags = new List<string>();
        long v;
        if (props.TryGetValue(ItemPropType.only, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.only, v));
        if (props.TryGetValue(ItemPropType.quest, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.quest, v));
        if (props.TryGetValue(ItemPropType.pquest, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.pquest, v));
        if (props.TryGetValue(ItemPropType.tradeBlock, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.tradeBlock, v));
        if (props.TryGetValue(ItemPropType.useTradeBlock, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.useTradeBlock, v));
        else if (int.Parse(itemId) / 10000 == 501 || int.Parse(itemId) / 10000 == 502 || int.Parse(itemId) / 10000 == 516)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.tradeBlock, 1));
        if (props.TryGetValue(ItemPropType.accountSharable, out v) && v != 0)
        {
            long v2;
            if (props.TryGetValue(ItemPropType.exp_minLev, out v2) && v2 != 0)
                tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.useTradeBlock, 1));
            if (props.TryGetValue(ItemPropType.sharableOnce, out v2) && v2 != 0)
                tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.sharableOnce, v2));
            else
                tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.accountSharable, v));
        }
        if (props.TryGetValue(ItemPropType.exchangeableOnce, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.exchangeableOnce, v));
        if (props.TryGetValue(ItemPropType.multiPet, out v))
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.multiPet, v));
        else if (int.Parse(itemId) / 10000 == 500)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.multiPet, 0));
        if (props.TryGetValue(ItemPropType.accountSharableAfterExchange, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.accountSharableAfterExchange, v));
        if (props.TryGetValue(ItemPropType.mintable, out v))
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.mintable, v));
        tags = tags.Where(t => !string.IsNullOrEmpty(t)).ToList();

        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        LinkerCompat.Load(linker, str.wz_files[0], null, null);
        linker.StringItem.TryGetValue(int.Parse(itemId), out var sr);
        Console.WriteLine(JsonSerializer.Serialize(new {
            id = itemId,
            name = sr?.Name ?? "",
            desc = sr?.Desc ?? "",
            auto_desc = sr?.AutoDesc ?? "",
            attributes = tags,
        }, new JsonSerializerOptions { WriteIndented = true }));
    }
    static Wz_Node OpenStringChild(Wz_Structure str, string dir)
    {
        var imageName = dir == "Install" ? "Ins.img" : dir + ".img";
        var imgNode = str.WzNode.Nodes.FirstOrDefault(n => n.Text == imageName);
        if (imgNode?.Value is not Wz_Image img || !img.TryExtract()) return null;
        var node = img.Node;
        return dir == "Etc" ? node.Nodes["Etc"] : node;
    }
    static string StrField(Wz_Node child, string idString, string field)
    {
        var found = child?.FindNodeByPath(false, idString, field);
        return found?.Value?.ToString() ?? "  ";
    }
    static string OwnValue(Wz_Node node, string field)
    {
        return node.Nodes[field]?.Value?.ToString();
    }
    static HashSet<string> ReadCashPackages(string dataRoot)
    {
        var set = new HashSet<string>();
        foreach (var file in Directory.GetFiles(Path.Combine(dataRoot, "Etc"), "*.wz").OrderBy(x => x))
        {
            var st = new Wz_Structure(); st.Load(file);
            var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == "CashPackage.img");
            if (imgNode?.Value is Wz_Image img && img.TryExtract())
                foreach (Wz_Node c in img.Node.Nodes) set.Add(c.Text);
        }
        return set;
    }
    static List<string> BuildItemAttributes(Wz_Node info, int itemId)
    {
        var props = new Dictionary<ItemPropType, long>();
        if (info != null)
            foreach (Wz_Node c in info.Nodes)
            {
                if (c.Value == null || !Enum.TryParse(c.Text, out ItemPropType type)) continue;
                try { props[type] = Convert.ToInt64(c.Value); } catch { }
            }
        var tags = new List<string>();
        long v;
        if (props.TryGetValue(ItemPropType.only, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.only, v));
        if (props.TryGetValue(ItemPropType.quest, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.quest, v));
        if (props.TryGetValue(ItemPropType.pquest, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.pquest, v));
        if (props.TryGetValue(ItemPropType.tradeBlock, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.tradeBlock, v));
        if (props.TryGetValue(ItemPropType.useTradeBlock, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.useTradeBlock, v));
        else if (itemId / 10000 == 501 || itemId / 10000 == 502 || itemId / 10000 == 516)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.tradeBlock, 1));
        if (props.TryGetValue(ItemPropType.accountSharable, out v) && v != 0)
        {
            long v2;
            if (props.TryGetValue(ItemPropType.exp_minLev, out v2) && v2 != 0)
                tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.useTradeBlock, 1));
            if (props.TryGetValue(ItemPropType.sharableOnce, out v2) && v2 != 0)
                tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.sharableOnce, v2));
            else
                tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.accountSharable, v));
        }
        if (props.TryGetValue(ItemPropType.exchangeableOnce, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.exchangeableOnce, v));
        if (props.TryGetValue(ItemPropType.multiPet, out v))
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.multiPet, v));
        else if (itemId / 10000 == 500)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.multiPet, 0));
        if (props.TryGetValue(ItemPropType.accountSharableAfterExchange, out v) && v != 0)
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.accountSharableAfterExchange, v));
        if (props.TryGetValue(ItemPropType.mintable, out v))
            tags.Add(ItemStringHelper.GetItemPropString(ItemPropType.mintable, v));
        return tags.Where(t => !string.IsNullOrEmpty(t)).ToList();
    }
    static void ItemTab(string dataRoot, string dir, string stringWzPath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var special = dir == "Special";
        var childNode = special ? null : OpenStringChild(str, dir);
        if (!special && childNode == null)
        {
            Console.WriteLine("{\"error\":\"string image not found\"}");
            return;
        }
        var cash = special ? ReadCashPackages(dataRoot) : new HashSet<string>();
        var rows = new List<object>();
        foreach (var file in Directory.GetFiles(Path.Combine(dataRoot, "Item", dir), "*.wz").OrderBy(x => x))
        {
            var st = new Wz_Structure(); st.Load(file);
            foreach (Wz_Node n in st.WzNode.Nodes)
            {
                if (n.Value is not Wz_Image img) continue;
                if (special && n.Text != "0910.img") continue;
                if (!img.TryExtract()) continue;
                if (dir == "Pet")
                {
                    var petId = n.Text.Replace(".img", "");
                    rows.Add(new {
                        id = petId,
                        name = StrField(childNode, petId, "name"),
                        desc = StrField(childNode, petId, "desc"),
                        has_icon = img.Node.FindNodeByPath(@"info\iconD") != null,
                    });
                    continue;
                }
                foreach (Wz_Node item in img.Node.Nodes)
                {
                    if (special && !cash.Contains(item.Text)) continue;
                    int idNum;
                    if (!int.TryParse(item.Text, out idNum)) continue;
                    var idString = idNum.ToString();
                    string name, desc;
                    bool hasIcon;
                    if (special)
                    {
                        name = OwnValue(item, "name") ?? "  ";
                        desc = OwnValue(item, "desc") ?? "  ";
                        hasIcon = item.Nodes["icon"] != null;
                    }
                    else
                    {
                        name = StrField(childNode, idString, "name");
                        desc = StrField(childNode, idString, "desc");
                        hasIcon = item.FindNodeByPath(@"info\icon") != null;
                    }
                    rows.Add(new { id = item.Text, name, desc, has_icon = hasIcon });
                }
            }
        }
        var deduped = rows
            .GroupBy(r => (string)r.GetType().GetProperty("id").GetValue(r))
            .Select(g => g.First())
            .OrderBy(r => (string)r.GetType().GetProperty("id").GetValue(r), StringComparer.Ordinal)
            .ToList();
        Console.WriteLine(JsonSerializer.Serialize(deduped, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void ItemTooltips(string dataRoot, string dir, string stringWzPath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var special = dir == "Special";
        var childNode = special ? null : OpenStringChild(str, dir);
        if (!special && childNode == null)
        {
            Console.WriteLine("{\"error\":\"string image not found\"}");
            return;
        }
        var cash = special ? ReadCashPackages(dataRoot) : new HashSet<string>();
        var rows = new List<object>();
        foreach (var file in Directory.GetFiles(Path.Combine(dataRoot, "Item", dir), "*.wz").OrderBy(x => x))
        {
            var st = new Wz_Structure(); st.Load(file);
            foreach (Wz_Node n in st.WzNode.Nodes)
            {
                if (n.Value is not Wz_Image img) continue;
                if (special && n.Text != "0910.img") continue;
                if (!img.TryExtract()) continue;
                if (dir == "Pet")
                {
                    var petId = n.Text.Replace(".img", "");
                    rows.Add(new {
                        id = petId,
                        name = StrField(childNode, petId, "name"),
                        desc = StrField(childNode, petId, "desc"),
                        attributes = BuildItemAttributes(img.Node.Nodes["info"], int.Parse(petId)),
                    });
                    continue;
                }
                foreach (Wz_Node item in img.Node.Nodes)
                {
                    if (special && !cash.Contains(item.Text)) continue;
                    int idNum;
                    if (!int.TryParse(item.Text, out idNum)) continue;
                    var idString = idNum.ToString();
                    string name, desc;
                    if (special)
                    {
                        name = OwnValue(item, "name") ?? "  ";
                        desc = OwnValue(item, "desc") ?? "  ";
                    }
                    else
                    {
                        name = StrField(childNode, idString, "name");
                        desc = StrField(childNode, idString, "desc");
                    }
                    rows.Add(new {
                        id = item.Text,
                        name,
                        desc,
                        attributes = BuildItemAttributes(item.Nodes["info"], idNum),
                    });
                }
            }
        }
        var deduped = rows
            .GroupBy(r => (string)r.GetType().GetProperty("id").GetValue(r))
            .Select(g => g.First())
            .OrderBy(r => (string)r.GetType().GetProperty("id").GetValue(r), StringComparer.Ordinal)
            .ToList();
        Console.WriteLine(JsonSerializer.Serialize(deduped, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void GearProps(string characterWzPath)
    {
        var st = new Wz_Structure(); st.Load(characterWzPath);
        var seen = new HashSet<string>();
        var rows = new List<object>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            if (!img.TryExtract()) continue;
            var info = img.Node.Nodes["info"];
            if (info == null) continue;
            foreach (Wz_Node c in info.Nodes)
            {
                if (c.Value == null) continue;
                long value;
                try { value = Convert.ToInt64(c.Value); } catch { continue; }
                GearPropType type;
                var parsed = Enum.TryParse(c.Text, out type);
                var text = parsed
                    ? ItemStringHelper.GetGearPropString(type, value)
                    : null;
                var key = c.Text + "\t" + value;
                if (!seen.Add(key)) continue;
                rows.Add(new { key = c.Text, value, text });
            }
        }
        rows.Sort((a, b) =>
        {
            var ka = (string)a.GetType().GetProperty("key").GetValue(a);
            var kb = (string)b.GetType().GetProperty("key").GetValue(b);
            var cmp = string.CompareOrdinal(ka, kb);
            if (cmp != 0) return cmp;
            return ((long)a.GetType().GetProperty("value").GetValue(a))
                .CompareTo((long)b.GetType().GetProperty("value").GetValue(b));
        });
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void OpenApi(string text)
    {
        byte[] dec = null;
        try { dec = WzComparerR2.OpenAPI.Utils.Decrypt(text); } catch { }
        string itemId = null;
        try { itemId = WzComparerR2.OpenAPI.Utils.GetItemID(text); } catch { }
        Console.WriteLine(JsonSerializer.Serialize(new {
            decrypt = dec == null ? null : Convert.ToHexString(dec).ToLowerInvariant(),
            decrypt_len = dec?.Length ?? 0,
            check_ver = dec == null ? 0 : WzComparerR2.OpenAPI.Utils.CheckVer(dec),
            item_id = itemId,
        }, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void NetworkRc4(string networkDllPath, string keyHex, string dataHex)
    {
        var asm = System.Reflection.Assembly.LoadFrom(networkDllPath);
        var type = asm.GetType("WzComparerR2.Network.RC4CryptoServiceProvider");
        var rc4 = (System.Security.Cryptography.SymmetricAlgorithm)Activator.CreateInstance(type);
        rc4.Key = Convert.FromHexString(keyHex);
        var encryptor = rc4.CreateEncryptor();
        var data = Convert.FromHexString(dataHex);
        var outBytes = encryptor.TransformFinalBlock(data, 0, data.Length);
        Console.WriteLine(Convert.ToHexString(outBytes).ToLowerInvariant());
    }
    static void JobNames(int max)
    {
        var rows = new List<object>();
        for (int code = 0; code <= max; code++)
        {
            var name = ItemStringHelper.GetJobName(code);
            if (name != null) rows.Add(new { code, name });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void CoreSpecs()
    {
        var rows = new List<object>();
        var descs = new string[] { null, "", "테스트", "사과", "고양이", "ABC" };
        foreach (ItemCoreSpecType kind in Enum.GetValues(typeof(ItemCoreSpecType)))
        {
            foreach (var value in new[] { 0, 1, 5, 100 })
            {
                foreach (var desc in descs)
                {
                    rows.Add(new {
                        kind = kind.ToString(),
                        value,
                        desc,
                        text = ItemStringHelper.GetItemCoreSpecString(kind, value, desc),
                    });
                }
            }
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void FifthJobNames()
    {
        int[] skills = { 0, 10000, 11200, 2200, 14200, 16400, 40000, 50000, 23200 };
        var lists = new List<int[]>
        {
            Array.Empty<int>(),
            new[] { 0 },
            new[] { 112 },
            new[] { 1120, 1210 },
            new[] { 5100, 5200 },
            new[] { 2000, 3100 },
            new[] { 1120, 0 },
            new[] { 2100 },
            new[] { 2200, 2300 },
            new[] { 3100, 3200 },
            new[] { 4100, 4200 },
            new[] { 6100, 6200 },
            new[] { 10100 },
            new[] { 11100 },
            new[] { 12100 },
            new[] { 13100 },
            new[] { 14100 },
            new[] { 15100 },
            new[] { 16100 },
            new[] { 17100 },
            new[] { 18100 },
            new[] { 19100 },
        };
        var rows = new List<object>();
        foreach (var skill in skills)
            foreach (var list in lists)
            {
                string text = null;
                try { text = ItemStringHelper.GetFifthJobName(skill, list.ToList()); } catch { }
                rows.Add(new { skill, job_id = list, text });
            }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void AchievementTooltip(string wzPath)
    {
        var st = new Wz_Structure(); st.Load(wzPath);
        var achievements = new List<WzComparerR2.CharaSim.Achievement>();
        var names = new Dictionary<int, string>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            if (!img.TryExtract()) continue;
            var ac = WzComparerR2.CharaSim.Achievement.CreateFromNode(img.Node, null);
            if (ac == null) continue;
            achievements.Add(ac);
            names[ac.ID] = img.Node.FindNodeByPath(@"info\name")?.Value?.ToString() ?? "";
        }
        var rows = new List<object>();
        foreach (var ac in achievements.OrderBy(a => a.ID))
        {
            var info = PluginBaseFind(st, ac.ID);
            var name = names.TryGetValue(ac.ID, out var nm) ? nm : "";
            var desc = info?.FindNodeByPath(@"desc")?.Value?.ToString() ?? "";
            var lines = new List<string> { name };
            if (!string.IsNullOrEmpty(ac.Start) && !string.IsNullOrEmpty(ac.End)
                && DateTime.TryParseExact(ac.Start, "yyyyMMddHHmmss", CultureInfo.InvariantCulture, DateTimeStyles.None, out var start)
                && DateTime.TryParseExact(ac.End, "yyyyMMddHHmmss", CultureInfo.InvariantCulture, DateTimeStyles.None, out var end))
            {
                var fmt = "yyyy년 MM월 dd일 HH시 mm분";
                lines.Add($"{start.ToString(fmt)} ~ {end.ToString(fmt)}");
            }
            if (!string.IsNullOrEmpty(desc)) lines.Add(desc);
            if (ac.ShowMissions) lines.AddRange(ac.Missions);
            var category = string.Join(" / ", new[] { ac.MainCategory, ac.SubCategory }.Where(t => !string.IsNullOrEmpty(t)));
            if (!string.IsNullOrEmpty(category)) lines.Add($"카테고리: {category}");
            if (ac.PriorIDs.Count > 0)
            {
                var list = string.Join(", ", ac.PriorIDs.Select(id =>
                    $"{(names.TryGetValue(id, out var pn) ? pn : "null")}({id:D5})"));
                lines.Add($"선행 업적: {list}");
            }
            if (ac.Hide) lines.Add("업적창에 표시되지 않음");
            rows.Add(new {
                id = ac.ID,
                name,
                desc,
                score = ac.Score,
                difficulty = ac.Difficulty,
                ui_form = ac.UiForm,
                block = ac.Block,
                main_category = ac.MainCategory,
                sub_category = ac.SubCategory,
                prior_ids = ac.PriorIDs,
                missions = ac.Missions,
                rewards = ac.Rewards.Select(r => new { id = r.ID, desc = r.Desc }),
                lines,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static Wz_Node PluginBaseFind(Wz_Structure st, int id)
    {
        var n = st.WzNode.Nodes.FirstOrDefault(x => x.Text == id + ".img");
        return n?.Value is Wz_Image img && img.TryExtract() ? img.Node.FindNodeByPath("info") : null;
    }
    static string[] SplitWorldArchive(string orgText)
    {
        return orgText.Split(new string[] { "\r\n", "\\r\\n", "\\r", "\\n", "\r", "\n" }, StringSplitOptions.None);
    }
    static void WorldArchive(string stringWzPath, string etcWzPath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var etc = new Wz_Structure(); etc.Load(etcWzPath);
        var linker = new StringLinker();
        if (!LinkerCompat.Load(linker, str.wz_files[0], null, etc.wz_files[0]))
        {
            Console.WriteLine("{\"error\":\"linker load failed\"}");
            return;
        }
        var rows = new List<object>();
        foreach (var kv in linker.StringWorldArchiveMob.OrderBy(k => k.Key))
        {
            var desc = kv.Value.Desc;
            linker.StringMonsterBook.TryGetValue(kv.Key, out var book);
            var lines = new List<string>();
            if (!string.IsNullOrEmpty(desc)) lines.AddRange(SplitWorldArchive(desc));
            if (!string.IsNullOrEmpty(book?.Desc))
            {
                lines.Add("[몬스터북]");
                lines.AddRange(SplitWorldArchive(book.Desc));
            }
            rows.Add(new {
                kind = "mob",
                id = kv.Key,
                desc,
                monster_book = book?.Desc,
                lines,
            });
        }
        foreach (var kv in linker.StringWorldArchiveNpc.OrderBy(k => k.Key))
        {
            var desc = kv.Value.Desc;
            var quote = WzComparerR2.CharaSim.NpcQuote.CreateFromNode(kv.Key, linker);
            string message = null;
            if (quote != null)
            {
                var set = new HashSet<string>();
                foreach (var q in quote.NQuote) set.Add(q.Value);
                foreach (var q in quote.FQuote) set.Add(q.Value);
                foreach (var q in quote.WQuote) set.Add(q.Value);
                foreach (var q in quote.DQuote) set.Add(q.Value);
                foreach (var q in quote.SpecialQuote) set.Add(q.Value);
                message = string.Join("\r\n", set);
                if (message.Length == 0) message = null;
            }
            var lines = new List<string>();
            var hasQuote = !string.IsNullOrEmpty(message);
            if (!string.IsNullOrEmpty(desc)) lines.AddRange(SplitWorldArchive(desc));
            else if (hasQuote) lines.Add("(정보 없음)");
            if (hasQuote)
            {
                lines.Add("NPC 대사");
                foreach (var line in SplitWorldArchive(message))
                {
                    var trimmed = line.Trim();
                    if (trimmed.Length != 0) lines.Add(" - " + trimmed);
                }
            }
            rows.Add(new { kind = "npc", id = kv.Key, desc, quote = message, lines });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static string ClassifyNode(Wz_Node node)
    {
        if (node == null) return "missing";
        object v = node.Value;
        return v switch
        {
            null => "null",
            int i => $"int:{i}",
            short sh => $"int:{sh}",
            long l => $"int:{l}",
            uint ui => $"int:{ui}",
            float f => $"float:{f}",
            double db => $"float:{db}",
            string s => $"string:{s}",
            Wz_Png => "canvas",
            Wz_Sound => "sound",
            Wz_Uol u => "other",
            _ => "other",
        };
    }
    static void FindWz(string[] args, int start)
    {
        var maps = new Dictionary<string, Wz_Structure>(StringComparer.OrdinalIgnoreCase);
        int i = start;
        while (i < args.Length && args[i] != "--")
        {
            var sp = args[i].Split('=', 2);
            var st = new Wz_Structure();
            st.Load(sp[1]);
            maps[sp[0]] = st;
            i++;
        }
        i++;
        var rows = new List<object>();
        for (; i < args.Length; i++)
        {
            var fullPath = args[i];
            var parts = fullPath.Split('/', '\\');
            Wz_Node found = null;
            if (parts.Length > 0 && maps.TryGetValue(parts[0], out var structure))
            {
                found = parts.Length <= 1
                    ? structure.WzNode
                    : structure.WzNode.FindNodeByPath(true, parts.Skip(1).ToArray());
            }
            rows.Add(new {
                path = fullPath,
                found = found != null,
                name = found?.Text,
                value = found == null ? null : ClassifyNode(found),
                children = found?.Nodes.Count ?? 0,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    sealed class NetBinder : Newtonsoft.Json.Serialization.ISerializationBinder
    {
        public void BindToName(Type serializedType, out string assemblyName, out string typeName)
        {
            var attr = (Newtonsoft.Json.JsonObjectAttribute)Attribute.GetCustomAttribute(serializedType, typeof(Newtonsoft.Json.JsonObjectAttribute));
            typeName = attr?.Id ?? serializedType.FullName;
            assemblyName = null;
        }
        public Type BindToType(string assemblyName, string typeName) => null;
    }
    static void NetPack(string networkDllPath)
    {
        var asm = System.Reflection.Assembly.LoadFrom(networkDllPath);
        var settings = new Newtonsoft.Json.JsonSerializerSettings
        {
            TypeNameHandling = Newtonsoft.Json.TypeNameHandling.Objects,
            SerializationBinder = new NetBinder(),
            Converters = new Newtonsoft.Json.JsonConverter[] { new NetByteArrayConverter() },
        };
        object Make(string name, params (string prop, object value)[] props)
        {
            var t = asm.GetType("WzComparerR2.Network.Contracts." + name);
            var o = Activator.CreateInstance(t);
            foreach (var (prop, value) in props) t.GetProperty(prop).SetValue(o, value);
            return o;
        }
        var chatGroupPublic = Enum.Parse(asm.GetType("WzComparerR2.Network.Contracts.ChatGroup"), "Public");
        var packets = new (string label, object pack)[]
        {
            ("heartbeat", Make("PackHeartBeat")),
            ("loginreq", Make("PackLoginReq", ("WcID", "wc-01"), ("NickName", "테스터"))),
            ("loginresp", Make("PackLoginResp", ("SessionID", "sess-42"))),
            ("sendchat", Make("PackSendChat", ("Message", "안녕"), ("Group", chatGroupPublic))),
            ("sendchat-null", Make("PackSendChat", ("Message", null), ("Group", chatGroupPublic))),
            ("cryptreq", Make("PackCryptReq", ("Exponent", new byte[] { 1, 2, 3 }), ("Modulus", new byte[] { 9, 8, 7, 6 }))),
            ("cryptresp", Make("PackCryptResp", ("KeyEncryptedS2C", new byte[] { 1, 2 }), ("KeyEncryptedC2S", new byte[] { 3, 4 }))),
        };
        var rows = new List<object>();
        foreach (var (label, pack) in packets)
        {
            var json = Newtonsoft.Json.JsonConvert.SerializeObject(pack, settings);
            var body = Encoding.UTF8.GetBytes(json);
            var buffer = new byte[body.Length + 2];
            buffer[0] = (byte)body.Length;
            buffer[1] = (byte)(body.Length >> 8);
            body.CopyTo(buffer, 2);
            rows.Add(new { label, hex = Convert.ToHexString(buffer).ToLowerInvariant(), len = buffer.Length, json });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    // 원본 `WcClient.DefaultSerializerSetting`(TypeNameHandling.Objects +
    // TypeNameBinder + ByteArrayConverter)을 실제로 사용해 17개 계약의
    // JSON/프레임 바이트와 왕복 결과를 덤프한다.
    static void NetContracts(string networkDllPath)
    {
        var asm = Assembly.LoadFrom(networkDllPath);

        // macOS 에는 System.Windows.Forms 가 없어 `WcClient` 정적 생성자의
        // `Assembly.GetCallingAssembly().GetTypes()` 가 실패한다. 바인더의
        // 생성자 대신 생성자 미실행 객체를 만들고, Contracts 의 `[JsonObject]`
        // 17개만 등록해 원본 바인더의 사전을 그대로 재현한다.
        // 직렬화 자체는 원본 `TypeNameBinder`/`ByteArrayConverter` 메서드를 쓴다.
        var binderType = asm.GetType("WzComparerR2.Network.Contracts.TypeNameBinder");
        var binder = (Newtonsoft.Json.Serialization.ISerializationBinder)
            System.Runtime.CompilerServices.RuntimeHelpers.GetUninitializedObject(binderType);
        var contractNames = new[]
        {
            "PackHeartBeat", "PackCryptReq", "PackCryptResp", "PackLoginReq", "PackLoginResp",
            "PackGetServerInfoReq", "PackGetServerInfoResp", "PackGetAllUsersReq",
            "PackGetAllUsersResp", "UserInfo", "PackSendChat", "PackOnChat",
            "PackOnServerMessage", "PackCustomPackage", "PackOnCustomPackage",
            "PackOnUserUpdate", "PackUserProfileUpdateReq",
        };
        var knownTypeNames = new Dictionary<Type, string>();
        var knownTypes = new Dictionary<string, Type>();
        foreach (var name in contractNames)
        {
            var t = asm.GetType("WzComparerR2.Network.Contracts." + name);
            var attr = t.GetCustomAttribute<Newtonsoft.Json.JsonObjectAttribute>(false);
            knownTypeNames.Add(t, attr.Id);
            knownTypes.Add(attr.Id, t);
        }
        var flags = BindingFlags.NonPublic | BindingFlags.Instance;
        binderType.GetField("knownTypeNames", flags).SetValue(binder, knownTypeNames);
        binderType.GetField("knownTypes", flags).SetValue(binder, knownTypes);

        var converterType = asm.GetType("WzComparerR2.Network.Contracts.ByteArrayConverter");
        var converter = (Newtonsoft.Json.JsonConverter)Activator.CreateInstance(converterType, true);
        var settings = new Newtonsoft.Json.JsonSerializerSettings
        {
            TypeNameHandling = Newtonsoft.Json.TypeNameHandling.Objects,
            SerializationBinder = binder,
            Converters = new[] { converter },
        };

        object Make(string name, params (string prop, object value)[] props)
        {
            var t = asm.GetType("WzComparerR2.Network.Contracts." + name);
            var o = Activator.CreateInstance(t);
            foreach (var (prop, value) in props) t.GetProperty(prop).SetValue(o, value);
            return o;
        }
        object EnumValue(string enumName, string member) =>
            Enum.Parse(asm.GetType("WzComparerR2.Network.Contracts." + enumName), member);
        var user1 = Make("UserInfo",
            ("ClientType", EnumValue("ClientType", "WcR2")),
            ("SID", "sid-01"),
            ("UID", "uid-01"),
            ("NickName", "테스터"),
            ("LoginTimeUTC", new DateTime(2024, 1, 2, 3, 4, 5, DateTimeKind.Utc)));
        var user2 = Make("UserInfo",
            ("ClientType", EnumValue("ClientType", "Web")),
            ("SID", "sid-02"),
            ("UID", null),
            ("NickName", null),
            ("LoginTimeUTC", new DateTime(2024, 2, 3, 4, 5, 6, 789, DateTimeKind.Utc)));
        var userListType = typeof(List<>).MakeGenericType(asm.GetType("WzComparerR2.Network.Contracts.UserInfo"));
        var users = (System.Collections.IList)Activator.CreateInstance(userListType);
        users.Add(user1);
        users.Add(user2);

        var chatObject = Newtonsoft.Json.Linq.JObject.Parse("{\"text\":\"안녕\",\"n\":2}");
        var packageObject = Newtonsoft.Json.Linq.JObject.Parse("{\"kind\":\"ping\",\"value\":[1,2]}");
        var packets = new (string label, object pack)[]
        {
            ("heartbeat", Make("PackHeartBeat")),
            ("loginreq", Make("PackLoginReq", ("WcID", "wc-01"), ("NickName", "테스터"))),
            ("loginreq-null", Make("PackLoginReq", ("WcID", null), ("NickName", null))),
            ("loginresp", Make("PackLoginResp", ("SessionID", "sess-42"))),
            ("cryptreq", Make("PackCryptReq", ("Exponent", new byte[] { 1, 2, 3 }), ("Modulus", new byte[] { 9, 8, 7, 6 }))),
            ("cryptresp", Make("PackCryptResp", ("KeyEncryptedS2C", new byte[] { 1, 2 }), ("KeyEncryptedC2S", new byte[] { 3, 4 }))),
            ("getallusersreq", Make("PackGetAllUsersReq")),
            ("getallusersresp", Make("PackGetAllUsersResp", ("Users", users))),
            ("getallusersresp-empty", Make("PackGetAllUsersResp", ("Users", Activator.CreateInstance(userListType)))),
            ("getserverinforeq", Make("PackGetServerInfoReq")),
            ("getserverinforesp", Make("PackGetServerInfoResp",
                ("Version", "1.2.3"),
                ("StartTimeUTC", new DateTime(2024, 1, 2, 3, 4, 5, DateTimeKind.Utc)),
                ("CurrentTimeUTC", new DateTime(2024, 2, 3, 4, 5, 6, 789, DateTimeKind.Utc)),
                ("UserCount", 17))),
            ("sendchat", Make("PackSendChat", ("Message", "안녕"), ("Group", EnumValue("ChatGroup", "Public")))),
            ("sendchat-null", Make("PackSendChat", ("Message", null), ("Group", EnumValue("ChatGroup", "Public")))),
            ("sendchat-object", Make("PackSendChat", ("Message", chatObject), ("Group", EnumValue("ChatGroup", "Public")))),
            ("sendchat-int", Make("PackSendChat", ("Message", 42), ("Group", EnumValue("ChatGroup", "Public")))),
            ("onchat", Make("PackOnChat", ("FromID", "uid-01"), ("Message", "안녕"), ("Group", EnumValue("ChatGroup", "Public")))),
            ("onchat-null", Make("PackOnChat", ("FromID", null), ("Message", null), ("Group", EnumValue("ChatGroup", "Public")))),
            ("onservermessage", Make("PackOnServerMessage",
                ("Type", EnumValue("MessageType", "Error")), ("Message", "점검 중"))),
            ("onservermessage-normal", Make("PackOnServerMessage",
                ("Type", EnumValue("MessageType", "Normal")), ("Message", packageObject))),
            ("custompackage", Make("PackCustomPackage",
                ("Target", EnumValue("SendTarget", "ExceptID")), ("ID", new[] { "uid-01", "uid-02" }), ("Package", packageObject))),
            ("custompackage-null", Make("PackCustomPackage",
                ("Target", EnumValue("SendTarget", "All")), ("ID", null), ("Package", null))),
            ("oncustompackage", Make("PackOnCustomPackage", ("FromID", "uid-02"), ("Package", packageObject))),
            ("userprofileupdatereq", Make("PackUserProfileUpdateReq", ("NickName", "새이름"))),
            ("onuserupdate", Make("PackOnUserUpdate",
                ("UpdateReason", EnumValue("UserUpdateReason", "Online")), ("UserInfo", user1))),
            ("onuserupdate-offline", Make("PackOnUserUpdate",
                ("UpdateReason", EnumValue("UserUpdateReason", "Offline")), ("UserInfo", user2))),
        };

        var cases = new List<object>();
        foreach (var (label, pack) in packets)
        {
            var json = Newtonsoft.Json.JsonConvert.SerializeObject(pack, settings);
            var body = Encoding.UTF8.GetBytes(json);
            var buffer = new byte[body.Length + 2];
            buffer[0] = (byte)body.Length;
            buffer[1] = (byte)(body.Length >> 8);
            body.CopyTo(buffer, 2);

            // 실제 역직렬화 → 재직렬화. Rust 디코더가 같은 타입/JSON을 내는지 확인한다.
            var decoded = Newtonsoft.Json.JsonConvert.DeserializeObject(json, settings);
            var decodedJson = Newtonsoft.Json.JsonConvert.SerializeObject(decoded, settings);
            var decodedType = decoded?.GetType().FullName;
            var byteArrays = new List<object>();
            if (decoded != null)
            {
                foreach (var prop in decoded.GetType().GetProperties())
                {
                    if (prop.PropertyType == typeof(byte[]))
                    {
                        var bytes = (byte[])prop.GetValue(decoded);
                        byteArrays.Add(new { prop = prop.Name, hex = Convert.ToHexString(bytes ?? Array.Empty<byte>()).ToLowerInvariant() });
                    }
                }
            }
            cases.Add(new
            {
                label,
                type = pack.GetType().FullName,
                json,
                hex = Convert.ToHexString(buffer).ToLowerInvariant(),
                len = buffer.Length,
                decoded_type = decodedType,
                decoded_json = decodedJson,
                byte_arrays = byteArrays,
            });
        }

        // `[JsonObject("id")]` 가 붙은 모든 타입 = TypeNameBinder 등록표.
        var binderTable = contractNames
            .Select(name =>
            {
                var t = asm.GetType("WzComparerR2.Network.Contracts." + name);
                var attr = t.GetCustomAttribute<Newtonsoft.Json.JsonObjectAttribute>(false);
                return new { id = attr.Id, name = t.Name, full_name = t.FullName };
            })
            .OrderBy(x => x.id, StringComparer.Ordinal)
            .ToList();

        // `ByteArrayConverter` 역직렬화 확인 — base64 → byte[].
        var byteDecode = new List<object>();
        foreach (var (label, json) in new[]
        {
            ("cryptreq", "{\"$type\":\"1\",\"Exponent\":\"AQID\",\"Modulus\":\"CQgHBg==\"}"),
            ("cryptresp", "{\"$type\":\"2\",\"KeyEncryptedS2C\":\"AQI=\",\"KeyEncryptedC2S\":\"AwQ=\"}"),
            ("cryptreq-empty", "{\"$type\":\"1\",\"Exponent\":\"\",\"Modulus\":null}"),
        })
        {
            var obj = Newtonsoft.Json.JsonConvert.DeserializeObject(json, settings);
            foreach (var prop in obj.GetType().GetProperties())
            {
                if (prop.PropertyType != typeof(byte[])) continue;
                var bytes = (byte[])prop.GetValue(obj);
                byteDecode.Add(new
                {
                    label,
                    prop = prop.Name,
                    is_null = bytes == null,
                    hex = bytes == null ? null : Convert.ToHexString(bytes).ToLowerInvariant(),
                });
            }
        }

        Console.WriteLine(JsonSerializer.Serialize(
            new { binder = binderTable, cases, byte_decode = byteDecode },
            new JsonSerializerOptions { WriteIndented = true }));
    }

    sealed class NetByteArrayConverter : Newtonsoft.Json.JsonConverter
    {
        public override bool CanConvert(Type objectType) => objectType == typeof(byte[]);
        public override object ReadJson(Newtonsoft.Json.JsonReader reader, Type objectType, object existingValue, Newtonsoft.Json.JsonSerializer serializer)
            => null;
        public override void WriteJson(Newtonsoft.Json.JsonWriter writer, object value, Newtonsoft.Json.JsonSerializer serializer)
            => writer.WriteValue(Convert.ToBase64String((byte[])value));
    }
    static void CharaTooltips(string npcWzPath, string reactorWzPath, string stringWzPath, string etcWzPath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var etc = new Wz_Structure(); etc.Load(etcWzPath);
        var linker = new StringLinker();
        LinkerCompat.Load(linker, str.wz_files[0], null, etc.wz_files[0]);
        var locImage = etc.WzNode.Nodes.FirstOrDefault(n => n.Text == "NpcLocation.img")?.Value as Wz_Image;
        locImage?.TryExtract();
        var rows = new List<object>();

        string MapName(int mapId)
        {
            linker.StringMap.TryGetValue(mapId, out var msr);
            return msr?.Name ?? "null";
        }

        var npc = new Wz_Structure(); npc.Load(npcWzPath);
        foreach (Wz_Node n in npc.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            var idText = n.Text.Replace(".img", "");
            if (!int.TryParse(idText, out int npcId)) continue;
            if (!img.TryExtract()) continue;
            linker.StringNpc.TryGetValue(npcId, out var sr);
            var lines = new List<string> { sr?.Name ?? "(null)", $"ID:{npcId}", "등장위치 :" };
            var locNode = locImage?.Node.Nodes[npcId.ToString()];
            int locCount = 0;
            if (locNode != null)
            {
                foreach (Wz_Node mapNode in locNode.Nodes)
                {
                    string mapName = null;
                    if (int.TryParse(mapNode.Text, out int mapId)) mapName = MapName(mapId);
                    lines.Add($" {mapName ?? "null"}({mapNode.Text})");
                    locCount++;
                }
            }
            if (locCount == 0) lines.Add(" 불명");
            rows.Add(new { kind = "npc", id = npcId, name = sr?.Name, lines });
        }

        var reactor = new Wz_Structure(); reactor.Load(reactorWzPath);
        foreach (Wz_Node n in reactor.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            if (!img.TryExtract()) continue;
            var idText = n.Text.Replace(".img", "");
            if (!int.TryParse(idText, out int rid)) continue;
            var node = img.Node;
            var info = node.Nodes["info"];
            var name = info?.Nodes["viewName"]?.Value?.ToString()
                ?? info?.Nodes["name"]?.Value?.ToString()
                ?? info?.Nodes["info"]?.Value?.ToString();
            var action = node.Nodes["action"]?.Value?.ToString();
            int clip = 0;
            while (node.Nodes[clip.ToString()] != null) clip++;
            var lines = new List<string> { $"이름: {(string.IsNullOrEmpty(name) ? "(null)" : name)}", $"클립: {clip}개" };
            if (!string.IsNullOrEmpty(action)) lines.Add($"액션: {action}");
            rows.Add(new { kind = "reactor", id = rid, name, action, clip_count = clip, lines });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static object ParseDamageSkinSection(Wz_Node node)
    {
        var keys = new List<string>();
        int numberSpace = 0, dotSpace = 0;
        bool bottomFix = false;
        foreach (Wz_Node d in node.Nodes)
        {
            if (d.Value is Wz_Uol || d.Value is Wz_Png)
            {
                keys.Add(d.Text);
                continue;
            }
            if (d.Nodes.Count > 1)
            {
                if (d.Nodes.Any(x => x.Value is Wz_Uol || x.Value is Wz_Png)) keys.Add(d.Text);
                continue;
            }
            switch (d.Text)
            {
                case "numberSpace": numberSpace = Convert.ToInt32(d.Value); break;
                case "bottomFix": bottomFix = Convert.ToInt32(d.Value) > 0; break;
                case "dotSpace": dotSpace = Convert.ToInt32(d.Value); break;
            }
        }
        keys.Sort(StringComparer.Ordinal);
        return new { keys, number_space = numberSpace, bottom_fix = bottomFix, dot_space = dotSpace };
    }
    static void AddDamageSkinEffect(Wz_Node effect, Dictionary<string, object> sections, ref string customType)
    {
        switch (effect.Text)
        {
            case "NoRed0":
            case "NoRed1":
            case "NoCri0":
            case "NoCri1":
                sections[effect.Text] = ParseDamageSkinSection(effect);
                break;
            case "NoCustom":
                foreach (Wz_Node sub in effect.Nodes)
                {
                    if (sub.Text == "customType") customType = sub.Value?.ToString();
                    else sections[sub.Text] = ParseDamageSkinSection(sub);
                }
                break;
        }
    }
    static void DamageSkinModel(string etcWzPath, string imageName)
    {
        var st = new Wz_Structure(); st.Load(etcWzPath);
        var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == imageName);
        if (imgNode?.Value is not Wz_Image img || !img.TryExtract())
        {
            Console.WriteLine("{\"error\":\"image not found\"}");
            return;
        }
        var rows = new List<object>();
        foreach (Wz_Node n in img.Node.Nodes)
        {
            if (!int.TryParse(n.Text, out int id)) continue;
            string desc = null, customType = null;
            int extractId = 0;
            bool hasSample = false;
            var sections = new Dictionary<string, object>();
            foreach (Wz_Node sub in n.Nodes)
            {
                switch (sub.Text)
                {
                    case "desc": desc = sub.Value?.ToString(); break;
                    case "extractID": extractId = Convert.ToInt32(sub.Value); break;
                    case "sample": hasSample = true; break;
                    case "effect":
                        foreach (Wz_Node effect in sub.Nodes) AddDamageSkinEffect(effect, sections, ref customType);
                        break;
                    case "NoRed0":
                    case "NoRed1":
                    case "NoCri0":
                    case "NoCri1":
                    case "NoCustom":
                        AddDamageSkinEffect(sub, sections, ref customType);
                        break;
                }
            }
            rows.Add(new {
                id,
                desc,
                extract_id = extractId,
                custom_type = customType,
                has_sample = hasSample,
                sections = sections.OrderBy(kv => kv.Key, StringComparer.Ordinal)
                    .ToDictionary(kv => kv.Key, kv => kv.Value),
            });
        }
        rows.Sort((a, b) => ((int)a.GetType().GetProperty("id").GetValue(a))
            .CompareTo((int)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static object DataInfoToObj(object info)
    {
        var t = info.GetType();
        return new Dictionary<string, object>
        {
            ["name"] = t.GetProperty("Name").GetValue(info),
            ["bits"] = t.GetProperty("Bits").GetValue(info),
            ["expand_offset"] = t.GetProperty("ExpandOffset").GetValue(info),
            ["subitems"] = ((System.Collections.IEnumerable)t.GetProperty("SubItems").GetValue(info))
                .Cast<object>().Select(DataInfoToObj).ToList(),
        };
    }
    static object GetAvatarStructure(int version)
    {
        var asm = typeof(WzComparerR2.CharaSim.Item).Assembly;
        var type = asm.GetType("WzComparerR2.OpenAPI.AvatarCodeStructure");
        var dict = (System.Collections.IDictionary)type.GetField("Structure",
            System.Reflection.BindingFlags.Static | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.NonPublic).GetValue(null);
        var list = (System.Collections.IEnumerable)dict[version];
        return list.Cast<object>().Select(DataInfoToObj).ToList();
    }
    static void AvatarStructure(int version)
    {
        Console.WriteLine(JsonSerializer.Serialize(GetAvatarStructure(version), new JsonSerializerOptions { WriteIndented = true }));
    }
    static void AvatarUnpack(int version, string packHex)
    {
        var asm = typeof(WzComparerR2.CharaSim.Item).Assembly;
        var unpackedType = asm.GetType("WzComparerR2.OpenAPI.UnpackedAvatarData");
        var obj = Activator.CreateInstance(unpackedType, version);
        var utils = asm.GetType("WzComparerR2.OpenAPI.Utils");
        var unpack = utils.GetMethod("Unpack");
        unpack.Invoke(null, new object[] { obj, Convert.FromHexString(packHex) });
        var list = (System.Collections.IEnumerable)unpackedType.GetProperty("Unpacked").GetValue(obj);
        var rows = list.Cast<object>().Select(i =>
        {
            var t = i.GetType();
            return new {
                name = t.GetProperty("Name").GetValue(i),
                bits = t.GetProperty("Bits").GetValue(i),
                value = t.GetProperty("Value").GetValue(i),
            };
        }).ToList();
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void MapTooltips(string mapWzPath, string stringWzPath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        LinkerCompat.Load(linker, str.wz_files[0], null, null);
        var st = new Wz_Structure(); st.Load(mapWzPath);
        var rows = new List<object>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            if (!img.TryExtract()) continue;
            var map = WzComparerR2.CharaSim.Map.CreateFromNode(img.Node, null);
            if (map == null) continue;
            linker.StringMap.TryGetValue(map.MapID, out var sr);
            if (sr == null && map.Link != null) linker.StringMap.TryGetValue(map.Link.Value, out sr);
            string MobName(int id) => linker.StringMob.TryGetValue(id, out var m) ? m.Name : null;
            string NpcName(int id) => linker.StringNpc.TryGetValue(id, out var m) ? m.Name : null;
            rows.Add(new {
                id = map.MapID,
                link = map.Link,
                barrier = map.Barrier,
                barrier_arc = map.BarrierArc,
                barrier_aut = map.BarrierAut,
                map_mark = map.MapMark,
                bgm = map.Bgm,
                street = sr?.StreetName ?? "(null)",
                map_name = sr?.MapName ?? "(null)",
                id_text = $"ID:{map.MapID}",
                desc = string.IsNullOrEmpty(sr?["mapDesc"]) ? null : sr["mapDesc"],
                bgm_text = string.IsNullOrEmpty(map.Bgm) ? null : map.Bgm,
                mobs = map.Mobs.Select(id => new object[] { id, MobName(id) ?? "(null)" }).ToList(),
                npcs = map.Npcs.Select(id => new object[] { id, NpcName(id) ?? "(null)" }).ToList(),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void QuestTooltips(string questWzPath)
    {
        var st = new Wz_Structure(); st.Load(questWzPath);
        var rows = new List<object>();
        foreach (Wz_Node n in st.WzNode.Nodes)
        {
            if (n.Value is not Wz_Image img) continue;
            if (!int.TryParse(n.Text.Replace(".img", ""), out int id)) continue;
            if (!img.TryExtract()) continue;
            var node = img.Node;
            string name = null;
            var desc = new string[] { null, null, null };
            bool blocked = false;
            string demandBase = null;
            Wz_Node recommendNode = null;
            var info = node.Nodes["QuestInfo"];
            if (info != null)
            {
                name = info.Nodes["name"]?.Value?.ToString();
                for (int i = 0; i < 3; i++) desc[i] = info.Nodes[i.ToString()]?.Value?.ToString();
                blocked = Convert.ToInt32(info.Nodes["blocked"]?.Value ?? 0) == 1;
                demandBase = info.Nodes["demand"]?.Nodes["base"]?.Value?.ToString();
                recommendNode = info.Nodes["recommend"];
            }
            int lvmin = 0, lvmax = 0;
            bool lvLimit = false;
            int check1Npc = 0;
            var check1Items = new List<object>();
            var infoex = new List<object>();
            var check = node.Nodes["Check"];
            if (check?.Nodes["0"] is Wz_Node c0)
            {
                lvmin = Convert.ToInt32(c0.Nodes["lvmin"]?.Value ?? 0);
                lvmax = Convert.ToInt32(c0.Nodes["lvmax"]?.Value ?? 0);
            }
            if (check?.Nodes["1"] is Wz_Node c1)
            {
                check1Npc = Convert.ToInt32(c1.Nodes["npc"]?.Value ?? 0);
                foreach (var kind in new[] { "mob", "item" })
                {
                    var group = c1.Nodes[kind];
                    if (group == null) continue;
                    foreach (Wz_Node sub in group.Nodes)
                    {
                        check1Items.Add(new {
                            key = kind + sub.Text,
                            id = Convert.ToInt32(sub.Nodes["id"]?.Value ?? 0),
                            count = Convert.ToInt32(sub.Nodes["count"]?.Value ?? 0),
                        });
                    }
                }
                var ie = c1.Nodes["infoex"];
                if (ie != null)
                {
                    var seen = new HashSet<string>();
                    foreach (Wz_Node sub in ie.Nodes)
                    {
                        var v = sub.Nodes["exVariable"]?.Value?.ToString() ?? "";
                        if (!seen.Add(v)) continue;
                        var cond = Convert.ToInt32(sub.Nodes["cond"]?.Value ?? 0);
                        infoex.Add(new object[] { v, cond > 0 });
                    }
                }
            }
            if (recommendNode != null)
            {
                lvmin = Convert.ToInt32(recommendNode.Nodes["lvmin"]?.Value ?? 0);
                var lvmaxNode = recommendNode.Nodes["lvmax"];
                if (lvmaxNode != null)
                {
                    lvmax = Convert.ToInt32(lvmaxNode.Value);
                    lvLimit = true;
                }
            }
            bool recommendExcept = recommendNode?.Nodes["except"] != null;
            var reward = WzComparerR2.CharaSim.QuestReward.CreateFromAct1Node(node.Nodes["Act"]?.Nodes["1"]);
            rows.Add(new {
                id,
                name,
                desc,
                blocked,
                lvmin,
                lvmax,
                lv_limit = lvLimit,
                recommend_except = recommendExcept,
                demand_base = demandBase,
                check1_npc = check1Npc,
                check1_items = check1Items,
                check1_infoex = infoex,
                act1_reward = new {
                    exp = reward.Exp,
                    meso = reward.Meso,
                    pop = reward.Pop,
                    pet_tameness = reward.PetTameness,
                    attr_exps = reward.AttrExps.Select(kv => new object[] { kv.Key, kv.Value }).ToList(),
                    items = reward.Items.Select(i => new { id = i.ID, count = i.Count, prob = i.Prob, job = i.Job, gender = i.Gender }).ToList(),
                    sps = reward.Sps.Select(s => new { sp = s.SP, jobs = s.Jobs }).ToList(),
                },
            });
        }
        rows.Sort((a, b) => ((int)a.GetType().GetProperty("id").GetValue(a))
            .CompareTo((int)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void PluginFiles(string dir)
    {
        var files = Directory.Exists(dir)
            ? Directory.GetFiles(dir, "WzComparerR2.*.dll", SearchOption.AllDirectories)
                .Select(Path.GetFileName).OrderBy(x => x, StringComparer.Ordinal).ToList()
            : new List<string>();
        Console.WriteLine(JsonSerializer.Serialize(files, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void ItemExtras(string dataRoot, string dir)
    {
        var rows = new List<object>();
        foreach (var file in Directory.GetFiles(Path.Combine(dataRoot, "Item", dir), "*.wz").OrderBy(x => x))
        {
            var st = new Wz_Structure(); st.Load(file);
            foreach (Wz_Node n in st.WzNode.Nodes)
            {
                if (n.Value is not Wz_Image img) continue;
                if (!img.TryExtract()) continue;
                foreach (Wz_Node item in img.Node.Nodes)
                {
                    var spec = item.Nodes["spec"];
                    if (spec == null) continue;
                    long? validDay = spec.Nodes["recipeValidDay"]?.Value is object v1 ? Convert.ToInt64(v1) : null;
                    long? useCount = spec.Nodes["recipeUseCount"]?.Value is object v2 ? Convert.ToInt64(v2) : null;
                    var lines = new List<string>();
                    if (validDay > 0) lines.Add($"( 제작 가능 기간 : {validDay}일 )");
                    if (useCount > 0) lines.Add($"( 제작 가능 횟수 : {useCount}회 )");
                    if (lines.Count == 0) continue;
                    rows.Add(new { id = item.Text, valid_day = validDay, use_count = useCount, lines });
                }
            }
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void ItemCashLines(string dataRoot, string dir)
    {
        var rows = new List<object>();
        foreach (var file in Directory.GetFiles(Path.Combine(dataRoot, "Item", dir), "*.wz").OrderBy(x => x))
        {
            var st = new Wz_Structure(); st.Load(file);
            foreach (Wz_Node n in st.WzNode.Nodes)
            {
                if (n.Value is not Wz_Image img) continue;
                if (!img.TryExtract()) continue;
                foreach (Wz_Node item in img.Node.Nodes)
                {
                    if (!int.TryParse(item.Text, out int id)) continue;
                    var info = item.Nodes["info"] ?? item;
                    long Get(string key) => info.Nodes[key]?.Value is object v ? Convert.ToInt64(v) : 0;
                    var lines = new List<string>();
                    if (id / 1000 == 5533)
                        lines.Add("\n\n#c더블 클릭 시 미리보기에서 상자 속 아이템들을 3초마다 차례로 확인할 수 있습니다.\n\n캐시 보관함에서 더블 클릭하여 사용 가능하며, 상자는 교환할 수 없습니다.\n상자에서 획득한 보상품은 타인과 교환할 수 없습니다.#");
                    if (Get("cash") != 0)
                    {
                        if (Get("noMoveToLocker") > 0)
                            lines.Add("\n#c캐시 보관함으로 이동시킬 수 없는 아이템입니다.#");
                        if (Get("onlyCash") > 0)
                            lines.Add("\n#c넥슨캐시로만 구매할 수 있습니다.#");
                        if (Get("cashTradeBlock") > 0)
                            lines.Add("\n#c이 아이템은 넥슨캐시로 구매 후에도 타인과의 교환이 제한됩니다.#");
                        else if (Get("tradeBlock") == 0
                            && !(id / 10000 == 501 || id / 10000 == 502 || id / 10000 == 516
                                 || id / 1000 == 5157 || id / 1000 == 5158))
                            lines.Add("\n#c넥슨캐시로 구매하면 사용 전 1회에 한해 타인과 교환 할 수 있습니다.#");
                    }
                    if (Get("flatRate") > 0) lines.Add("\n#c기간 정액제 아이템입니다.#");
                    if (Get("noScroll") > 0) lines.Add("#c펫 스킬 주문서와 펫작명하기를 사용할 수 없습니다.#");
                    if (Get("noRevive") > 0) lines.Add("#c생명의 물을 사용할 수 없습니다.#");
                    if (lines.Count == 0) continue;
                    rows.Add(new { id = item.Text, lines });
                }
            }
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void ItemTextExtras(string dataRoot, string dir, string stringWzPath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        LinkerCompat.Load(linker, str.wz_files[0], null, null);
        string NameOf(int id)
        {
            linker.StringItem.TryGetValue(id, out var sr);
            if (sr == null) linker.StringEqp.TryGetValue(id, out sr);
            return string.IsNullOrEmpty(sr?.Name) ? null : sr.Name;
        }
        string ReplaceDescTags(string text)
        {
            return System.Text.RegularExpressions.Regex.Replace(text, @"#(t)\s*(\d{1,9}).*?#", m =>
            {
                if (!int.TryParse(m.Groups[2].Value, out int id)) id = -1;
                return NameOf(id) ?? id.ToString();
            });
        }
        var rows = new List<object>();
        foreach (var file in Directory.GetFiles(Path.Combine(dataRoot, "Item", dir), "*.wz").OrderBy(x => x))
        {
            var st = new Wz_Structure(); st.Load(file);
            foreach (Wz_Node n in st.WzNode.Nodes)
            {
                if (n.Value is not Wz_Image img) continue;
                if (!img.TryExtract()) continue;
                foreach (Wz_Node item in img.Node.Nodes)
                {
                    if (!int.TryParse(item.Text, out int id)) continue;
                    linker.StringItem.TryGetValue(id, out var sr);
                    var raw = sr?["desc_leftalign"];
                    var replaced = string.IsNullOrEmpty(raw) ? null : ReplaceDescTags(raw);
                    var info = item.Nodes["info"] ?? item;
                    long point = info.Nodes["pointCost"]?.Value is object pv ? Convert.ToInt64(pv) : 0;
                    var pointLine = point > 0 ? $"· {point} 포인트" : null;
                    var cant = info.Nodes["cantAccountSharable"]?.Nodes["tooltip"]?.Value?.ToString();
                    if (string.IsNullOrEmpty(raw) && pointLine == null && string.IsNullOrEmpty(cant)) continue;
                    rows.Add(new {
                        id,
                        desc_leftalign = string.IsNullOrEmpty(raw) ? null : raw,
                        desc_leftalign_replaced = replaced,
                        point_cost = pointLine,
                        cant_account_sharable = string.IsNullOrEmpty(cant) ? null : cant,
                    });
                }
            }
        }
        rows.Sort((a, b) => ((int)a.GetType().GetProperty("id").GetValue(a))
            .CompareTo((int)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void ItemIncline(string dataRoot, string dir)
    {
        var rows = new List<object>();
        var types = new (string key, string label)[]
        {
            ("charismaEXP", "카리스마"), ("insightEXP", "통찰력"), ("willEXP", "의지"),
            ("craftEXP", "손재주"), ("senseEXP", "감성"), ("charmEXP", "매력"),
        };
        foreach (var file in Directory.GetFiles(Path.Combine(dataRoot, "Item", dir), "*.wz").OrderBy(x => x))
        {
            var st = new Wz_Structure(); st.Load(file);
            foreach (Wz_Node n in st.WzNode.Nodes)
            {
                if (n.Value is not Wz_Image img) continue;
                if (!img.TryExtract()) continue;
                foreach (Wz_Node item in img.Node.Nodes)
                {
                    if (!int.TryParse(item.Text, out int id)) continue;
                    var info = item.Nodes["info"] ?? item;
                    long Get(string key) => info.Nodes[key]?.Value is object v ? Convert.ToInt64(v) : 0;
                    string incline = null;
                    var joined = "";
                    foreach (var (key, label) in types)
                    {
                        var value = Get(key);
                        if (value > 0) joined += $", {label} {value}";
                    }
                    if (joined.Length > 0)
                        incline = "#c장착 시 1회에 한해 " + joined.Substring(2) + "의 경험치를 얻을 수 있습니다.(일일제한, 최대치 초과 시 제외)#";
                    string trade = null;
                    var tradeValue = Get("tradeAvailable");
                    if (tradeValue == 1)
                        trade = "#c" + "#c카르마의 가위 또는 실버 카르마의 가위를 사용하면 1회 교환이 가능하게 할 수 있습니다.#" + "#";
                    else if (tradeValue == 2)
                        trade = "#c" + "#c플래티넘 카르마의 가위를 사용하면 1회 교환이 가능하게 할 수 있습니다.#" + "#";
                    if (incline == null && trade == null) continue;
                    rows.Add(new { id, incline, trade_available = trade });
                }
            }
        }
        rows.Sort((a, b) => ((int)a.GetType().GetProperty("id").GetValue(a))
            .CompareTo((int)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void PluginEntries(string dllPath)
    {
        var asm = System.Reflection.Assembly.LoadFrom(dllPath);
        string Attr<T>() where T : Attribute
        {
            var a = (T)Attribute.GetCustomAttribute(asm, typeof(T));
            return a switch
            {
                AssemblyTitleAttribute t => t.Title,
                AssemblyCompanyAttribute c => c.Company,
                AssemblyInformationalVersionAttribute i => i.InformationalVersion,
                AssemblyFileVersionAttribute f => f.Version,
                _ => null,
            };
        }
        var baseType = typeof(WzComparerR2.PluginBase.PluginEntry);
        var types = asm.GetExportedTypes()
            .Where(t => t.IsSubclassOf(baseType) && !t.IsAbstract)
            .Select(t => t.FullName)
            .OrderBy(x => x, StringComparer.Ordinal)
            .ToList();
        Console.WriteLine(JsonSerializer.Serialize(new {
            name = asm.GetName().Name,
            version = asm.GetName().Version?.ToString(),
            title = Attr<AssemblyTitleAttribute>(),
            company = Attr<AssemblyCompanyAttribute>(),
            informational = Attr<AssemblyInformationalVersionAttribute>(),
            file_version = Attr<AssemblyFileVersionAttribute>(),
            plugin_types = types,
        }, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void ItemRecipeReq(string dataRoot, string dir, string stringWzPath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        LinkerCompat.Load(linker, str.wz_files[0], null, null);
        var rows = new List<object>();
        foreach (var file in Directory.GetFiles(Path.Combine(dataRoot, "Item", dir), "*.wz").OrderBy(x => x))
        {
            var st = new Wz_Structure(); st.Load(file);
            foreach (Wz_Node n in st.WzNode.Nodes)
            {
                if (n.Value is not Wz_Image img) continue;
                if (!img.TryExtract()) continue;
                foreach (Wz_Node item in img.Node.Nodes)
                {
                    if (!int.TryParse(item.Text, out int id)) continue;
                    var spec = item.Nodes["spec"];
                    var recipeNode = spec?.Nodes["recipe"];
                    if (recipeNode == null) continue;
                    var recipes = new List<long>();
                    if (recipeNode.Nodes.Count == 0)
                    {
                        if (recipeNode.Value != null) recipes.Add(Convert.ToInt64(recipeNode.Value));
                    }
                    else
                    {
                        foreach (Wz_Node r in recipeNode.Nodes)
                            if (r.Value != null) recipes.Add(Convert.ToInt64(r.Value));
                    }
                    if (recipes.Count == 0) continue;
                    long? reqSkill = spec.Nodes["reqSkill"]?.Value is object v1 ? Convert.ToInt64(v1) : null;
                    long? reqLevel = spec.Nodes["reqSkillLevel"]?.Value is object v2 ? Convert.ToInt64(v2) : null;
                    var effectiveSkill = reqSkill ?? (recipes[0] / 10000 * 10000);
                    linker.StringSkill.TryGetValue((int)effectiveSkill, out var skr);
                    var name = string.IsNullOrEmpty(skr?.Name) ? "(null)" : skr.Name;
                    if (name == "장비제작") name = "장비 제작";
                    else if (name == "장신구제작") name = "장신구 제작";
                    var lines = new List<string> { "< 사용 제한조건 >", $"· {name} {reqLevel ?? 1}레벨 이상" };
                    rows.Add(new {
                        id,
                        recipes,
                        req_skill = reqSkill,
                        req_skill_level = reqLevel,
                        skill_name = skr?.Name,
                        lines,
                    });
                }
            }
        }
        rows.Sort((a, b) => ((int)a.GetType().GetProperty("id").GetValue(a))
            .CompareTo((int)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void ItemExpire(string dataRoot, string dir)
    {
        var rows = new List<object>();
        foreach (var file in Directory.GetFiles(Path.Combine(dataRoot, "Item", dir), "*.wz").OrderBy(x => x))
        {
            var st = new Wz_Structure(); st.Load(file);
            foreach (Wz_Node n in st.WzNode.Nodes)
            {
                if (n.Value is not Wz_Image img) continue;
                if (!img.TryExtract()) continue;
                foreach (Wz_Node item in img.Node.Nodes)
                {
                    if (!int.TryParse(item.Text, out int id)) continue;
                    var info = item.Nodes["info"];
                    if (info == null) continue;
                    var from = info.Nodes["consumableFrom"]?.Value?.ToString();
                    var end = info.Nodes["endUseDate"]?.Value?.ToString();
                    var lines = new List<string>();
                    // 원본은 길이 검증이 없어 12자 미만에서 예외가 난다.
                    // 결정적 비교를 위해 유효한 값만 처리한다.
                    if (!string.IsNullOrEmpty(from) && from.Length >= 12 && from.All(char.IsDigit))
                        lines.Add($"{Convert.ToInt32(from.Substring(0, 4))}년 {Convert.ToInt32(from.Substring(4, 2))}월 {Convert.ToInt32(from.Substring(6, 2))}일 {Convert.ToInt32(from.Substring(8, 2)):D2}시 {Convert.ToInt32(from.Substring(10, 2)):D2}분부터 사용가능");
                    if (!string.IsNullOrEmpty(end) && end.Length >= 12 && end.All(char.IsDigit))
                        lines.Add($"{Convert.ToInt32(end.Substring(0, 4))}년 {Convert.ToInt32(end.Substring(4, 2))}월 {Convert.ToInt32(end.Substring(6, 2))}일 {Convert.ToInt32(end.Substring(8, 2)):D2}시 {Convert.ToInt32(end.Substring(10, 2)):D2}분까지 사용가능");
                    if (lines.Count == 0) continue;
                    rows.Add(new { id, consumable_from = string.IsNullOrEmpty(from) ? null : from, end_use_date = string.IsNullOrEmpty(end) ? null : end, lines });
                }
            }
        }
        rows.Sort((a, b) => ((int)a.GetType().GetProperty("id").GetValue(a))
            .CompareTo((int)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    // 원본 `WzComparerR2.Animation.FrameAnimator` / `Controls.AnimationRecoder`는
    // SharpDX(Texture2D) 의존 때문에 macOS에서 어셈블리 타입 로드가 실패한다.
    // 아래는 원본 소스의 **메서드 본문을 그대로 옮긴** 참조 구현이다.
    // (docs/parity-inventory.md 참고)
    static class AnimReference
    {
        // FrameAnimator.CreateTimeline
        public static int[] CreateTimeline(IEnumerable<int> delays)
        {
            var timeLine = new List<int>() { 0 };
            foreach (var ms in delays)
            {
                timeLine.Add(timeLine[timeLine.Count - 1] + ms);
            }
            return timeLine.ToArray();
        }

        // FrameAnimator.GetProcessFromTimeline
        public static int GetProcessFromTimeline(int[] timeline, int timeOffset, out float progress)
        {
            int index = Array.BinarySearch(timeline, timeOffset);
            progress = 0;
            if (index < 0)
            {
                index = ~index - 1;
                progress = (float)(timeOffset - timeline[index]) / (timeline[index + 1] - timeline[index]);
            }
            return index;
        }

        // AnimationRecoder.GetGifTimeLine
        public static int[] GetGifTimeLine(
            IReadOnlyList<(int Length, bool Animated)> frames,
            int preferredFrameDelay,
            int? maxFrameDelay = null)
        {
            if (preferredFrameDelay <= 0)
            {
                preferredFrameDelay = 1;
            }
            if (maxFrameDelay != null && maxFrameDelay < preferredFrameDelay)
            {
                maxFrameDelay = preferredFrameDelay;
            }

            var timeline = new List<int>();
            int totalLength = 0;
            foreach (var frame in frames)
            {
                totalLength += frame.Length;
                if (frame.Animated)
                {
                    for (int ms = frame.Length; ms > 0;)
                    {
                        if (ms >= preferredFrameDelay)
                        {
                            timeline.Add(preferredFrameDelay);
                            ms -= preferredFrameDelay;
                        }
                        else
                        {
                            if (timeline.Count > 0)
                            {
                                timeline[timeline.Count - 1] += ms;
                            }
                            else
                            {
                                timeline.Add(ms);
                            }
                            ms = 0;
                        }
                    }
                }
                else
                {
                    if (maxFrameDelay != null)
                    {
                        for (int ms = frame.Length; ms > 0;)
                        {
                            if (ms >= maxFrameDelay.Value)
                            {
                                timeline.Add(maxFrameDelay.Value);
                                ms -= maxFrameDelay.Value;
                            }
                            else
                            {
                                timeline.Add(ms);
                                ms = 0;
                            }
                        }
                    }
                    else
                    {
                        timeline.Add(frame.Length);
                    }
                }
            }
            _ = totalLength;
            return timeline.ToArray();
        }

        // AnimationRecoder.GetMaxLength
        public static int GetMaxLength(IEnumerable<(int Start, int End)> itemTimes)
        {
            return itemTimes.Select(item => item.End).DefaultIfEmpty(0).Max();
        }

        // AnimationControl.AddItem / AnimationRecoder item bookkeeping
        public static (int Start, int End) AddItemTimes(int start, int length, int end)
        {
            return (0 + start, Math.Max(length, end) + start);
        }

        // AnimationControl.UpdateTimeOffset
        public static int UpdateTimeOffset(
            int ms, int lastUpdateMs, int timeOffsetMs, int maxLength, int frameInterval)
        {
            int currentTime = lastUpdateMs + timeOffsetMs;
            var round = (10 - currentTime % 10) % 10;
            double offset = ms + round + lastUpdateMs + timeOffsetMs;
            offset = Math.Max(0, Math.Min((maxLength - frameInterval) / 10 * 10, offset));
            return (int)offset;
        }

        // AnimationControl.Update reset condition: curTime > maxLength - margin
        public static bool ShouldReset(int curTime, int maxLength, int margin)
        {
            return curTime > maxLength - margin;
        }

        // AnimationControl.GlobalScale (MathHelper.Clamp)
        public static float ClampScale(float value)
        {
            return Math.Min(10f, Math.Max(0.1f, value));
        }
    }

    static void AnimTimeline()
    {
        var delaySets = new List<int[]>
        {
            Array.Empty<int>(),
            new[] { 1 },
            new[] { 90 },
            new[] { 30, 30, 30 },
            new[] { 100, 1, 100 },
            new[] { 255, 0, 7 },
            new[] { 10, 20, 30, 40, 50 },
        };
        var timelines = new List<object>();
        foreach (var delays in delaySets)
        {
            timelines.Add(new { delays, timeline = AnimReference.CreateTimeline(delays) });
        }

        var probes = new List<object>();
        foreach (var delays in delaySets)
        {
            var arr = AnimReference.CreateTimeline(delays);
            if (arr.Length < 2) continue;
            int total = arr[arr.Length - 1];
            foreach (var t in new[] { 0, 1, total / 2, Math.Max(0, total - 1), total })
            {
                var idx = AnimReference.GetProcessFromTimeline(arr, t, out float progress);
                probes.Add(new { delays, t, index = idx, progress });
            }
        }

        var frameSets = new (int[] Len, bool[] Ani)[]
        {
            (new[] { 90 }, new[] { false }),
            (new[] { 90 }, new[] { true }),
            (new[] { 30, 30, 30 }, new[] { true, true, true }),
            (new[] { 100, 1, 100 }, new[] { true, true, true }),
            (new[] { 255, 5, 7 }, new[] { false, true, false }),
            (new[] { 10, 20, 30, 40, 50 }, new[] { true, false, true, false, true }),
        };
        var gifCases = new List<object>();
        foreach (var (len, ani) in frameSets)
        {
            var frames = len.Select((l, i) => (l, ani[i])).ToList();
            foreach (var preferred in new[] { 0, 1, 20, 90, 200 })
            {
                foreach (var max in new int?[] { null, 30, 300 })
                {
                    gifCases.Add(new
                    {
                        len,
                        ani,
                        preferred,
                        max,
                        timeline = AnimReference.GetGifTimeLine(frames, preferred, max),
                    });
                }
            }
        }

        var itemTimeCases = new List<object>();
        foreach (var (start, length, end) in new (int, int, int)[]
        {
            (0, 0, 0), (0, 90, 0), (0, 0, 120), (50, 30, 0), (50, 30, 200), (-5, 10, 0),
        })
        {
            var pair = AnimReference.AddItemTimes(start, length, end);
            itemTimeCases.Add(new
            {
                start, length, end,
                pair = new { start = pair.Start, end = pair.End },
            });
        }
        var maxLengthCases = new[]
        {
            Array.Empty<(int, int)>(),
            new[] { (0, 90) },
            new[] { (0, 90), (100, 250) },
            new[] { (5, 5), (0, 0) },
        }.Select(t => new
        {
            pairs = t.Select(p => new { start = p.Item1, end = p.Item2 }).ToList(),
            max = AnimReference.GetMaxLength(t),
        }).ToList();

        var offsetCases = new List<object>();
        foreach (var (ms, last, off, maxLen, interval) in new (int, int, int, int, int)[]
        {
            (10, 0, 0, 1000, 10), (5, 123, 7, 1000, 10), (-100, 50, 0, 1000, 10),
            (1000, 0, 0, 500, 10), (33, 1000, 500, 1200, 10),
        })
        {
            offsetCases.Add(new
            {
                ms, last, off, max_len = maxLen, interval,
                value = AnimReference.UpdateTimeOffset(ms, last, off, maxLen, interval),
            });
        }

        var resetCases = new (int Cur, int Max, int Margin)[]
        {
            (0, 100, 10), (90, 100, 10), (91, 100, 10), (100, 100, 10), (5, 0, 10),
        };
        var scaleCases = new[] { -1f, 0f, 0.05f, 0.1f, 0.5f, 1f, 10f, 42f }
            .Select(v => new { input = v, output = AnimReference.ClampScale(v) }).ToList();

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            timelines,
            probes,
            gif_cases = gifCases,
            item_time_cases = itemTimeCases,
            max_length_cases = maxLengthCases,
            time_offset_cases = offsetCases,
            reset_cases = resetCases.Select(c => new
            {
                cur = c.Cur, max = c.Max, margin = c.Margin,
                reset = AnimReference.ShouldReset(c.Cur, c.Max, c.Margin),
            }),
            scale_cases = scaleCases,
        }, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void MapPart(string dataRoot, int part, string stringWzPath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        LinkerCompat.Load(linker, str.wz_files[0], null, null);

        var parts = new string[][]
        {
            new[] { "Map0", "Map1", "Map2", "Map3" },
            new[] { "Map4", "Map5", "Map6", "Map7", "Map8" },
            new[] { "Map9" },
        };
        // own minimap + link per map id, across all partitions (원본은 Map/Map 전체를 연다)
        var entries = new Dictionary<int, (string dir, bool own, int? link)>();
        foreach (var dir in parts.SelectMany(x => x))
        {
            var dirPath = Path.Combine(dataRoot, "Map", "Map", dir);
            if (!Directory.Exists(dirPath)) continue;
            foreach (var file in Directory.GetFiles(dirPath, "*.wz").OrderBy(x => x))
            {
                var st = new Wz_Structure(); st.Load(file);
                foreach (Wz_Node n in st.WzNode.Nodes)
                {
                    if (n.Value is not Wz_Image img) continue;
                    var idText = n.Text.Replace(".img", "");
                    if (!int.TryParse(idText, out int id)) continue;
                    if (!img.TryExtract()) continue;
                    var own = img.Node.FindNodeByPath(@"miniMap\canvas") != null;
                    var linkNode = img.Node.FindNodeByPath(@"info\link");
                    int? link = linkNode?.Value is object v ? Convert.ToInt32(v) : null;
                    entries[id] = (dir, own, link);
                }
            }
        }

        var rows = new List<object>();
        foreach (var dir in parts[part - 1])
        {
            var dirPath = Path.Combine(dataRoot, "Map", "Map", dir);
            if (!Directory.Exists(dirPath)) continue;
            foreach (var file in Directory.GetFiles(dirPath, "*.wz").OrderBy(x => x))
            {
                var st = new Wz_Structure(); st.Load(file);
                foreach (Wz_Node n in st.WzNode.Nodes)
                {
                    if (n.Value is not Wz_Image img) continue;
                    var idText = n.Text.Replace(".img", "");
                    if (idText.Length == 0 || !idText.All(char.IsDigit)) continue;
                    if (!int.TryParse(idText, out int id)) continue;
                    if (!entries.TryGetValue(id, out var entry)) continue;
                    if (!img.TryExtract()) continue;
                    linker.StringMap.TryGetValue(id, out var sr);
                    string street = sr?.StreetName ?? "";
                    string mapName = sr?.MapName ?? "";
                    bool hasMini = entry.own;
                    if (!hasMini && entry.link != null)
                    {
                        var first = entry.link.Value.ToString();
                        var targetDir = "Map" + first.Substring(0, 1);
                        if (entries.TryGetValue(entry.link.Value, out var target))
                            hasMini = target.dir == targetDir && target.own;
                    }
                    rows.Add(new
                    {
                        id = idText,
                        street_name = street,
                        map_name = mapName,
                        has_minimap = hasMini,
                        link = entry.link,
                    });
                }
            }
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void MobPart(string dataRoot, int part, string stringWzPath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        LinkerCompat.Load(linker, str.wz_files[0], null, null);

        // Mob/<id>.img 존재 여부 + 필드 (원본은 열린 Mob 구조 전체를 검색)
        var found = new Dictionary<int, Wz_Node>();
        var files = Directory.GetFiles(Path.Combine(dataRoot, "Mob"), "*.wz", SearchOption.AllDirectories)
            .OrderBy(x => x, StringComparer.Ordinal).ToList();
        foreach (var file in files)
        {
            var st = new Wz_Structure(); st.Load(file);
            foreach (Wz_Node n in st.WzNode.Nodes)
            {
                if (n.Value is not Wz_Image img) continue;
                if (!int.TryParse(n.Text.Replace(".img", ""), out int id)) continue;
                if (found.ContainsKey(id)) continue;
                if (!img.TryExtract()) continue;
                found[id] = img.Node;
            }
        }

        bool Accept(int id)
        {
            int first = (id / 1000000) % 10;
            return part switch
            {
                1 => first != 8 && first != 9,
                2 => first == 8,
                3 => first == 9,
                _ => false,
            };
        }

        var rows = new List<object>();
        foreach (var kv in linker.StringMob)
        {
            int id = kv.Key;
            if (!found.TryGetValue(id, out var node)) continue;
            if (!Accept(id)) continue;
            rows.Add(new
            {
                id = id.ToString("D7"),
                name = kv.Value.Name ?? "",
                has_stand = node.Nodes["stand"] != null,
                has_fly = node.Nodes["fly"] != null,
                has_move = node.Nodes["move"] != null,
                has_hit = node.Nodes["hit1"] != null || node.Nodes["hit"] != null,
                has_die = node.Nodes["die1"] != null || node.Nodes["die"] != null,
                has_thumbnail = node.FindNodeByPath(@"info\thumbnail") != null,
                link = node.FindNodeByPath(@"info\link")?.Value is object lv ? Convert.ToInt32(lv) : (int?)null,
            });
        }
        rows.Sort((a, b) => string.CompareOrdinal(
            (string)a.GetType().GetProperty("id").GetValue(a),
            (string)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void SkillTooltips(string dataRoot, string stringWzPath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        LinkerCompat.Load(linker, str.wz_files[0], null, null);

        var files = Directory.GetFiles(Path.Combine(dataRoot, "Skill"), "*.wz", SearchOption.AllDirectories)
            .OrderBy(x => x, StringComparer.Ordinal).ToList();
        var seen = new HashSet<int>();
        var rows = new List<object>();
        foreach (var file in files)
        {
            var st = new Wz_Structure(); st.Load(file);
            foreach (Wz_Node imgNode in st.WzNode.Nodes)
            {
                if (imgNode.Value is not Wz_Image img) continue;
                if (!img.TryExtract()) continue;
                var skillRoot = img.Node.Nodes["skill"];
                if (skillRoot == null) continue;
                foreach (Wz_Node skill in skillRoot.Nodes)
                {
                    if (!int.TryParse(skill.Text, out int id)) continue;
                    if (!seen.Add(id)) continue;

                    var levelNode = skill.Nodes["level"];
                    int levelCount = 0;
                    if (levelNode != null)
                    {
                        while (levelNode.Nodes[(levelCount + 1).ToString()] != null) levelCount++;
                    }
                    bool preBB = levelCount > 0;
                    bool hyper = Convert.ToInt32(skill.Nodes["hyperStat"]?.Value ?? 0) != 0;
                    int maxLevel;
                    if (preBB)
                    {
                        maxLevel = levelCount;
                    }
                    else
                    {
                        var maxNode = skill.Nodes["common"]?.Nodes["maxLevel"];
                        maxLevel = maxNode?.Value is object mv ? Convert.ToInt32(mv) : 0;
                    }

                    int reqLevel = skill.Nodes["reqLev"]?.Value is object rv ? Convert.ToInt32(rv) : 0;
                    int reqAmount = 0;
                    var reqSkills = new List<object>();
                    var reqNode = skill.Nodes["req"];
                    if (reqNode != null)
                    {
                        foreach (Wz_Node entry in reqNode.Nodes)
                        {
                            if (entry.Text == "level") reqLevel = Convert.ToInt32(entry.Value);
                            else if (entry.Text == "reqAmount") reqAmount = Convert.ToInt32(entry.Value);
                            else if (int.TryParse(entry.Text, out int reqSkill))
                                reqSkills.Add(new { id = reqSkill, level = Convert.ToInt32(entry.Value) });
                        }
                    }

                    linker.StringSkill.TryGetValue(id, out var sr);
                    var name = string.IsNullOrEmpty(sr?.Name) ? "(null)" : sr.Name;
                    var lines = new List<string> { name };
                    if (hyper) lines.Add($"[최대 레벨 : {maxLevel}]");
                    else if (!preBB) lines.Add($"[마스터 레벨 : {maxLevel}]");

                    rows.Add(new
                    {
                        id,
                        name,
                        max_level = maxLevel,
                        pre_bb = preBB,
                        hyper_stat = hyper,
                        req_level = reqLevel,
                        req_amount = reqAmount,
                        req_skills = reqSkills,
                        desc = sr?.Desc,
                        lines,
                    });
                }
            }
        }
        rows.Sort((a, b) => ((int)a.GetType().GetProperty("id").GetValue(a))
            .CompareTo((int)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    // 원본 `LuaSandbox.InitLuaEnv`의 package.path 구성 부분을 그대로 옮긴
    // 참조 구현. 원본 타입은 NLua(Lua 5.1 네이티브) + WinForms
    // (`Application.StartupPath`)에 묶여 macOS에서 로드할 수 없다.
    static string[] LuaPackagePath(string scriptBaseDir, string pluginBaseDir, string wcR2Folder, string cwd)
    {
        var packagePath = new List<string>(16);
        foreach (var baseDir in new[] { scriptBaseDir, pluginBaseDir, wcR2Folder })
        {
            if (!string.IsNullOrEmpty(baseDir))
            {
                packagePath.Add(Path.Combine(baseDir, "?.lua"));
                packagePath.Add(Path.Combine(baseDir, "?", "init.lua"));
                packagePath.Add(Path.Combine(baseDir, "lua", "?.lua"));
                packagePath.Add(Path.Combine(baseDir, "lua", "?", "init.lua"));
            }
        }
        packagePath.Add(Path.Combine(cwd, "?.lua"));
        packagePath.Add(Path.Combine(cwd, "?", "init.lua"));
        return packagePath.Distinct().ToArray();
    }
    static void LuaPath(string scriptBaseDir, string pluginBaseDir, string wcR2Folder, string cwd)
    {
        var entries = LuaPackagePath(scriptBaseDir, pluginBaseDir, wcR2Folder, cwd);
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            entries,
            joined = string.Join(";", entries),
        }, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void PluginActivate(string dllPath, string pluginBasePath)
    {
        var pluginAsm = System.Reflection.Assembly.LoadFrom(pluginBasePath);
        var contextType = pluginAsm.GetType("WzComparerR2.PluginBase.PluginContext")!;
        var entryType = pluginAsm.GetType("WzComparerR2.PluginBase.PluginEntry")!;
        object context = null;
        string contextError = null;
        try
        {
            context = Activator.CreateInstance(contextType,
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic,
                null, new object[] { null }, null);
        }
        catch (Exception ex)
        {
            contextError = ex.GetType().Name + ": " + ex.Message;
        }

        var asm = System.Reflection.Assembly.LoadFrom(dllPath);
        var rows = new List<object>();
        foreach (var type in asm.GetExportedTypes()
            .Where(t => t.IsSubclassOf(entryType) && !t.IsAbstract)
            .OrderBy(t => t.FullName, StringComparer.Ordinal))
        {
            string error = null;
            string name = null, author = null, version = null, fileVersion = null;
            try
            {
                var instance = Activator.CreateInstance(type, new[] { context })!;
                var entry = (WzComparerR2.PluginBase.PluginEntry)instance;
                name = entry.Name;
                author = entry.Author;
                version = entry.Version;
                fileVersion = entry.FileVersion;
            }
            catch (Exception ex)
            {
                error = ex.GetType().Name + ": " + ex.Message;
            }
            rows.Add(new
            {
                type = type.FullName,
                name,
                author,
                version,
                file_version = fileVersion,
                error,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            context_created = context != null,
            context_error = contextError,
            entries = rows,
        }, new JsonSerializerOptions { WriteIndented = true }));
    }
    static void ItemCosmeticEulo(string dataRoot, string stringWzPath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        LinkerCompat.Load(linker, str.wz_files[0], null, null);

        var rows = new List<object>();
        foreach (var dir in new[] { "Cash", "Consume", "Install", "Etc", "Special", "Pet" })
        {
            var dirPath = Path.Combine(dataRoot, "Item", dir);
            if (!Directory.Exists(dirPath)) continue;
            foreach (var file in Directory.GetFiles(dirPath, "*.wz").OrderBy(x => x, StringComparer.Ordinal))
            {
                var st = new Wz_Structure(); st.Load(file);
                foreach (Wz_Node n in st.WzNode.Nodes)
                {
                    if (n.Value is not Wz_Image img) continue;
                    if (!img.TryExtract()) continue;
                    foreach (Wz_Node item in img.Node.Nodes)
                    {
                        if (!int.TryParse(item.Text, out int id)) continue;
                        var cosmeticNode = item.FindNodeByPath(@"spec\cosmetic");
                        if (cosmeticNode?.Value == null) continue;
                        int cosmeticId = Convert.ToInt32(cosmeticNode.Value);
                        linker.StringItem.TryGetValue(id, out var sr);
                        var desc = sr?.Desc;
                        if (desc == null || !desc.Contains("#cosmetic_EULO#")) continue;

                        int gender = WzComparerR2.CharaSim.Gear.GetGender(cosmeticId);
                        linker.StringEqp.TryGetValue(cosmeticId, out var eqp);
                        var name = $"#c{eqp?.Name ?? "(null)"}{(gender == 0 ? "(남)" : (gender == 1 ? "(여)" : ""))}#";
                        int last = (name.LastOrDefault(c => c >= '가' && c <= '힣') - '가') % 28;
                        name += ((last == 0 || last == 8 ? "" : "으") + "로");
                        // AvatarCanvas.HairColor 8종
                        foreach (var color in new[] { "검은색", "빨간색", "주황색", "노란색",
                                                     "초록색", "파란색", "보라색", "갈색" })
                        {
                            name = name.Replace($"{color} ", "");
                        }
                        rows.Add(new
                        {
                            id,
                            cosmetic_id = cosmeticId,
                            gender,
                            eqp_name = eqp?.Name,
                            replacement = name,
                            replaced = desc.Replace("#cosmetic_EULO#", name),
                        });
                    }
                }
            }
        }
        rows.Sort((a, b) => ((int)a.GetType().GetProperty("id").GetValue(a))
            .CompareTo((int)b.GetType().GetProperty("id").GetValue(b)));
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    // 원본 `DataGrid.SaveBin`/`LoadBin`의 직렬화 루프를 그대로 옮기되,
    // WinForms `DataGridView` 대신 행/셀 값을 직접 쓴다. BinaryWriter/Reader는
    // 실제 .NET 구현을 쓴다. PNG는 `MemoryStream.GetBuffer()`(용량) 대신
    // 정확한 길이를 써서 플랫폼 의존 패딩을 제거한다(docs 참고).
    static void Db2Bin()
    {
        var rows = new List<(string id, byte[] png)>
        {
            ("가", new byte[] { 1, 2, 3 }),
            ("나", Enumerable.Repeat((byte)0xFF, 300).ToArray()),
            ("다", Array.Empty<byte>()),
        };
        var ms = new MemoryStream();
        var writer = new BinaryWriter(ms, System.Text.Encoding.UTF8, true);
        writer.Write(2);
        writer.Write(rows.Count);
        foreach (var (id, png) in rows)
        {
            writer.Write("str");
            writer.Write(id);
            writer.Write("Bitmap");
            writer.Write(png.Length);
            writer.Write(png);
        }
        writer.Flush();
        var bytes = ms.ToArray();

        var reader = new BinaryReader(new MemoryStream(bytes), System.Text.Encoding.UTF8, true);
        int n = reader.ReadInt32();
        int m = reader.ReadInt32();
        var parsed = new List<object>();
        for (int i = 0; i <= m - 2; i++)
        {
            var cells = new List<object>();
            for (int j = 0; j <= n - 1; j++)
            {
                if (reader.ReadString() == "str")
                    cells.Add(reader.ReadString());
                else
                {
                    var len = reader.ReadInt32();
                    cells.Add(Convert.ToHexString(reader.ReadBytes(len)).ToLowerInvariant());
                }
            }
            parsed.Add(cells);
        }
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            columns = 2,
            declared_rows = rows.Count,
            bin_base64 = Convert.ToBase64String(bytes),
            parsed_rows = parsed,
            parsed_row_count = parsed.Count,
        }, new JsonSerializerOptions { WriteIndented = true }));
    }
    // 원본 `WzComparerR2.Text.TextRenderer<TFont>`를 **그대로 상속**해
    // 측정 함수만 결정적으로 바꾼다. 즉 레이아웃 루프는 실제 원본 코드다.
    sealed class TextLayoutProbe : WzComparerR2.Text.TextRenderer<string>
    {
        public List<(int start, int len, int x, int y)> Rects = new();
        public int EndY;
        public static int Measure(string s) => s.Length * 7;

        protected override void MeasureRuns(List<WzComparerR2.Text.Run> runs)
        {
            int x = 0;
            foreach (var run in runs)
            {
                if (run.IsBreakLine)
                {
                    run.X = x;
                    run.Length = 0;
                }
                else
                {
                    run.X = x;
                    run.Width = Measure(this.sb.ToString(run.StartIndex, run.Length));
                    x += run.Width;
                }
            }
        }

        protected override System.Drawing.Rectangle[] MeasureChars(int startIndex, int length)
        {
            var regions = new System.Drawing.Rectangle[length];
            int x = 0;
            for (int i = 0; i < length; i++)
            {
                int w = Measure(this.sb[startIndex + i].ToString());
                regions[i] = new System.Drawing.Rectangle(x, 0, w, 16);
                x += w;
            }
            return regions;
        }

        protected override void Flush(System.Text.StringBuilder sb, int startIndex, int length,
            int x, int y, string ColorID, string FontID, string ImageID, int imageWidth, int imageHeight)
        {
            Rects.Add((startIndex, length, x, y));
        }

        public void Run(string text, int width, int y, int height, WzComparerR2.Text.TextAlignment align)
        {
            Rects.Clear();
            int yy = y;
            this.WordWrapEnabled = false;
            this.DrawPlainText(text, "", width, ref yy, height, align);
            EndY = yy;
        }
    }

    static void TextLayout()
    {
        var cases = new (string text, int width, int y, int height, WzComparerR2.Text.TextAlignment align)[]
        {
            ("hello world", 50, 0, 16, WzComparerR2.Text.TextAlignment.Left),
            ("동해물과 백두산이 마르고 닳도록", 60, 0, 16, WzComparerR2.Text.TextAlignment.Left),
            ("abcdefghij", 21, 0, 16, WzComparerR2.Text.TextAlignment.Left),
            ("ab\ncd", 1000, 5, 16, WzComparerR2.Text.TextAlignment.Left),
            ("가나다라마바사아자차", 35, 3, 18, WzComparerR2.Text.TextAlignment.Center),
            ("가나다라마바사아자차", 35, 3, 18, WzComparerR2.Text.TextAlignment.Right),
            ("a,b,c,d,e", 20, 0, 16, WzComparerR2.Text.TextAlignment.Left),
            ("  spaced  ", 30, 0, 16, WzComparerR2.Text.TextAlignment.Left),
            ("", 40, 0, 16, WzComparerR2.Text.TextAlignment.Left),
            ("줄1\r\n줄2\r줄3\n줄4", 1000, 0, 16, WzComparerR2.Text.TextAlignment.Left),
            ("가나", 100, 0, 16, WzComparerR2.Text.TextAlignment.Center),
            ("가나", 100, 0, 16, WzComparerR2.Text.TextAlignment.Right),
        };
        var probe = new TextLayoutProbe();
        var rows = new List<object>();
        foreach (var (text, width, y, height, align) in cases)
        {
            probe.Run(text, width, y, height, align);
            rows.Add(new
            {
                text,
                width,
                start_y = y,
                line_height = height,
                alignment = align.ToString(),
                rects = probe.Rects.Select(r => new { start = r.start, len = r.len, x = r.x, y = r.y }).ToList(),
                end_y = probe.EndY,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    // 원본 `GearGraphics.EnlargeBitmap`의 바이트 루프를 그대로 옮긴 참조 구현.
    // `Bitmap.LockBits`/`Marshal.Copy`는 32bpp에서 stride == width*4 이므로
    // 바이트 배열 연산과 동일하다.
    static byte[] EnlargeBitmapBytes(byte[] origin, int width, int height)
    {
        int stride = width * 4;
        var newByte = new byte[origin.Length * 4];
        var buffer = new byte[4];
        for (int i = 0; i < height; i++)
        {
            for (int j = 0; j < width; j++)
            {
                Array.Copy(origin, i * stride + j * 4, buffer, 0, 4);
                int dst = (2 * i * (width * 2) + 2 * j) * 4;
                Array.Copy(buffer, 0, newByte, dst, 4);
                Array.Copy(buffer, 0, newByte, dst + 4, 4);
            }
            int rowDst = 2 * i * (width * 2) * 4;
            Array.Copy(newByte, rowDst, newByte, rowDst + width * 2 * 4, width * 2 * 4);
        }
        return newByte;
    }

    // straight-alpha source-over (정수, 반올림은 +d/2 후 정수 나눗셈).
    static byte[] BlendPixel(byte[] src, byte[] dst)
    {
        int sa = src[3];
        if (sa == 0) return new[] { dst[0], dst[1], dst[2], dst[3] };
        int da = dst[3];
        int inv = 255 - sa;
        int dstContrib = (da * inv + 127) / 255;
        int outA = Math.Min(255, sa + dstContrib);
        if (outA == 0) return new byte[4];
        var output = new byte[4];
        for (int c = 0; c < 3; c++)
        {
            int num = src[c] * sa + (dst[c] * da * inv + 127) / 255;
            output[c] = (byte)Math.Min(255, (num + outA / 2) / outA);
        }
        output[3] = (byte)outA;
        return output;
    }

    static void IconBlend(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var canvasEl = doc.RootElement.GetProperty("canvas");
        int cw = canvasEl.GetProperty("width").GetInt32();
        int ch = canvasEl.GetProperty("height").GetInt32();
        int iconX = canvasEl.GetProperty("icon_x").GetInt32();
        int picH = canvasEl.GetProperty("pic_h").GetInt32();
        var background = Convert.FromBase64String(doc.RootElement.GetProperty("background_b64").GetString()!);

        var rows = new List<object>();
        foreach (var icon in doc.RootElement.GetProperty("icons").EnumerateArray())
        {
            int w = icon.GetProperty("width").GetInt32();
            int h = icon.GetProperty("height").GetInt32();
            var rgba = Convert.FromBase64String(icon.GetProperty("rgba_b64").GetString()!);
            var enlarged = EnlargeBitmapBytes(rgba, w, h);
            var originEl = icon.GetProperty("origin");
            int dx = iconX + 6 + (1 - originEl[0].GetInt32()) * 2;
            int dy = picH + 6 + (33 - originEl[1].GetInt32()) * 2;

            var canvas = (byte[])background.Clone();
            int ew = w * 2, eh = h * 2;
            for (int y = 0; y < eh; y++)
            {
                int ty = dy + y;
                if (ty < 0 || ty >= ch) continue;
                for (int x = 0; x < ew; x++)
                {
                    int tx = dx + x;
                    if (tx < 0 || tx >= cw) continue;
                    int si = (y * ew + x) * 4;
                    int di = (ty * cw + tx) * 4;
                    var src = new[] { enlarged[si], enlarged[si + 1], enlarged[si + 2], enlarged[si + 3] };
                    var dst = new[] { canvas[di], canvas[di + 1], canvas[di + 2], canvas[di + 3] };
                    var blended = BlendPixel(src, dst);
                    Array.Copy(blended, 0, canvas, di, 4);
                }
            }

            using var sha = System.Security.Cryptography.SHA256.Create();
            rows.Add(new
            {
                path = icon.GetProperty("path").GetString(),
                dx,
                dy,
                out_len = canvas.Length,
                out_sha256 = Convert.ToHexString(sha.ComputeHash(canvas)).ToLowerInvariant(),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }

    static void IconBlock(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var canvasEl = doc.RootElement.GetProperty("canvas");
        int cw = canvasEl.GetProperty("width").GetInt32();
        int ch = canvasEl.GetProperty("height").GetInt32();
        int iconX = canvasEl.GetProperty("icon_x").GetInt32();
        int picH = canvasEl.GetProperty("pic_h").GetInt32();

        var rows = new List<object>();
        foreach (var icon in doc.RootElement.GetProperty("icons").EnumerateArray())
        {
            int w = icon.GetProperty("width").GetInt32();
            int h = icon.GetProperty("height").GetInt32();
            var rgba = Convert.FromBase64String(icon.GetProperty("rgba_b64").GetString()!);
            var enlarged = EnlargeBitmapBytes(rgba, w, h);

            var originEl = icon.GetProperty("origin");
            int ox = originEl[0].GetInt32();
            int oy = originEl[1].GetInt32();
            // 원본 ItemTooltipRender22 좌표식
            int dx = iconX + 6 + (1 - ox) * 2;
            int dy = picH + 6 + (33 - oy) * 2;

            var canvas = new byte[cw * ch * 4];
            int ew = w * 2, eh = h * 2;
            for (int y = 0; y < eh; y++)
            {
                int ty = dy + y;
                if (ty < 0 || ty >= ch) continue;
                for (int x = 0; x < ew; x++)
                {
                    int tx = dx + x;
                    if (tx < 0 || tx >= cw) continue;
                    int si = (y * ew + x) * 4;
                    if (enlarged[si + 3] != 255) continue; // 불투명 픽셀만
                    int di = (ty * cw + tx) * 4;
                    Array.Copy(enlarged, si, canvas, di, 4);
                }
            }

            using var sha = System.Security.Cryptography.SHA256.Create();
            rows.Add(new
            {
                path = icon.GetProperty("path").GetString(),
                dx,
                dy,
                enlarged_width = ew,
                enlarged_height = eh,
                canvas_width = cw,
                canvas_height = ch,
                out_len = canvas.Length,
                out_sha256 = Convert.ToHexString(sha.ComputeHash(canvas)).ToLowerInvariant(),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }

    static void PixelOps(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var icon in doc.RootElement.GetProperty("icons").EnumerateArray())
        {
            int w = icon.GetProperty("width").GetInt32();
            int h = icon.GetProperty("height").GetInt32();
            var rgba = Convert.FromBase64String(icon.GetProperty("rgba_b64").GetString()!);
            var enlarged = EnlargeBitmapBytes(rgba, w, h);
            using var sha = System.Security.Cryptography.SHA256.Create();
            rows.Add(new
            {
                path = icon.GetProperty("path").GetString(),
                width = w,
                height = h,
                out_width = w * 2,
                out_height = h * 2,
                out_len = enlarged.Length,
                out_sha256 = Convert.ToHexString(sha.ComputeHash(enlarged)).ToLowerInvariant(),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }));
    }
    // `AnimationControl`의 히트테스트/드래그/휠 계산. WinForms 이벤트 대신
    // 좌표/델타를 받되, 반올림과 사각형 판정은 실제 .NET API를 쓴다.
    static void ControlsInput()
    {
        var items = new (int px, int py, int bx, int by, int bw, int bh)[]
        {
            (0, 0, 0, 0, 100, 50),
            (20, 10, -5, -5, 30, 30),
            (-3, 7, 2, 2, 10, 10),
        };
        var scales = new[] { 0.1f, 0.5f, 1.0f, 1.333f, 2.0f, 10.0f };
        var points = new[]
        {
            (0, 0), (5, 5), (9, 9), (10, 10), (11, 4), (20, 20), (-3, 7), (-4, 6), (25, 12), (24, 11),
        };

        System.Drawing.Rectangle Rect(int px, int py, int bx, int by, int bw, int bh, float scale) =>
            new System.Drawing.Rectangle(
                (int)Math.Round(px + bx * scale),
                (int)Math.Round(py + by * scale),
                (int)Math.Round(bw * scale),
                (int)Math.Round(bh * scale));

        var rects = new List<object>();
        foreach (var (px, py, bx, by, bw, bh) in items)
        {
            foreach (var scale in scales)
            {
                var r = Rect(px, py, bx, by, bw, bh, scale);
                rects.Add(new { px, py, bx, by, bw, bh, scale, x = r.X, y = r.Y, w = r.Width, h = r.Height });
            }
        }

        var hits = new List<object>();
        foreach (var scale in scales)
        {
            foreach (var (x, y) in points)
            {
                var found = new List<int>();
                for (int i = items.Length - 1; i >= 0; i--)
                {
                    var (px, py, bx, by, bw, bh) = items[i];
                    if (Rect(px, py, bx, by, bw, bh, scale).Contains(x, y)) found.Add(i);
                }
                hits.Add(new { scale, x, y, indices = found });
            }
        }

        // 0.5 경계(은행가 반올림) 케이스
        var ties = new List<object>();
        foreach (var (bx, scale) in new (int, float)[] { (3, 0.5f), (5, 0.5f), (7, 0.5f), (1, 1.5f), (3, 1.5f), (5, 1.5f) })
        {
            var r = Rect(0, 0, bx, 0, 0, 0, scale);
            ties.Add(new { bx, scale, x = r.X, y = r.Y });
        }

        var drags = new List<object>();
        foreach (var (mdx, mdy, sx, sy, cx, cy) in new (int, int, int, int, int, int)[]
        {
            (10, 20, 5, 6, 13, 29), (0, 0, 0, 0, 0, 0), (-5, 3, 10, 10, -5, 3), (100, 100, 0, 0, 99, 101),
        })
        {
            drags.Add(new { mouse_down = new[] { mdx, mdy }, start = new[] { sx, sy }, current = new[] { cx, cy },
                            position = new[] { cx - mdx + sx, cy - mdy + sy } });
        }

        var dragBoxes = new List<object>();
        foreach (var (dw, dh) in new (int, int)[] { (4, 4), (8, 8) })
        {
            foreach (var (cx, cy) in new[] { (10, 20), (13, 23), (14, 24), (5, 15) })
            {
                var box = new System.Drawing.Rectangle(new System.Drawing.Point(10, 20), new System.Drawing.Size(dw, dh));
                dragBoxes.Add(new { drag_size = new[] { dw, dh }, current = new[] { cx, cy }, inside = box.Contains(cx, cy) });
            }
        }

        static float Wheel(float oldScale, int delta)
        {
            const int WHEEL_DELTA = 120;
            float wheelTicks = delta / WHEEL_DELTA;
            float newScale = oldScale * (1 + 0.1f * wheelTicks);
            if (oldScale.CompareTo(1f) * newScale.CompareTo(1f) == -1) newScale = 1f;
            return Math.Min(10f, Math.Max(0.1f, newScale));
        }
        var wheels = new List<object>();
        foreach (var (oldScale, delta) in new (float, int)[]
        {
            (1.0f, 120), (1.0f, 240), (1.0f, 60), (1.0f, -120), (0.95f, -120), (0.95f, 120),
            (9.9f, 240), (0.1f, -240), (2.0f, 0),
        })
        {
            wheels.Add(new { old_scale = oldScale, delta, new_scale = Wheel(oldScale, delta) });
        }

        Console.WriteLine(JsonSerializer.Serialize(new { rects, hits, ties, drags, drag_boxes = dragBoxes, wheels },
            new JsonSerializerOptions { WriteIndented = true }));
    }
    // `LuaSandbox.InitLuaEnv`의 프렐류드를 **원문 그대로** NLua로 실행해
    // CLR 브리지(`luanet.import_type`/`get_method_bysig`) 동작을 기록한다.
    // WinForms(`Application.StartupPath`)와 `Entry` 어셈블리 경로 계산만 제외.
    const string LuaClrPrelude = @"
local t_IEnumerable = {}
t_IEnumerable.typeRef = luanet.import_type('System.Collections.IEnumerable')
t_IEnumerable.GetEnumerator = luanet.get_method_bysig(t_IEnumerable.typeRef, 'GetEnumerator')

local t_IEnumerator = {}
t_IEnumerator.typeRef = luanet.import_type('System.Collections.IEnumerator')
t_IEnumerator.MoveNext = luanet.get_method_bysig(t_IEnumerator.typeRef, 'MoveNext')
t_IEnumerator.get_Current = luanet.get_method_bysig(t_IEnumerator.typeRef, 'get_Current')

function each(userData)
  if type(userData) == 'userdata' then
    local i = 0;
    local ienum = t_IEnumerable.GetEnumerator(userData)
    return function()
      if ienum and t_IEnumerator.MoveNext(ienum) then
        i = i + 1
        return i, t_IEnumerator.get_Current(ienum)
      end
      return nil, nil
    end
  end
end
";

    static void LuaClr()
    {
        using var lua = new NLua.Lua();
        lua.State.Encoding = System.Text.Encoding.UTF8;
        lua.LoadCLRPackage();
        lua["env"] = new { tag = "host" };
        lua.DoString(LuaClrPrelude);

        var objects = new (string name, object value, string kind)[]
        {
            ("list_int", new List<int> { 10, 20, 30 }, "clr"),
            ("list_str", new List<string> { "가", "나" }, "clr"),
            ("array_int", new[] { 1, 2, 3 }, "clr"),
            ("empty_list", new List<int>(), "clr"),
            ("lua_table", null, "table"),
            ("nil_value", null, "nil"),
        };
        var rows = new List<object>();
        foreach (var (name, value, kind) in objects)
        {
            if (kind == "clr") lua[name] = value;
            var arg = kind switch
            {
                "clr" => name,
                "table" => "{1,2,3}",
                _ => "nil",
            };
            var count = lua.DoString($"return select('#', each({arg}))")[0]?.ToString() ?? "0";
            var res = lua.DoString($@"
local ok, acc = pcall(function()
  local out = ''
  for i, v in each({arg}) do out = out .. i .. '=' .. tostring(v) .. ';' end
  return out
end)
return tostring(ok) .. '|' .. tostring(acc)
");
            var parts = (res[0]?.ToString() ?? "false|").Split('|', 2);
            rows.Add(new
            {
                name,
                kind,
                iterator_count = count,
                ok = parts[0] == "true",
                value = parts.Length > 1 ? parts[1] : null,
            });
        }

        var envType = lua.DoString("return type(env)")[0]?.ToString();
        var envTag = lua.DoString("return env.tag")[0]?.ToString();
        Console.WriteLine(JsonSerializer.Serialize(new { cases = rows, env_type = envType, env_tag = envTag },
            new JsonSerializerOptions { WriteIndented = true }));
    }
    // `DrawGearDetailNumber` 전진 규칙 / `AnimationGraphics.Draw` 목적 사각형 /
    // `SpriteBatchEx.DrawPath` / `GetBorderPath` — GDI 없이 계산 가능한 부분.
    static void DrawMath()
    {
        // 리소스 비트맵이 없으므로 폭은 fixture 값으로 고정한다.
        int WidthOf(char ch, bool can)
        {
            int baseWidth = ch switch
            {
                >= '0' and <= '9' => 7,
                '-' => 6,
                '%' => 9,
                _ => -1,
            };
            return can ? baseWidth : baseWidth + 2;
        }

        var numbers = new[] { "0", "12", "-7", "100%", "12,345%", "abc", "%%", "-%", "" };
        var glyphRows = new List<object>();
        foreach (var num in numbers)
        {
            foreach (var can in new[] { true, false })
            {
                int x = 3, y = 4;
                var glyphs = new List<object>();
                foreach (var ch in num)
                {
                    switch (ch)
                    {
                        case '0': case '1': case '2': case '3': case '4':
                        case '5': case '6': case '7': case '8': case '9':
                            glyphs.Add(new { ch = ch.ToString(), x, y, w = WidthOf(ch, can), percent = false });
                            x += WidthOf(ch, can) + 1;
                            break;
                        case '-':
                            glyphs.Add(new { ch = "-", x, y = y + 3, w = WidthOf(ch, can), percent = false });
                            x += WidthOf(ch, can) + 1;
                            break;
                        case '%':
                            glyphs.Add(new { ch = "%", x = x + 1, y, w = WidthOf(ch, can), percent = true });
                            x += WidthOf(ch, can) + 2;
                            break;
                    }
                }
                glyphRows.Add(new { num, can, glyphs, end_x = x });
            }
        }

        var destRows = new List<object>();
        foreach (var (px, py, ox, oy, sw, sh) in new (int, int, int, int, int, int)[]
        {
            (20, 10, 5, -3, 27, 30), (0, 0, 0, 0, 27, 27), (-5, 7, 13, 2, 10, 10), (100, 50, -3, 30, 54, 60),
        })
        {
            destRows.Add(new { px, py, ox, oy, sw, sh, x = px - ox, y = py - oy, w = sw, h = sh });
        }

        var paths = new[]
        {
            new[] { (0, 0), (5, 0), (5, 3) },
            new[] { (5, 0), (0, 0), (0, -2) },
            new[] { (0, 0), (4, 0), (0, 0) },
            new[] { (2, 2) },
            new[] { (0, 0), (3, 3) },
            new[] { (0, 0), (0, 0), (4, 0) },
        };
        var pathRows = new List<object>();
        foreach (var p in paths)
        {
            var rects = new System.Drawing.Rectangle[p.Length];
            for (int i = 0; i < p.Length - 1; i++)
            {
                if (p[i].Item1 == p[i + 1].Item1)
                {
                    int dy = p[i + 1].Item2 - p[i].Item2;
                    if (dy > 0) rects[i] = new System.Drawing.Rectangle(p[i].Item1, p[i].Item2, 1, dy);
                    else if (dy < 0) rects[i] = new System.Drawing.Rectangle(p[i].Item1, p[i + 1].Item2 + 1, 1, -dy);
                }
                else if (p[i].Item2 == p[i + 1].Item2)
                {
                    int dx = p[i + 1].Item1 - p[i].Item1;
                    if (dx > 0) rects[i] = new System.Drawing.Rectangle(p[i].Item1, p[i].Item2, dx, 1);
                    else if (dx < 0) rects[i] = new System.Drawing.Rectangle(p[i + 1].Item1 + 1, p[i].Item2, -dx, 1);
                }
            }
            if (p[0] != p[p.Length - 1] || p.Length == 1)
                rects[p.Length - 1] = new System.Drawing.Rectangle(p[p.Length - 1].Item1, p[p.Length - 1].Item2, 1, 1);
            pathRows.Add(new
            {
                path = p.Select(pt => new { x = pt.Item1, y = pt.Item2 }).ToList(),
                rects = rects.Where(r => r.Width > 0 && r.Height > 0)
                    .Select(r => new { x = r.X, y = r.Y, w = r.Width, h = r.Height }).ToList(),
            });
        }

        var borderRows = new List<object>();
        foreach (var (dx, w, h) in new[] { (2, 10, 8), (0, 1, 1), (-3, 20, 5) })
        {
            borderRows.Add(new
            {
                dx, width = w, height = h,
                points = new[]
                {
                    (dx + 1, 0), (dx + 1, 1), (dx, 1), (dx, h - 2), (dx + 1, h - 2), (dx + 1, h - 1),
                    (dx + w - 2, h - 1), (dx + w - 2, h - 2), (dx + w - 1, h - 2), (dx + w - 1, 1),
                    (dx + w - 2, 1), (dx + w - 2, 0), (dx + 1, 0),
                }.Select(pt => new { x = pt.Item1, y = pt.Item2 }).ToList(),
            });
        }
        var iconBorders = new List<object>();
        foreach (var (x, y) in new[] { (4, 5), (0, 0), (-7, 12) })
        {
            iconBorders.Add(new
            {
                x, y,
                points = new[] { (x + 32, y + 31), (x + 32, y), (x, y), (x, y + 32), (x + 31, y + 32) }
                    .Select(pt => new { x = pt.Item1, y = pt.Item2 }).ToList(),
            });
        }

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            glyphs = glyphRows,
            destinations = destRows,
            paths = pathRows,
            borders = borderRows,
            icon_borders = iconBorders,
        }, new JsonSerializerOptions { WriteIndented = true }));
    }
    // 원본 `LuaSandbox.LuaGlobalFindNodeFunctionHandler`와 **완전히 같은** 형태.
    // delegate는 `(string, Wz_File = null)`인데 핸들러는 1-파라미터다.
    sealed class OriginalFindNodeHandler : NLua.Method.LuaDelegate
    {
        public WzComparerR2.WzLib.Wz_Node CallFunction(string wzPath)
        {
            object[] args = { wzPath };
            object[] inArgs = { wzPath };
            int[] outArgs = { };
            object ret = CallFunction(args, inArgs, outArgs);
            return (WzComparerR2.WzLib.Wz_Node)ret;
        }
    }

    // 델리게이트 시그니처를 정확히 맞춘 핸들러(2-파라미터).
    sealed class ExactFindNodeHandler : NLua.Method.LuaDelegate
    {
        public WzComparerR2.WzLib.Wz_Node CallFunction(
            string wzPath, WzComparerR2.WzLib.Wz_File sourceWzFile)
        {
            object[] args = { wzPath, sourceWzFile };
            object[] inArgs = { wzPath, sourceWzFile };
            int[] outArgs = { };
            object ret = CallFunction(args, inArgs, outArgs);
            return (WzComparerR2.WzLib.Wz_Node)ret;
        }
    }

    // 여러 인자를 넘기는 계약(inArgs 순서) 검증용.
    public delegate string TwoArgDelegate(string a, int b);
    sealed class TwoArgHandler : NLua.Method.LuaDelegate
    {
        public string CallFunction(string a, int b)
        {
            object[] args = { a, b };
            object[] inArgs = { a, b };
            int[] outArgs = { };
            object ret = CallFunction(args, inArgs, outArgs);
            return (string)ret;
        }
    }

    public sealed class DelegateHost
    {
        public string Find(WzComparerR2.GlobalFindNodeFunction f, string path)
        {
            var node = f(path);
            return node == null ? "(null)" : node.Text + "|" + node.FullPath;
        }
        public string Two(TwoArgDelegate f, string a, int b) => f(a, b);
    }

    // 케이스별로 프로세스를 분리한다. out-param 델리게이트처럼 NLua가
    // 프로세스를 abort 시키는 경우가 있어 try/catch로는 잡히지 않는다.
    static void LuaDelegate(string caseName)
    {
        var result = new Dictionary<string, object> { ["case"] = caseName };

        void RunFind(Type handlerType)
        {
            using var lua = new NLua.Lua();
            lua.State.Encoding = System.Text.Encoding.UTF8;
            lua.LoadCLRPackage();
            lua.RegisterLuaDelegateType(typeof(WzComparerR2.GlobalFindNodeFunction), handlerType);
            lua["host"] = new DelegateHost();
            result["value"] = lua.DoString(
                "return host:Find(function(path) return nil end, 'Mob/2.img')")[0]?.ToString();
        }

        void RunTwoArg(string script)
        {
            using var lua = new NLua.Lua();
            lua.State.Encoding = System.Text.Encoding.UTF8;
            lua.LoadCLRPackage();
            lua.RegisterLuaDelegateType(typeof(TwoArgDelegate), typeof(TwoArgHandler));
            lua["host"] = new DelegateHost();
            result["value"] = lua.DoString(script)[0]?.ToString();
        }

        try
        {
            switch (caseName)
            {
                case "find_null":
                    RunFind(typeof(ExactFindNodeHandler));
                    break;
                case "find_null_original_handler":
                    RunFind(typeof(OriginalFindNodeHandler));
                    break;
                case "two_arg":
                    RunTwoArg("return host:Two(function(a, b) return a .. ':' .. tostring(b) end, 'x', 7)");
                    break;
                case "two_arg_neg":
                    RunTwoArg("return host:Two(function(a, b) return a .. ':' .. tostring(b) end, '', -3)");
                    break;
                case "two_arg_arity":
                    RunTwoArg("return host:Two(function(a, b, c) return tostring(a) .. tostring(b) .. tostring(c) end, 'x', 7)");
                    break;
                default:
                    result["error"] = "unknown case";
                    break;
            }
        }
        catch (Exception ex)
        {
            result["error"] = ex.GetType().Name + ": " + ex.Message.Split('\n')[0];
        }

        Console.WriteLine(JsonSerializer.Serialize(result, new JsonSerializerOptions { WriteIndented = true }));
    }
    // `ItemTooltipRender22.RenderItem`의 picH/splitterH 진행을 그대로 옮긴
    // 참조 구현. 텍스트 높이는 입력 fixture에서 주입된다(GDI+ MeasureString 불가).
    static void ItemLayout(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            long wonder = item.GetProperty("wonder_grade").GetInt64();
            long bts = item.GetProperty("bts_label").GetInt64();
            long blackpink = item.GetProperty("blackpink_label").GetInt64();

            int picH = 0;
            var splitterH = new List<int>();
            picH += 10;
            picH += 20;

            if (wonder > 0)
            {
                if (wonder != 1 && wonder != 4 && wonder != 5 && wonder != 6) picH -= 15;
                picH += 15;
            }
            else if (bts > 0)
            {
                picH += 15;
            }
            else if (blackpink > 0)
            {
                picH += 15;
            }

            foreach (var h in item.GetProperty("top_attr_heights").EnumerateArray())
                picH += h.GetInt32();

            if (item.GetProperty("expire").GetBoolean()) picH += 18;
            if (item.GetProperty("no_revive").GetBoolean()) picH += 18;

            splitterH.Add(picH - 1);

            picH += 7;
            int iconY = picH;
            picH += 3;

            foreach (var key in new[]
            {
                "req_level_height", "pet_stats_height", "desc_height",
                "incline_height", "recipe_height", "flat_rate_height",
            })
            {
                var el = item.GetProperty(key);
                if (el.ValueKind == System.Text.Json.JsonValueKind.Number)
                {
                    picH += el.GetInt32();
                    picH += 3;
                }
            }

            bool hasBottom = false;
            foreach (var _ in item.GetProperty("bottom_attr_heights").EnumerateArray()) hasBottom = true;
            if (hasBottom)
            {
                picH = Math.Max(picH, iconY + 88);
                splitterH.Add(picH - 1);
                picH += 10;
                foreach (var h in item.GetProperty("bottom_attr_heights").EnumerateArray())
                    picH += h.GetInt32();
            }

            picH = Math.Max(iconY + 92, picH + 2);
            rows.Add(new
            {
                id = item.GetProperty("id").GetInt32(),
                pic_h = picH,
                icon_y = iconY,
                splitter_h = splitterH,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // **원본** `WzComparerR2.Text.Parser.Parse`를 그대로 호출한다(GDI 비의존).
    static void FormatParse(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            string text = item.GetProperty("text").GetString()!;
            var runs = new List<object>();
            foreach (var element in WzComparerR2.Text.Parser.Parse(text))
            {
                if (element is WzComparerR2.Text.Span sp)
                {
                    runs.Add(new
                    {
                        kind = "span",
                        text = sp.Text,
                        color = sp.ColorID,
                        font = sp.FontID,
                        image_id = sp.ImageID,
                        image_width = sp.ImageWidth,
                        image_height = sp.ImageHeight,
                    });
                }
                else
                {
                    runs.Add(new { kind = "break" });
                }
            }
            rows.Add(new { path = item.GetProperty("path").GetString(), runs });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // LuaConsole `Resources/Lua.xshd`의 규칙을 읽어 토큰 경계를 계산한다.
    // ICSharpCode.TextEditor(WinForms)를 로드할 수 없으므로 규칙 추출 + 스캔은
    // 이 하네스가 수행한다(설정 파일은 원본 그대로 사용).
    static void LuaSyntax(string xshdPath, params string[] files)
    {
        var xdoc = System.Xml.Linq.XDocument.Load(xshdPath);
        System.Xml.Linq.XNamespace ns = xdoc.Root!.Name.Namespace;
        var keywords = xdoc.Descendants(ns + "KeyWords")
            .Where(k => (string?)k.Attribute("name") == "LanguageKeywords")
            .SelectMany(k => k.Elements(ns + "Key"))
            .Select(k => (string)k.Attribute("word")!)
            .Distinct().OrderBy(x => x, StringComparer.Ordinal).ToList();
        var access = xdoc.Descendants(ns + "KeyWords")
            .Where(k => (string?)k.Attribute("name") == "AccessKeywords")
            .SelectMany(k => k.Elements(ns + "Key"))
            .Select(k => (string)k.Attribute("word")!)
            .Distinct().OrderBy(x => x, StringComparer.Ordinal).ToList();
        var punct = xdoc.Descendants(ns + "KeyWords")
            .Where(k => (string?)k.Attribute("name") == "Punctuation")
            .SelectMany(k => k.Elements(ns + "Key"))
            .Select(k => (string)k.Attribute("word")!)
            .Where(w => w.Length == 1)
            .Select(w => w[0])
            .Distinct().OrderBy(c => c).ToList();

        var cases = new List<object>();
        foreach (var file in files)
        {
            string src = File.ReadAllText(file);
            var tokens = new List<object>();
            int i = 0, len = src.Length;
            while (i < len)
            {
                int start = i;
                char c = src[i];
                if (c == '-' && i + 1 < len && src[i + 1] == '-')
                {
                    if (i + 3 < len && src[i + 2] == '[' && src[i + 3] == '[')
                    {
                        i += 4;
                        while (i + 1 < len && !(src[i] == ']' && src[i + 1] == ']')) i++;
                        i = Math.Min(i + 2, len);
                    }
                    else
                    {
                        i += 2;
                        while (i < len && src[i] != '\n') i++;
                    }
                    tokens.Add(new { kind = "Comment", start, end = i });
                    continue;
                }
                if (c == '"')
                {
                    i++;
                    while (i < len && src[i] != '"') i++;
                    i = Math.Min(i + 1, len);
                    tokens.Add(new { kind = "String", start, end = i });
                    continue;
                }
                if (c == '\'')
                {
                    i++;
                    while (i < len && src[i] != '\'' && src[i] != '\n') i++;
                    if (i < len && src[i] == '\'') i++;
                    tokens.Add(new { kind = "String", start, end = i });
                    continue;
                }
                if (c == '[' && i + 1 < len && src[i + 1] == '[')
                {
                    i += 2;
                    while (i + 1 < len && !(src[i] == ']' && src[i + 1] == ']')) i++;
                    i = Math.Min(i + 2, len);
                    tokens.Add(new { kind = "String", start, end = i });
                    continue;
                }
                if (c >= '0' && c <= '9')
                {
                    i++;
                    while (i < len && src[i] >= '0' && src[i] <= '9') i++;
                    if (i + 1 < len && src[i] == '.' && src[i + 1] >= '0' && src[i + 1] <= '9')
                    {
                        i++;
                        while (i < len && src[i] >= '0' && src[i] <= '9') i++;
                    }
                    tokens.Add(new { kind = "Number", start, end = i });
                    continue;
                }
                if (c == '_' || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z'))
                {
                    i++;
                    while (i < len && (src[i] == '_' || (src[i] >= 'A' && src[i] <= 'Z') || (src[i] >= 'a' && src[i] <= 'z') || (src[i] >= '0' && src[i] <= '9'))) i++;
                    string word = src.Substring(start, i - start);
                    string kind = access.Contains(word) ? "AccessKeyword"
                        : keywords.Contains(word) ? "Keyword" : "Identifier";
                    tokens.Add(new { kind, start, end = i });
                    continue;
                }
                if (punct.Contains(c))
                {
                    i++;
                    tokens.Add(new { kind = "Punctuation", start, end = i });
                    continue;
                }
                if (char.IsWhiteSpace(c))
                {
                    i++;
                    while (i < len && char.IsWhiteSpace(src[i])) i++;
                    tokens.Add(new { kind = "Whitespace", start, end = i });
                    continue;
                }
                i++;
                tokens.Add(new { kind = "Other", start, end = i });
            }
            using var sha = System.Security.Cryptography.SHA256.Create();
            var canonical = string.Join("\u001e", tokens.Select(t =>
            {
                dynamic d = t;
                return d.kind + ":" + d.start + ":" + d.end;
            }));
            cases.Add(new
            {
                file = Path.GetFileName(file),
                token_count = tokens.Count,
                sha256 = Convert.ToHexString(sha.ComputeHash(System.Text.Encoding.UTF8.GetBytes(canonical))).ToLowerInvariant(),
            });
        }

        Console.WriteLine(JsonSerializer.Serialize(new { keywords, access, punctuation = punct.Select(c => c.ToString()).ToList(), cases },
            new JsonSerializerOptions { WriteIndented = true }));
    }
    // `AnimationGraphics.Draw` / `FrameAnimationData`의 스프라이트 호출 기하.
    // 실제 Character 캔버스(w/h/origin)를 입력으로 쓴다.
    static void SpriteGeometry(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var positions = new[] { (0, 0), (20, 10), (-5, 7), (100, -50), (13, -21) };
        var scales = new[] { 1.0f, 0.5f, 2.0f, 1.333f };
        var angles = new[] { 0, 30, 90, 180, 270, 45 };

        var rows = new List<object>();
        foreach (var frame in doc.RootElement.GetProperty("frames").EnumerateArray())
        {
            int w = frame.GetProperty("width").GetInt32();
            int h = frame.GetProperty("height").GetInt32();
            int ox = frame.GetProperty("origin")[0].GetInt32();
            int oy = frame.GetProperty("origin")[1].GetInt32();

            var dests = new List<object>();
            foreach (var (px, py) in positions)
            {
                foreach (var scale in scales)
                {
                    dests.Add(new
                    {
                        px, py, scale,
                        x = (int)Math.Round(px - ox * (double)scale),
                        y = (int)Math.Round(py - oy * (double)scale),
                        w = (int)Math.Round(w * (double)scale),
                        h = (int)Math.Round(h * (double)scale),
                    });
                }
            }

            var flips = new List<object>();
            foreach (var fx in new[] { false, true })
            {
                foreach (var fy in new[] { false, true })
                {
                    flips.Add(new
                    {
                        flip_x = fx,
                        flip_y = fy,
                        x = fx ? w - ox : ox,
                        y = fy ? h - oy : oy,
                    });
                }
            }

            var rotations = new List<object>();
            foreach (var angle in angles)
            {
                // MathHelper.ToRadians(angle)
                float rad = angle * 0.0174532924f;
                double sin = Math.Sin(rad);
                double cos = Math.Cos(rad);
                var pts = new (double x, double y)[]
                {
                    (-ox, -oy), (w - ox, -oy), (-ox, h - oy), (w - ox, h - oy),
                };
                double minX = double.PositiveInfinity, minY = double.PositiveInfinity;
                double maxX = double.NegativeInfinity, maxY = double.NegativeInfinity;
                foreach (var (x, y) in pts)
                {
                    double rx = x * cos - y * sin;
                    double ry = x * sin + y * cos;
                    minX = Math.Min(minX, rx); minY = Math.Min(minY, ry);
                    maxX = Math.Max(maxX, rx); maxY = Math.Max(maxY, ry);
                }
                rotations.Add(new
                {
                    angle,
                    width = (int)Math.Ceiling(maxX - minX),
                    height = (int)Math.Ceiling(maxY - minY),
                    origin_x = (int)Math.Ceiling(-minX),
                    origin_y = (int)Math.Ceiling(-minY),
                });
            }

            rows.Add(new
            {
                path = frame.GetProperty("path").GetString(),
                width = w,
                height = h,
                origin = new[] { ox, oy },
                destinations = dests,
                flips,
                rotations,
            });
        }

        var blends = new Dictionary<string, object>
        {
            ["non_premultiplied_hidef"] = new { color_src = "SourceAlpha", color_dst = "InverseSourceAlpha", alpha_src = "One", alpha_dst = "InverseSourceAlpha", function = "Add" },
            ["opaque"] = new { color_src = "One", color_dst = "Zero", alpha_src = "One", alpha_dst = "Zero", function = "Add" },
            ["src_alpha_mask"] = new { color_src = "Zero", color_dst = "InverseSourceAlpha", alpha_src = "Zero", alpha_dst = "InverseSourceAlpha", function = "Add" },
            ["multiply_rgb"] = new { color_src = "Zero", color_dst = "SourceColor", alpha_src = "Zero", alpha_dst = "One", function = "Add" },
        };
        // AnimationGraphics.Draw는 항상 회전 0 / 배율 1 / flip 없음 / alpha=A0.
        var spriteCall = new { rotation_radians = 0.0f, scale = 1.0f, flip_h = false, flip_v = false, alpha = 255, blend = "non_premultiplied_hidef" };

        Console.WriteLine(JsonSerializer.Serialize(new { rows, blends, sprite_call = spriteCall },
            new JsonSerializerOptions { WriteIndented = false }));
    }
    // CPU 스프라이트 샘플링/합성: AtlasRect 추출 + flip + straight-alpha/opaque.
    static void SpriteCompose(string fixturePath)
    {
        const int CanvasW = 120, CanvasH = 120;
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var canvases = doc.RootElement.GetProperty("canvases").EnumerateArray().Select(c => new
        {
            W = c.GetProperty("width").GetInt32(),
            H = c.GetProperty("height").GetInt32(),
            Rgba = Convert.FromBase64String(c.GetProperty("rgba_b64").GetString()!),
        }).ToList();

        var rows = new List<object>();
        foreach (var item in doc.RootElement.GetProperty("cases").EnumerateArray())
        {
            int ci = item.GetProperty("canvas").GetInt32();
            var src = canvases[ci];
            var rect = item.GetProperty("rect");
            int rx = rect[0].GetInt32(), ry = rect[1].GetInt32();
            int rw = rect[2].GetInt32(), rh = rect[3].GetInt32();
            var dest = item.GetProperty("dest");
            int dx = dest[0].GetInt32(), dy = dest[1].GetInt32();
            int dw = dest[2].GetInt32(), dh = dest[3].GetInt32();
            bool flipH = item.GetProperty("flip_h").GetBoolean();
            bool flipV = item.GetProperty("flip_v").GetBoolean();
            int alpha = item.GetProperty("alpha").GetInt32();
            bool opaque = item.GetProperty("blend").GetString() == "opaque";

            // AtlasRect 추출
            var sprite = new byte[rw * rh * 4];
            for (int y = 0; y < rh; y++)
                Array.Copy(src.Rgba, ((ry + y) * src.W + rx) * 4, sprite, y * rw * 4, rw * 4);

            var canvas = new byte[CanvasW * CanvasH * 4];
            for (int oy = 0; oy < dh; oy++)
            {
                int ty = dy + oy;
                if (ty < 0 || ty >= CanvasH) continue;
                int sy = oy * rh / dh;
                if (flipV) sy = rh - 1 - sy;
                for (int ox = 0; ox < dw; ox++)
                {
                    int tx = dx + ox;
                    if (tx < 0 || tx >= CanvasW) continue;
                    int sx = ox * rw / dw;
                    if (flipH) sx = rw - 1 - sx;
                    int si = (sy * rw + sx) * 4;
                    var sp = new[] { sprite[si], sprite[si + 1], sprite[si + 2], sprite[si + 3] };
                    if (sp[3] == 0) continue;
                    int di = (ty * CanvasW + tx) * 4;
                    if (opaque)
                    {
                        Array.Copy(sp, 0, canvas, di, 4);
                        continue;
                    }
                    int sa = (sp[3] * alpha + 127) / 255;
                    int da = canvas[di + 3];
                    int inv = 255 - sa;
                    int outA = Math.Min(255, sa + (da * inv + 127) / 255);
                    for (int c = 0; c < 3; c++)
                    {
                        int num = sp[c] * sa + (canvas[di + c] * da * inv + 127) / 255;
                        canvas[di + c] = (byte)Math.Min(255, (num + outA / 2) / Math.Max(1, outA));
                    }
                    canvas[di + 3] = (byte)outA;
                }
            }

            using var sha = System.Security.Cryptography.SHA256.Create();
            rows.Add(new
            {
                canvas = ci,
                rect = new[] { rx, ry, rw, rh },
                sha256 = Convert.ToHexString(sha.ComputeHash(canvas)).ToLowerInvariant(),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(new { canvas = new[] { CanvasW, CanvasH }, rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }
    // `PluginContext.AddRibbonBar`의 배치 규칙을 좌표만으로 재현한다.
    // RibbonBar(WinForms/DevComponents)는 만들 수 없으므로 순서/좌표 규칙만
    // 옮기고, PluginContext는 실제로 생성해 사용 가능함을 함께 기록한다.
    static void PluginRibbon(string pluginBasePath, string fixturePath)
    {
        var pluginAsm = System.Reflection.Assembly.LoadFrom(pluginBasePath);
        var contextType = pluginAsm.GetType("WzComparerR2.PluginBase.PluginContext")!;
        object context = Activator.CreateInstance(contextType,
            System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic,
            null, new object[] { null }, null)!;

        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var panels = new List<(string tab, List<(string text, int x, int y, int w, int h)> bars)>();
        foreach (var panel in doc.RootElement.GetProperty("panels").EnumerateArray())
        {
            var bars = new List<(string, int, int, int, int)>();
            foreach (var bar in panel.GetProperty("bars").EnumerateArray())
            {
                bars.Add((bar.GetProperty("text").GetString()!,
                    bar.GetProperty("x").GetInt32(), bar.GetProperty("y").GetInt32(),
                    bar.GetProperty("width").GetInt32(), bar.GetProperty("height").GetInt32()));
            }
            panels.Add((panel.GetProperty("tab").GetString()!, bars));
        }

        var results = new List<object>();
        foreach (var call in doc.RootElement.GetProperty("calls").EnumerateArray())
        {
            string tab = call.GetProperty("tab").GetString()!;
            string text = call.GetProperty("text").GetString()!;
            int width = call.GetProperty("width").GetInt32();

            var index = panels.FindIndex(p => string.Equals(p.tab, tab, StringComparison.OrdinalIgnoreCase));
            if (index < 0)
            {
                results.Add(new { tab, text, error = "无法找到RibbonPanel。(" + tab + ")" });
                continue;
            }
            var bars = panels[index].bars;
            if (bars.Count == 0)
            {
                results.Add(new { tab, text, error = "empty panel (" + tab + ")" });
                continue;
            }
            var last = bars[0];
            var added = (text, last.x + last.w, last.y, Math.Max(1, width), last.h);
            bars.Insert(0, added);
            results.Add(new
            {
                tab,
                text,
                error = (string)null!,
                x = added.Item2,
                y = added.Item3,
                width = added.Item4,
                height = added.Item5,
            });
        }

        var panelsOut = panels.Select(p => new
        {
            tab = p.tab,
            bars = p.bars.Select(b => new { text = b.text, x = b.x, y = b.y, width = b.w, height = b.h }).ToList(),
        }).ToList();
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            context_created = context != null,
            results,
            panels = panelsOut,
        }, new JsonSerializerOptions { WriteIndented = true }));
    }
    // `PluginContext` 이벤트(멀티캐스트 델리게이트)와 WinForms Invalidate 병합.
    // WinForms 컨트롤 없이 .NET 델리게이트/System.Drawing.Rectangle만 사용한다.
    static void PluginModel(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));

        // 핸들러 id마다 고유 델리게이트 인스턴스 하나를 만들어, 같은 id 구독은
        // 동일 인스턴스의 중복 등록이 되게 한다.
        var calls = new List<ulong>();
        var handlers = new Dictionary<string, Action>();
        var events = new Dictionary<string, Action>();
        foreach (var ev in new[] { "SelectedNode1Changed", "SelectedNode2Changed", "SelectedNode3Changed", "WzOpened", "WzClosing", "MainStyleChanged" })
            events[ev] = null!;

        Action A(string id)
        {
            if (!handlers.TryGetValue(id, out var act))
            {
                ulong value = ulong.Parse(id);
                act = () => calls.Add(value);
                handlers[id] = act;
            }
            return act;
        }

        foreach (var sub in doc.RootElement.GetProperty("subscriptions").EnumerateArray())
        {
            string ev = sub.GetProperty("event").GetString()!;
            string id = sub.GetProperty("handler").GetString()!;
            events[ev] += A(id);
        }
        foreach (var unsub in doc.RootElement.GetProperty("unsubscriptions").EnumerateArray())
        {
            string ev = unsub.GetProperty("event").GetString()!;
            string id = unsub.GetProperty("handler").GetString()!;
            events[ev] -= A(id);
        }

        var emissions = new List<object>();
        foreach (var emit in doc.RootElement.GetProperty("emits").EnumerateArray())
        {
            calls.Clear();
            events[emit.GetString()!]?.Invoke();
            emissions.Add(new { @event = emit.GetString(), handlers = calls.ToArray() });
        }

        // Invalidate/Update 상태 머신
        var pending = (System.Drawing.Rectangle?)null;
        bool whole = false;
        var paints = new List<object>();
        foreach (var op in doc.RootElement.GetProperty("ops").EnumerateArray())
        {
            string kind = op.GetProperty("op").GetString()!;
            switch (kind)
            {
                case "invalidate":
                    if (whole) break; // 전체 무효화가 부분 영역을 흡수한다.
                    var rect = op.GetProperty("rect");
                    var r = new System.Drawing.Rectangle(rect[0].GetInt32(), rect[1].GetInt32(),
                        rect[2].GetInt32(), rect[3].GetInt32());
                    pending = pending == null ? r : System.Drawing.Rectangle.Union(pending.Value, r);
                    break;
                case "invalidate_all":
                    whole = true;
                    pending = null;
                    break;
                case "update":
                    // 무효 영역이 없으면 `Update()`는 Paint를 발생시키지 않는다.
                    if (!whole && pending == null) break;
                    if (whole) paints.Add(new { whole = true });
                    else
                    {
                        var p = pending!.Value;
                        paints.Add(new { whole = false, x = p.X, y = p.Y, w = p.Width, h = p.Height });
                    }
                    whole = false;
                    pending = null;
                    break;
            }
        }

        Console.WriteLine(JsonSerializer.Serialize(new { emissions, paints },
            new JsonSerializerOptions { WriteIndented = true }));
    }
    // `FrameAnimationData.ApplyFlip`/`ApplyRotation`의 CPU 베이킹 참조 구현.
    // SpriteBatch 기본 샘플러는 선형이지만, 결정적 비교를 위해 최근접으로 고정한다.
    static void FrameBake(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var canvases = doc.RootElement.GetProperty("canvases").EnumerateArray().Select(c => new
        {
            W = c.GetProperty("width").GetInt32(),
            H = c.GetProperty("height").GetInt32(),
            Ox = c.GetProperty("origin")[0].GetInt32(),
            Oy = c.GetProperty("origin")[1].GetInt32(),
            Rgba = Convert.FromBase64String(c.GetProperty("rgba_b64").GetString()!),
        }).ToList();

        (int w, int h, int ox, int oy) RotationBound(int w, int h, float rad, int ox, int oy)
        {
            double sin = Math.Sin(rad), cos = Math.Cos(rad);
            var pts = new (double x, double y)[] { (-ox, -oy), (w - ox, -oy), (-ox, h - oy), (w - ox, h - oy) };
            double minX = double.PositiveInfinity, minY = double.PositiveInfinity;
            double maxX = double.NegativeInfinity, maxY = double.NegativeInfinity;
            foreach (var (x, y) in pts)
            {
                double rx = x * cos - y * sin, ry = x * sin + y * cos;
                minX = Math.Min(minX, rx); minY = Math.Min(minY, ry);
                maxX = Math.Max(maxX, rx); maxY = Math.Max(maxY, ry);
            }
            return ((int)Math.Ceiling(maxX - minX), (int)Math.Ceiling(maxY - minY),
                (int)Math.Ceiling(-minX), (int)Math.Ceiling(-minY));
        }

        byte[] Sample(byte[] src, int sw, int sh, int x, int y)
        {
            if (x < 0 || y < 0 || x >= sw || y >= sh) return new byte[4];
            int i = (y * sw + x) * 4;
            return new[] { src[i], src[i + 1], src[i + 2], src[i + 3] };
        }

        var rows = new List<object>();
        foreach (var item in doc.RootElement.GetProperty("cases").EnumerateArray())
        {
            var c = canvases[item.GetProperty("canvas").GetInt32()];
            string kind = item.GetProperty("kind").GetString()!;
            int w = c.W, h = c.H, ox = c.Ox, oy = c.Oy;
            byte[] outRgba;
            int newW, newH, newOx, newOy;

            if (kind == "flip")
            {
                bool fx = item.GetProperty("flip_x").GetBoolean();
                bool fy = item.GetProperty("flip_y").GetBoolean();
                newW = w; newH = h;
                newOx = fx ? w - ox : ox;
                newOy = fy ? h - oy : oy;
                outRgba = new byte[w * h * 4];
                for (int y = 0; y < h; y++)
                    for (int x = 0; x < w; x++)
                    {
                        int sx = fx ? w - 1 - x : x;
                        int sy = fy ? h - 1 - y : y;
                        Array.Copy(c.Rgba, (sy * w + sx) * 4, outRgba, (y * w + x) * 4, 4);
                    }
            }
            else
            {
                int degrees = item.GetProperty("degrees").GetInt32();
                int angle = ((degrees + 360) % 360 + 360) % 360;
                if (angle == 0) { outRgba = (byte[])c.Rgba.Clone(); newW = w; newH = h; newOx = ox; newOy = oy; }
                else
                {
                    float rad = angle * 0.0174532924f;
                    (newW, newH, newOx, newOy) = RotationBound(w, h, rad, ox, oy);
                    double sin = Math.Sin(rad), cos = Math.Cos(rad);
                    outRgba = new byte[newW * newH * 4];
                    for (int dy = 0; dy < newH; dy++)
                        for (int dx = 0; dx < newW; dx++)
                        {
                            double qx = dx - newOx, qy = dy - newOy;
                            double vx = qx * cos + qy * sin;
                            double vy = -qx * sin + qy * cos;
                            int sx = (int)Math.Round(ox + vx);
                            int sy = (int)Math.Round(oy + vy);
                            Array.Copy(Sample(c.Rgba, w, h, sx, sy), 0, outRgba, (dy * newW + dx) * 4, 4);
                        }
                }
            }

            using var sha = System.Security.Cryptography.SHA256.Create();
            rows.Add(new
            {
                canvas = item.GetProperty("canvas").GetInt32(),
                kind,
                width = newW,
                height = newH,
                origin = new[] { newOx, newOy },
                sha256 = Convert.ToHexString(sha.ComputeHash(outRgba)).ToLowerInvariant(),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // 메인 윈도우 탭/명령 수명주기. 탭/Enabled는 WinForms 컨트롤을 만들 수 없어
    // 규칙을 옮겼고, 플러그인 로드 순서는 **실제** PluginContext + 어셈블리
    // 열거로 얻는다.
    static void MainWindow(string pluginBasePath, string pluginPath, string fixturePath)
    {
        var pluginAsm = System.Reflection.Assembly.LoadFrom(pluginBasePath);
        var contextType = pluginAsm.GetType("WzComparerR2.PluginBase.PluginContext")!;
        var entryType = pluginAsm.GetType("WzComparerR2.PluginBase.PluginEntry")!;
        object context = Activator.CreateInstance(contextType,
            System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic,
            null, new object[] { null }, null)!;
        var asm = System.Reflection.Assembly.LoadFrom(pluginPath);
        var activationOrder = asm.GetExportedTypes()
            .Where(t => t.IsSubclassOf(entryType) && !t.IsAbstract)
            .Select(t => t.Name)
            .ToList();

        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));

        var tabs = new List<string>();
        int selected = -1;
        var tabSelection = new List<object>();
        foreach (var tab in doc.RootElement.GetProperty("tabs").EnumerateArray())
        {
            tabs.Add(tab.GetString()!);
            if (selected < 0) selected = 0;
        }
        foreach (var sel in doc.RootElement.GetProperty("select").EnumerateArray())
        {
            int index = sel.GetInt32();
            if (index >= 0 && index < tabs.Count) selected = index;
            tabSelection.Add(new { index, selected, name = selected >= 0 ? tabs[selected] : (string)null! });
        }

        var commands = doc.RootElement.GetProperty("commands").EnumerateArray()
            .Select(c => new
            {
                id = c.GetProperty("id").GetString()!,
                requires = c.GetProperty("requires_selection").GetBoolean(),
                enabled = !c.GetProperty("requires_selection").GetBoolean(),
            }).ToList();
        var enabledAfter = new List<object>();
        foreach (var has in doc.RootElement.GetProperty("selection_events").EnumerateArray())
        {
            bool hasSelection = has.GetBoolean();
            var changed = new List<(string, bool)>();
            for (int i = 0; i < commands.Count; i++)
            {
                bool enabled = !commands[i].requires || hasSelection;
                if (commands[i].enabled != enabled)
                {
                    changed.Add((commands[i].id, enabled));
                    commands[i] = new { commands[i].id, commands[i].requires, enabled };
                }
            }
            enabledAfter.Add(new
            {
                has_selection = hasSelection,
                changed = changed.Select(c => new { id = c.Item1, enabled = c.Item2 }).ToList(),
                enabled = commands.Where(c => c.enabled).Select(c => c.id).ToList(),
            });
        }
        var dispatched = new List<object>();
        foreach (var id in doc.RootElement.GetProperty("dispatch").EnumerateArray())
        {
            string commandId = id.GetString()!;
            var cmd = commands.FirstOrDefault(c => c.id == commandId);
            dispatched.Add(new { id = commandId, executed = cmd != null && cmd.enabled });
        }

        var onLoad = doc.RootElement.GetProperty("on_load").EnumerateArray()
            .Select(p => new
            {
                name = p[0].GetString()!,
                ok = p[1].GetBoolean(),
                error = p[1].GetBoolean() ? (string)null! : "boom",
            }).ToList();
        var ran = onLoad.Select(p => p.name).ToList();
        var failures = onLoad.Where(p => !p.ok).Select(p => new { name = p.name, error = p.error }).ToList();

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            context_created = context != null,
            activation_order = activationOrder,
            tab_selection = tabSelection,
            enabled_after = enabledAfter,
            dispatched,
            on_load = new { ran, failures },
        }, new JsonSerializerOptions { WriteIndented = true }));
    }
    // `ReplaceDescTags`의 `#t` 정규식 치환을 실제 C# StringLinker로 실행한다.
    static void DescTags(string stringWzPath, string fixturePath)
    {
        var str = new Wz_Structure(); str.Load(stringWzPath);
        var linker = new StringLinker();
        LinkerCompat.Load(linker, str.wz_files[0], null, null);

        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        var regex = new System.Text.RegularExpressions.Regex(@"#(t)\s*(\d{1,9}).*?#");
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            string text = item.GetProperty("text").GetString()!;
            var replaced = regex.Replace(text, match =>
            {
                if (!int.TryParse(match.Groups[2].Value, out int id)) id = -1;
                StringResult sr = null;
                linker.StringItem.TryGetValue(id, out sr);
                sr ??= linker.StringEqp.TryGetValue(id, out var eqp) ? eqp : null;
                return sr?.Name ?? id.ToString();
            });
            rows.Add(new
            {
                id = item.GetProperty("id").GetInt32(),
                field = item.GetProperty("field").GetString(),
                replaced,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // 실제 C# `ItemStringHelper.GetItemPropString` 실행.
    static void ItemProps(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            string key = item.GetProperty("key").GetString()!;
            long value = item.GetProperty("value").GetInt64();
            if (!Enum.TryParse<WzComparerR2.CharaSim.ItemPropType>(key, out var propType))
            {
                rows.Add(new { id = item.GetProperty("id").GetInt32(), key, value, error = "unknown prop" });
                continue;
            }
            string text = WzComparerR2.CharaSim.ItemStringHelper.GetItemPropString(propType, value);
            rows.Add(new { id = item.GetProperty("id").GetInt32(), key, value, text });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // `GetGearPropString(propType, value, signFlag)` signFlag 0/1/2 실행.
    static void GearPropSigns(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            string key = item.GetProperty("key").GetString()!;
            long value = item.GetProperty("value").GetInt64();
            if (!Enum.TryParse<WzComparerR2.CharaSim.GearPropType>(key, out var propType))
            {
                rows.Add(new { key, value, flag = -1, error = "unknown" });
                continue;
            }
            for (int flag = 0; flag <= 2; flag++)
            {
                string text = WzComparerR2.CharaSim.ItemStringHelper.GetGearPropString(propType, value, flag);
                rows.Add(new { key, value, flag, text });
            }
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // `GetGearPropString22(propType, value, signFlag)` — (라벨, 값) 2열.
    static void GearPropPairs(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            string key = item.GetProperty("key").GetString()!;
            long value = item.GetProperty("value").GetInt64();
            if (!Enum.TryParse<WzComparerR2.CharaSim.GearPropType>(key, out var propType))
            {
                rows.Add(new { key, value, flag = -1, label = (string)null!, value_text = (string)null!, error = "unknown" });
                continue;
            }
            for (int flag = 0; flag <= 2; flag++)
            {
                var pair = WzComparerR2.CharaSim.ItemStringHelper.GetGearPropString22(propType, value, flag);
                rows.Add(new
                {
                    key,
                    value,
                    flag,
                    pair_null = pair == null,
                    label = pair?[0],
                    value_text = pair?[1],
                });
            }
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // `RenderHelper.DrawV6SkillDotline`의 브러시 타일 기하(전사 구현).
    static void Dotline(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            int x1 = item.GetProperty("x1").GetInt32();
            int x2 = item.GetProperty("x2").GetInt32();
            int y = item.GetProperty("y").GetInt32();
            int w = item.GetProperty("dot_width").GetInt32();
            int h = item.GetProperty("dot_height").GetInt32();
            var tiles = new List<object>();
            if (x2 > x1 && w > 0 && h > 0)
            {
                for (int x = x1; x < x2; x += w)
                    tiles.Add(new { x, y, width = Math.Min(w, x2 - x), height = h });
            }
            rows.Add(new { x1, x2, y, dot_width = w, dot_height = h, tiles });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }

    // 실제 `ItemStringHelper.GetItemCategoryName` 실행.
    static void ItemCategory(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            string name = item.GetString()!;
            var type = (WzComparerR2.CharaSim.Item.ItemType)Enum.Parse(
                typeof(WzComparerR2.CharaSim.Item.ItemType), name);
            rows.Add(new { name, text = WzComparerR2.CharaSim.ItemStringHelper.GetItemCategoryName(type) });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // 실제 `ItemStringHelper.GetSkillReqAmount` 실행.
    static void SkillReqAmount(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            int skillId = item.GetInt32();
            rows.Add(new
            {
                skill_id = skillId,
                amount_7 = WzComparerR2.CharaSim.ItemStringHelper.GetSkillReqAmount(skillId, 7),
                amount_1 = WzComparerR2.CharaSim.ItemStringHelper.GetSkillReqAmount(skillId, 1),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // 실제 `ItemStringHelper.ToCJKNumberExpr` (두 모드).
    static void CjkNumber(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            long value = item.GetInt64();
            rows.Add(new
            {
                value,
                plain = WzComparerR2.CharaSim.ItemStringHelper.ToCJKNumberExpr(value),
                detailed = WzComparerR2.CharaSim.ItemStringHelper.ToCJKNumberExpr(value, true),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // 실제 `ItemStringHelper.ToThousandsNumberExpr` / `GetMobSkillName`.
    static void Thousands(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            long value = item.GetInt64();
            rows.Add(new
            {
                value,
                kms = WzComparerR2.CharaSim.ItemStringHelper.ToThousandsNumberExpr(value),
                msea = WzComparerR2.CharaSim.ItemStringHelper.ToThousandsNumberExpr(value, true),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }

    static void MobSkill(string fixturePath)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            int id = item.GetInt32();
            rows.Add(new { id, name = WzComparerR2.CharaSim.ItemStringHelper.GetMobSkillName(id) });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // 실제 `GetMobCategoryName` / `GetAttackSpeedString` / `GetGearGradeString` / `GetGearPropDiffString`.
    static void SmallFormatters(string fixtureDir)
    {
        List<T> Load<T>(string name) =>
            JsonSerializer.Deserialize<List<T>>(File.ReadAllText(Path.Combine(fixtureDir, name)))!;

        var categories = Load<int>("mob_category_cases.json")
            .Select(id => new { id, name = WzComparerR2.CharaSim.ItemStringHelper.GetMobCategoryName(id) })
            .ToList();
        var speeds = Load<int>("attack_speed_cases.json")
            .Select(id => new { id, name = WzComparerR2.CharaSim.ItemStringHelper.GetAttackSpeedString(id) })
            .ToList();
        var grades = Load<string>("gear_grade_cases.json")
            .Select(name => new
            {
                name,
                text = Enum.TryParse<WzComparerR2.CharaSim.GearGrade>(name, out var g)
                    ? WzComparerR2.CharaSim.ItemStringHelper.GetGearGradeString(g)
                    : null,
            })
            .ToList();
        var diffs = System.Text.Json.JsonDocument.Parse(
            File.ReadAllText(Path.Combine(fixtureDir, "gear_diff_cases.json")))
            .RootElement.EnumerateArray().Select(x =>
            {
                string key = x.GetProperty("key").GetString()!;
                int value = x.GetProperty("value").GetInt32();
                int standard = x.GetProperty("standard").GetInt32();
                var prop = Enum.Parse<WzComparerR2.CharaSim.GearPropType>(key);
                return new
                {
                    key,
                    value,
                    standard,
                    text = WzComparerR2.CharaSim.ItemStringHelper.GetGearPropDiffString(prop, value, standard),
                };
            }).ToList();

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            categories,
            speeds,
            grades,
            diffs,
        }, new JsonSerializerOptions { WriteIndented = false }));
    }
    // 실제 `GetGearPropDiffString22` / `GetExtraJobReqString(int)` / `GetExtraJobReqStringList`.
    static void Diff22JobReq(string fixtureDir, string gearDiffCases, string jobIds, string jobLists)
    {
        var diffRows = new List<object>();
        var diffDoc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(gearDiffCases));
        foreach (var x in diffDoc.RootElement.EnumerateArray())
        {
            string key = x.GetProperty("key").GetString()!;
            int value = x.GetProperty("value").GetInt32();
            int standard = x.GetProperty("standard").GetInt32();
            var prop = Enum.Parse<WzComparerR2.CharaSim.GearPropType>(key);
            var res = WzComparerR2.CharaSim.ItemStringHelper.GetGearPropDiffString22(prop, value, standard);
            diffRows.Add(new { key, value, standard, label = res?[0], value_text = res?[1], suffix = res?[2], pair_null = res == null });
        }

        var ids = System.Text.Json.JsonDocument
            .Parse(File.ReadAllText(Path.Combine(fixtureDir, jobIds))).RootElement
            .EnumerateArray().Select(e => e.GetInt32())
            .Select(id => new
            {
                id,
                text = WzComparerR2.CharaSim.ItemStringHelper.GetExtraJobReqString(id),
            }).ToList();

        var lists = System.Text.Json.JsonDocument
            .Parse(File.ReadAllText(Path.Combine(fixtureDir, jobLists))).RootElement
            .EnumerateArray()
            .Select(e => e.EnumerateArray().Select(v => v.GetInt32()).ToList())
            .Select(jobs => new
            {
                jobs,
                normal = WzComparerR2.CharaSim.ItemStringHelper.GetExtraJobReqStringList(jobs),
                msn = WzComparerR2.CharaSim.ItemStringHelper.GetExtraJobReqStringList(jobs, true),
            }).ToList();

        Console.WriteLine(JsonSerializer.Serialize(new { diffs = diffRows, ids, lists },
            new JsonSerializerOptions { WriteIndented = false }));
    }
    // 실제 `ItemStringHelper.GetGearTypeString` — 모든 GearType 이름.
    static void GearTypeNames()
    {
        var rows = Enum.GetNames(typeof(WzComparerR2.CharaSim.GearType))
            .Select(name =>
            {
                var type = (WzComparerR2.CharaSim.GearType)Enum.Parse(
                    typeof(WzComparerR2.CharaSim.GearType), name);
                return new
                {
                    name,
                    text = WzComparerR2.CharaSim.ItemStringHelper.GetGearTypeString(type),
                };
            }).ToList();
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // 실제 `GetExtraJobReqString(GearType, ...)` / `GetAstraExtraJobReqString`.
    static void AstraJob(string fixturePath)
    {
        var names = JsonSerializer.Deserialize<List<string>>(File.ReadAllText(fixturePath))!;
        var rows = new List<object>();
        foreach (var name in names)
        {
            var type = (WzComparerR2.CharaSim.GearType)Enum.Parse(
                typeof(WzComparerR2.CharaSim.GearType), name);

            var table0 = new Dictionary<int, WzComparerR2.CharaSim.AstraSubWeaponInfo>
            {
                [0] = new WzComparerR2.CharaSim.AstraSubWeaponInfo(0, 0, 114),
            };
            var table7 = new Dictionary<int, WzComparerR2.CharaSim.AstraSubWeaponInfo>
            {
                [7] = new WzComparerR2.CharaSim.AstraSubWeaponInfo(7, 0, 112),
            };

            rows.Add(new
            {
                name,
                none = WzComparerR2.CharaSim.ItemStringHelper.GetExtraJobReqString(type),
                astra0 = WzComparerR2.CharaSim.ItemStringHelper.GetExtraJobReqString(type, false, table0, 0),
                astra7 = WzComparerR2.CharaSim.ItemStringHelper.GetExtraJobReqString(type, false, table7, 7),
                astra0_has = WzComparerR2.CharaSim.ItemStringHelper.GetExtraJobReqString(type, true, table0, 0),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // 실제 `Item.GetItemType` + `ItemStringHelper.GetItemCategoryName`.
    static void ItemTypes(string fixturePath)
    {
        var ids = JsonSerializer.Deserialize<List<int>>(File.ReadAllText(fixturePath))!;
        var rows = ids.Select(id =>
        {
            var type = WzComparerR2.CharaSim.Item.GetItemType(id);
            return new
            {
                id,
                type = type.ToString(),
                category = WzComparerR2.CharaSim.ItemStringHelper.GetItemCategoryName(type),
            };
        }).ToList();
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }
    // 실제 `Potential.CreateFromNode` + `ConvertSummary` + `ToString` +
    // `CheckOptionType` + `GetPotentialLevel`.
    static void PotentialCases(string wzPath, string fixturePath)
    {
        var str = new Wz_Structure();
        str.Load(wzPath);
        var root = str.wz_files[0].Node;
        var optionRoot = root.FindNodeByPath("ItemOption.img", true);
        if (optionRoot == null) throw new Exception("ItemOption.img not found");

        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        var optionTypes = new SortedSet<int>();
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            int code = item.GetProperty("code").GetInt32();
            int level = item.GetProperty("level").GetInt32();
            var codeNode = optionRoot.FindNodeByPath(code.ToString("d6"));
            var potential = WzComparerR2.CharaSim.Potential.CreateFromNode(codeNode, level);
            optionTypes.Add(item.GetProperty("option_type").GetInt32());
            rows.Add(new
            {
                code,
                level,
                created = potential != null,
                summary = potential?.ConvertSummary(),
                to_string = potential?.ToString(),
                is_ex = potential?.IsPotentialEx,
                option_type = potential?.optionType,
                req_level = potential?.reqLevel,
                weight = potential?.weight,
            });
        }

        var gearTypes = Enum.GetNames(typeof(WzComparerR2.CharaSim.GearType));
        var optionChecks = new List<object>();
        foreach (var typeName in gearTypes)
        {
            var type = (WzComparerR2.CharaSim.GearType)Enum.Parse(
                typeof(WzComparerR2.CharaSim.GearType), typeName);
            var checks = optionTypes.Select(t => new
            {
                option_type = t,
                allowed = WzComparerR2.CharaSim.Potential.CheckOptionType(t, type),
            }).ToList();
            optionChecks.Add(new { gear_type = typeName, checks });
        }

        var levels = Enumerable.Range(-2, 215)
            .Select(l => new { req_level = l, level = WzComparerR2.CharaSim.Potential.GetPotentialLevel(l) })
            .ToList();

        Console.WriteLine(JsonSerializer.Serialize(new { rows, option_checks = optionChecks, levels },
            new JsonSerializerOptions { WriteIndented = false }));
    }
    // 실제 `SetItem.CreateFromNode(setItemNode, optionNode)` 구조 덤프.
    internal static object SetItemPropValue(object value)
    {
        switch (value)
        {
            case int i: return i;
            case List<WzComparerR2.CharaSim.Potential> potens:
                return potens.Select(p => new
                {
                    code = p.code,
                    option_type = p.optionType,
                    req_level = p.reqLevel,
                    weight = p.weight,
                    summary = p.ConvertSummary(),
                }).ToList();
            case List<WzComparerR2.CharaSim.SetItemOptionToMob> list:
                return list.Select(o => new
                {
                    mobs = o.Mobs,
                    mob_name = o.MobName,
                    props = o.Props.ToDictionary(kv => kv.Key.ToString(), kv => kv.Value),
                }).ToList();
            case List<WzComparerR2.CharaSim.SetItemActiveSkill> skills:
                return skills.Select(s => new { skill_id = s.SkillID, level = s.Level }).ToList();
            case List<WzComparerR2.CharaSim.SetItemBonusByTime> bonuses:
                return bonuses.Select(b => new
                {
                    term_start = b.TermStart,
                    props = b.Props.ToDictionary(kv => kv.Key.ToString(), kv => kv.Value),
                }).ToList();
            default: return value?.ToString();
        }
    }

    internal static object SetItemRow(WzComparerR2.CharaSim.SetItem set)
    {
        var idParts = set.ItemIDs.Parts
            .OrderBy(kv => kv.Key)
            .Select(kv => new
            {
                part_id = kv.Key,
                represent_name = kv.Value.RepresentName,
                type_name = kv.Value.TypeName,
                by_gender = kv.Value.ByGender,
                item_ids = kv.Value.ItemIDs.Keys.OrderBy(x => x).ToList(),
            }).ToList();
        var effects = set.Effects
            .OrderBy(kv => kv.Key)
            .Select(kv => new
            {
                count = kv.Key,
                enabled = kv.Value.Enabled,
                props = kv.Value.Props.ToDictionary(p => p.Key.ToString(), p => SetItemPropValue(p.Value)),
            }).ToList();
        return new
        {
            set_item_id = set.SetItemID,
            set_item_name = set.SetItemName,
            complete_count = set.CompleteCount,
            parts = set.Parts,
            expand_tool_tip = set.ExpandToolTip,
            item_ids = idParts,
            effects,
        };
    }

    static void SetItems(string etcWzPath, string itemWzPath)
    {
        var etc = new Wz_Structure(); etc.Load(etcWzPath);
        var setRoot = etc.wz_files[0].Node.FindNodeByPath("SetItemInfo.img", true);
        var item = new Wz_Structure(); item.Load(itemWzPath);
        var optionRoot = item.wz_files[0].Node.FindNodeByPath("ItemOption.img", true);
        if (setRoot == null) throw new Exception("SetItemInfo.img not found");

        var rows = new List<object>();
        foreach (var node in setRoot.Nodes)
        {
            var set = WzComparerR2.CharaSim.SetItem.CreateFromNode(node, optionRoot);
            if (set == null) continue;
            rows.Add(SetItemRow(set));
        }

        Console.WriteLine(JsonSerializer.Serialize(new { count = rows.Count, rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }
    static void EasyCompare(string fixture, string outDir)
    {
        var doc = JsonDocument.Parse(File.ReadAllText(fixture));
        var manifest = new List<object>();
        Directory.CreateDirectory(outDir);
        foreach (var c in doc.RootElement.GetProperty("cases").EnumerateArray())
            EasyCompareReference.Reference.RunCase(c, outDir, manifest);
        Console.WriteLine(JsonSerializer.Serialize(new { cases = manifest }));
    }

    // ── Minimap / WorldMap UI 기하 (`UIMinimap2.cs`, `UIWorldMap.cs`) ──
    //
    // EmptyKeys.Windows(SharpDX) 컨트롤은 macOS에서 인스턴스화할 수 없으므로
    // 원본 `OnDraw`/`CalcControlSize` 의 계산 블록을 그대로 옮겨 실행한다.
    static void MapUi()
    {
        const int INSET_TOP = 61, INSET_BOTTOM = 9, INSET_LEFT = 9, INSET_RIGHT = 9;
        const double MIN_W = 128, MIN_H = 94, MAX_W = 1000, MAX_H = 1000;

        static double Clamp(double value, double min, double max)
            => value > max ? max : (value < min ? min : value);

        // `UIMinimap2.CalcControlSize`
        static (double w, double h, double aw, double ah) Layout(
            int cw, int ch, double[] labels)
        {
            double desireW = cw + INSET_LEFT + INSET_RIGHT;
            double desireH = ch + INSET_TOP + INSET_BOTTOM;
            foreach (var label in labels)
            {
                desireW = Math.Max(desireW, 48 + label);
            }
            double width = Clamp(desireW, MIN_W, MAX_W);
            double height = Clamp(desireH, MIN_H, MAX_H);
            double areaW = Math.Max(0, width - INSET_LEFT - INSET_RIGHT);
            double areaH = Math.Max(0, height - INSET_TOP - INSET_BOTTOM);
            return (width, height, areaW, areaH);
        }

        var layouts = new List<object>();
        foreach (var (cw, ch, labels) in new (int, int, double[])[]
        {
            (0, 0, new double[0]),
            (200, 150, new double[0]),
            (200, 150, new[] { 10.0, 40.0 }),
            (100, 100, new[] { 200.0 }),
            (2313, 1592, new[] { 55.0, 120.0 }),
            (3000, 2000, new double[0]),
            (61, 61, new[] { 300.0 }),
        })
        {
            var (w, h, aw, ah) = Layout(cw, ch, labels);
            layouts.Add(new { canvas = new[] { cw, ch }, labels, size = new[] { w, h }, area = new[] { aw, ah } });
        }

        // `MapArea.OnDraw` canvasPosCache 계산
        static (double x, double y) CanvasOffset(
            double viewW, double viewH, int cw, int ch,
            double camX, double camY, double camW, double camH,
            double prevX, double prevY)
        {
            // C# `canvasPos = new PointF(-this.canvasPosCache.X, -this.canvasPosCache.Y)`.
            double x = -prevX, y = -prevY;
            if (viewW >= cw) x = (viewW - cw) / 2;
            else
            {
                if (camX < x) x = camX;
                else if (camX + camW > x + viewW) x = camX + camW - viewW;
                x = -Clamp(x, 0, cw - viewW);
            }
            if (viewH >= ch) y = (viewH - ch) / 2;
            else
            {
                if (camY < y) y = camY;
                else if (camY + camH > y + viewH) y = camY + camH - viewH;
                y = -Clamp(y, 0, ch - viewH);
            }
            return (x, y);
        }

        var offsets = new List<object>();
        foreach (var (vw, vh, cw, ch, cx, cy, cwid, chgt, px, py) in new (double, double, int, int, double, double, double, double, double, double)[]
        {
            (230, 100, 200, 100, 0, 0, 50, 50, -50, -50),
            (300, 300, 1000, 1000, 100, 120, 100, 100, 200, 200),
            (300, 300, 1000, 1000, 100, 120, 100, 100, -150, -150),
            (300, 300, 1000, 1000, 400, 400, 100, 100, -500, -500),
            (300, 300, 1000, 1000, -20, -20, 100, 100, 100, 100),
            (300, 300, 1000, 1000, 900, 900, 50, 50, 0, 0),
            (300, 300, 1000, 1000, 5000, 5000, 50, 50, 0, 0),
            (982, 930, 2313, 1592, 1156, 796, 1000, 800, 0, 0),
            (982, 930, 2313, 1592, 0, 0, 1024, 768, 500, 500),
        })
        {
            var (x, y) = CanvasOffset(vw, vh, cw, ch, cx, cy, cwid, chgt, px, py);
            offsets.Add(new
            {
                view = new[] { vw, vh },
                canvas = new[] { cw, ch },
                camera = new[] { cx, cy, cwid, chgt },
                prev = new[] { px, py },
                offset = new[] { x, y },
            });
        }

        // 아이콘: `Round(iconPos.X - texture.Width / 2)`, Y 는 `-5` 추가.
        var icons = new List<object>();
        foreach (var (ox, oy, ix, iy, tw, th) in new (double, double, double, double, int, int)[]
        {
            (10, 20, 100, 100, 9, 7),
            (0, 0, 4.5, 6.5, 10, 10),
            (0, 0, 6.5, 8.5, 10, 10),
            (-5.5, 3.25, 12.5, 40.75, 15, 15),
            (100, 200, 150, 260, 10, 10),
            (-1000, -1000, -1000, -1000, 6, 6),
        })
        {
            int x = (int)Math.Round(ox + ix - tw / 2);
            int y = (int)Math.Round(oy + iy - th / 2 - 5);
            icons.Add(new { offset = new[] { ox, oy }, canvas_pos = new[] { ix, iy }, tex = new[] { tw, th }, rect = new[] { x, y, tw, th } });
        }

        // 카메라 월드 사각형 → 캔버스 사각형
        var cameraRects = new List<object>();
        foreach (var (rx, ry, rw, rh, cw, ch, camx, camy, camw, camh) in new (double, double, double, double, int, int, double, double, double, double)[]
        {
            (-1000, -500, 2000, 1000, 1000, 500, -100, -50, 200, 100),
            (-500, -300, 2000, 1200, 400, 240, 0, 0, 400, 240),
            (-10, -20, 100, 50, 2313, 1592, 0, 0, 800, 600),
        })
        {
            double sx = cw / rw, sy = ch / rh;
            cameraRects.Add(new
            {
                region = new[] { rx, ry, rw, rh },
                canvas = new[] { cw, ch },
                camera = new[] { camx, camy, camw, camh },
                rect = new[] { (camx - rx) * sx, (camy - ry) * sy, camw * sx, camh * sy },
            });
        }

        // `UIWorldMap`: baseOrigin (CMS WorldMap177 보정 포함)
        static (double x, double y) BaseOrigin(double aw, double ah, double ox, double oy, int tw, int th)
        {
            var baseOrigin = (x: aw / 2, y: ah / 2);
            if (tw != 0 && th != 0)
            {
                var rect = (left: baseOrigin.x - ox, top: baseOrigin.y - oy, right: baseOrigin.x - ox + tw, bottom: baseOrigin.y - oy + th);
                const int threshold = 10;
                if (rect.left < -threshold || rect.right > aw + threshold || rect.top < -threshold || rect.bottom > ah + threshold)
                {
                    var newOrigin = (x: tw / 2, y: th / 2);
                    var diff = (x: newOrigin.x - ox, y: newOrigin.y - oy);
                    baseOrigin = (baseOrigin.x - diff.x, baseOrigin.y - diff.y);
                }
            }
            return baseOrigin;
        }

        var baseOrigins = new List<object>();
        foreach (var (aw, ah, ox, oy, tw, th) in new (double, double, double, double, int, int)[]
        {
            (640, 480, 320, 235, 640, 470),
            (640, 480, 0, 0, 700, 500),
            (640, 480, 10, 10, 0, 0),
            (640, 480, 320, 240, 640, 480),
            (640, 480, 320, 240, 641, 481),
            (640, 480, 100, 100, 500, 400),
        })
        {
            var (x, y) = BaseOrigin(aw, ah, ox, oy, tw, th);
            baseOrigins.Add(new { area = new[] { aw, ah }, origin = new[] { ox, oy }, size = new[] { tw, th }, base_origin = new[] { x, y } });
        }

        static (double x, double y) ItemOrigin(double sx, double sy, double ox, double oy, bool prebb, double bx, double by)
        {
            double x = -sx + ox, y = -sy + oy;
            if (prebb) { x += bx; y += by; }
            return (x, y);
        }

        var itemOrigins = new List<object>();
        foreach (var (sx, sy, ox, oy, prebb, bx, by, baseOx, baseOy) in new (double, double, double, double, bool, double, double, double, double)[]
        {
            (10, 20, 9, 9, false, 320, 235, 320, 240),
            (10, 20, 9, 9, true, 320, 235, 320, 240),
            (-113, -29, 6, 6, false, 320, 235, 320, 240),
            (125, 82, 9, 9, false, 320, 235, 320, 240),
        })
        {
            var (x, y) = ItemOrigin(sx, sy, ox, oy, prebb, bx, by);
            itemOrigins.Add(new
            {
                spot = new[] { sx, sy },
                tex_origin = new[] { ox, oy },
                prebb,
                base_img_origin = new[] { bx, by },
                origin = new[] { x, y },
                base_origin = new[] { baseOx, baseOy },
                pos = new[] { baseOx - x, baseOy - y },
            });
        }

        // `QuestLimitInfo` → `SpotState[]` 누적 적용
        static (bool ov, bool vis, bool open, int img)[] SpotStates(
            int count, (int[] open, int[] close, bool isDefault, int? closeType, bool hasBase)[] rules, int? selected)
        {
            var states = new (bool ov, bool vis, bool open, int img)[count];
            if (selected == null) return states;
            for (int i = 0; i <= selected.Value && i < rules.Length; i++)
            {
                var rule = rules[i];
                if (rule.isDefault)
                {
                    for (int j = 0; j < count; j++) { states[j].ov = true; states[j].vis = false; }
                }
                foreach (var index in rule.close)
                {
                    if (index >= 0 && index < count)
                    {
                        states[index].ov = true; states[index].vis = true; states[index].open = false;
                        states[index].img = rule.closeType ?? -1;
                    }
                }
                foreach (var index in rule.open)
                {
                    if (index >= 0 && index < count)
                    {
                        states[index].ov = true; states[index].vis = true; states[index].open = true;
                        states[index].img = -1;
                    }
                }
            }
            return states;
        }

        static int? BaseOverride((int[] open, int[] close, bool isDefault, int? closeType, bool hasBase)[] rules, int? selected)
        {
            if (selected == null) return null;
            int? source = null;
            for (int i = 0; i <= selected.Value && i < rules.Length; i++)
            {
                if (rules[i].hasBase) source = i;
                else if (rules[i].isDefault) source = null;
            }
            return source;
        }

        var ruleSets = new (int count, (int[] open, int[] close, bool isDefault, int? closeType, bool hasBase)[] rules, int?[] selections)[]
        {
            (10, new[]
            {
                (new[] { 3, 5 }, new[] { 9 }, true, (int?)null, false),
                (new[] { 3 }, new[] { 7 }, false, (int?)4, true),
            }, new int?[] { null, 0, 1 }),
            (3, new[] { (new[] { 99 }, new[] { 100 }, false, (int?)null, false) }, new int?[] { 0 }),
            (5, new[] { (new int[0], new int[0], true, (int?)2, false) }, new int?[] { 0 }),
        };
        var quests = new List<object>();
        foreach (var (count, rules, selections) in ruleSets)
        {
            foreach (var selected in selections)
            {
                var states = SpotStates(count, rules, selected);
                quests.Add(new
                {
                    count,
                    rules = rules.Select(r => new
                    {
                        open_maps = r.open,
                        close_maps = r.close,
                        is_default = r.isDefault,
                        close_map_image_type = r.closeType,
                        has_base_img = r.hasBase,
                    }).ToArray(),
                    selected,
                    states = states.Select(s => new { is_override = s.ov, is_visible = s.vis, is_open = s.open, img_type = s.img }).ToArray(),
                    base_override = BaseOverride(rules, selected),
                });
            }
        }

        var fogs = new List<object>();
        foreach (var (count, selected) in new (int, int)[] { (3, 0), (3, 2), (3, 3), (3, -1), (0, 0) })
        {
            int draw = (selected > -1 && selected < count) ? selected + 1 : 0;
            fogs.Add(new { count, selected, draw });
        }

        var currents = new List<object>();
        foreach (var (mapNos, current) in new (int[][], int)[]
        {
            (new[] { new[] { 1, 2 }, new[] { 3 }, new[] { 2, 5 } }, 3),
            (new[] { new[] { 1, 2 }, new[] { 3 }, new[] { 2, 5 } }, 2),
            (new[] { new[] { 1, 2 }, new[] { 3 }, new[] { 2, 5 } }, 9),
        })
        {
            int? index = null;
            for (int i = 0; i < mapNos.Length; i++)
            {
                if (Array.IndexOf(mapNos[i], current) >= 0) index = i;
            }
            currents.Add(new { map_nos = mapNos, current, index });
        }

        static int Level(string[] names, string[] parents, int index)
        {
            var visited = new HashSet<int>();
            int level = 0;
            int? current = index;
            while (current != null)
            {
                if (!visited.Add(current.Value)) break;
                level++;
                var parent = parents[current.Value];
                current = parent == null ? (int?)null : Array.IndexOf(names, parent);
                if (current == -1) current = null;
            }
            return level;
        }

        var jumps = new List<object>();
        foreach (var (names, parents, contains) in new (string[], string[], bool[])[]
        {
            (new[] { "WorldMap", "WorldMap010", "WorldMap0103" },
             new[] { null, "WorldMap", "WorldMap010" },
             new[] { true, true, true }),
            (new[] { "WorldMap", "WorldMap010", "WorldMap0103" },
             new[] { null, "WorldMap", "WorldMap010" },
             new[] { false, false, false }),
            (new[] { "A", "B" }, new[] { "B", "A" }, new[] { true, false }),
        })
        {
            int? best = null; int bestLevel = -1;
            for (int i = 0; i < names.Length; i++)
            {
                if (!contains[i]) continue;
                int level = Level(names, parents, i);
                if (level > bestLevel) { best = i; bestLevel = level; }
            }
            jumps.Add(new { names, parents, contains, index = best ?? 0 });
        }

        var hits = new List<object>();
        var hitRects = new (double x, double y, double w, double h)[]
        {
            (0, 0, 10, 10), (5, 5, 10, 10), (-5, -5, 4, 4),
        };
        foreach (var (px, py) in new[] { (6.0, 6.0), (1.0, 1.0), (20.0, 20.0), (5.0, 5.0), (-5.0, -5.0) })
        {
            int? index = null;
            for (int i = hitRects.Length - 1; i >= 0; i--)
            {
                var r = hitRects[i];
                bool contains = px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h;
                if (contains) { index = i; break; }
            }
            hits.Add(new { rects = hitRects.Select(r => new[] { r.x, r.y, r.w, r.h }).ToArray(), probe = new[] { px, py }, index });
        }

        var payload = new
        {
            layouts,
            offsets,
            icons,
            camera_rects = cameraRects,
            base_origins = baseOrigins,
            item_origins = itemOrigins,
            quests,
            fogs,
            currents,
            jumps,
            hits,
        };
        Console.WriteLine(JsonSerializer.Serialize(payload, new JsonSerializerOptions { WriteIndented = true }));
    }


    // ── CharaSim 모델 대조 (GearLevelInfo / GearSealedInfo / Addition / Morph) ──

    // 실제 `GearPropType` enum 이름/값 표.
    static void GearPropTypes()
    {
        var rows = Enum.GetNames(typeof(WzComparerR2.CharaSim.GearPropType))
            .Select(name =>
            {
                var value = (WzComparerR2.CharaSim.GearPropType)Enum.Parse(
                    typeof(WzComparerR2.CharaSim.GearPropType), name);
                return new { name, value = (int)value };
            })
            .ToList();
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }

    static IEnumerable<string> SplitWzFiles(string root)
    {
        return Directory.EnumerateFiles(root, "*_000.wz", SearchOption.AllDirectories)
            .Where(p => !p.Contains("/_Canvas/") && !p.Contains("\\_Canvas\\"))
            .OrderBy(p => p, StringComparer.Ordinal);
    }

    static IEnumerable<(string file, Wz_Node image)> EnumerateImages(string wzPath)
    {
        var st = new Wz_Structure();
        st.Load(wzPath);
        var root = st.wz_files[0].Node;
        var file = Path.GetFileName(wzPath);
        foreach (Wz_Node node in root.Nodes)
        {
            if (node.Value is not Wz_Image img) continue;
            if (!img.TryExtract()) continue;
            yield return (file, img.Node);
        }
    }

    // Gear.cs / Item.cs 의 `info/level` 조립부.
    static List<WzComparerR2.CharaSim.GearLevelInfo> ParseLevels(Wz_Node levelNode)
    {
        var levels = new List<WzComparerR2.CharaSim.GearLevelInfo>();
        var infoNode = levelNode.Nodes["info"];
        if (infoNode != null)
        {
            for (int i = 1; ; i++)
            {
                var levelInfoNode = infoNode.Nodes[i.ToString()];
                if (levelInfoNode == null) break;
                var info = WzComparerR2.CharaSim.GearLevelInfo.CreateFromNode(levelInfoNode);
                int lv;
                Int32.TryParse(levelInfoNode.Text, out lv);
                info.Level = lv;
                levels.Add(info);
            }
        }

        var caseNode = levelNode.Nodes["case"];
        if (caseNode != null)
        {
            int probTotal = 0;
            foreach (Wz_Node caseItem in caseNode.Nodes)
            {
                int prob = caseItem.Nodes["prob"].GetValueEx(0);
                probTotal += prob;
                foreach (var info in levels)
                {
                    var caseLevel = caseItem.Nodes[info.Level.ToString()];
                    if (caseLevel == null) continue;
                    var caseHS = caseLevel.Nodes["hs"];
                    if (caseHS != null) info.HS = caseHS.GetValue<string>();
                    var caseSkill = caseLevel.Nodes["Skill"];
                    if (caseSkill != null)
                    {
                        foreach (Wz_Node skillNode in caseSkill.Nodes)
                        {
                            int id = skillNode.Nodes["id"].GetValueEx(-1);
                            int level = skillNode.Nodes["level"].GetValueEx(-1);
                            if (id >= 0 && level >= 0) info.Skills[id] = level;
                        }
                    }
                    var equipSkill = caseLevel.Nodes["EquipmentSkill"];
                    if (equipSkill != null)
                    {
                        foreach (Wz_Node skillNode in equipSkill.Nodes)
                        {
                            int id = skillNode.Nodes["id"].GetValueEx(-1);
                            int level = skillNode.Nodes["level"].GetValueEx(-1);
                            if (id >= 0 && level >= 0) info.EquipmentSkills[id] = level;
                        }
                    }
                    info.Prob = prob;
                }
            }
            foreach (var info in levels) info.ProbTotal = probTotal;
        }
        return levels;
    }

    static object DumpLevels(List<WzComparerR2.CharaSim.GearLevelInfo> levels)
    {
        return levels.Select(info => new
        {
            level = info.Level,
            exp = info.Exp,
            point = info.Point,
            dec_point = info.DecPoint,
            bonus_props = info.BonusProps
                .OrderBy(kv => (int)kv.Key)
                .Select(kv => new
                {
                    value = (int)kv.Key,
                    name = Enum.GetName(typeof(WzComparerR2.CharaSim.GearPropType), kv.Key),
                    min = kv.Value.Min,
                    max = kv.Value.Max,
                })
                .ToList(),
            hs = info.HS,
            prob = info.Prob,
            prob_total = info.ProbTotal,
            skills = info.Skills.OrderBy(kv => kv.Key).Select(kv => new[] { kv.Key, kv.Value }).ToList(),
            equipment_skills = info.EquipmentSkills.OrderBy(kv => kv.Key)
                .Select(kv => new[] { kv.Key, kv.Value }).ToList(),
        }).ToList();
    }

    // 실제 데이터 전체에서 `info/level` 을 덤프한다.
    static void GearLevels(params string[] dataRoots)
    {
        var rows = new List<object>();
        foreach (var wz in dataRoots.SelectMany(SplitWzFiles))
        {
            foreach (var (file, image) in EnumerateImages(wz))
            {
                var info = image.Nodes["info"];
                var levelNode = info?.Nodes["level"];
                if (levelNode == null) continue;
                rows.Add(new
                {
                    file,
                    image = image.Text,
                    fix_level = levelNode.Nodes["fixLevel"].GetValueEx(0) != 0,
                    levels = DumpLevels(ParseLevels(levelNode)),
                });
            }
        }
        Console.WriteLine(JsonSerializer.Serialize(new { count = rows.Count, rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }

    // 실제 데이터 전체에서 `info/addition` 을 덤프한다.
    static void Additions(params string[] dataRoots)
    {
        var rows = new List<object>();
        foreach (var wz in dataRoots.SelectMany(SplitWzFiles))
        {
            foreach (var (file, image) in EnumerateImages(wz))
            {
                var additionNode = image.Nodes["info"]?.Nodes["addition"];
                if (additionNode == null) continue;
                bool hideDesc = false;
                var additions = new List<object>();
                foreach (Wz_Node addiNode in additionNode.Nodes)
                {
                    if (addiNode.Text == "hideDesc")
                    {
                        hideDesc = true;
                        continue;
                    }
                    var addi = WzComparerR2.CharaSim.Addition.CreateFromNode(addiNode);
                    if (addi == null) continue;
                    additions.Add(new
                    {
                        type = addi.Type.ToString(),
                        type_value = (int)addi.Type,
                        con_type = (int)addi.ConType,
                        con_type_name = addi.ConType.ToString(),
                        con_value = addi.ConValue,
                        props = addi.Props.OrderBy(kv => kv.Key, StringComparer.Ordinal)
                            .Select(kv => new[] { kv.Key, kv.Value }).ToList(),
                        prop_string = addi.GetPropString(),
                        con_string = addi.GetConString(),
                    });
                }
                rows.Add(new { file, image = image.Text, hide_desc = hideDesc, additions });
            }
        }
        Console.WriteLine(JsonSerializer.Serialize(new { count = rows.Count, rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }

    // `BitmapOrigin.CreateFromNode` 의 GDI 없는 등가물 (UOL + Png + origin).
    static object? DumpOrigin(Wz_Node node)
    {
        if (node == null) return null;
        var resolved = node.ResolveUol();
        if (resolved == null) return null;
        var source = resolved.Nodes["source"]?.GetValueEx<string>(null);
        Wz_Node linkNode = resolved;
        var inlink = resolved.Nodes["_inlink"]?.GetValueEx<string>(null);
        if (!string.IsNullOrEmpty(inlink))
        {
            var img = resolved.GetNodeWzImage();
            linkNode = img?.Node.FindNodeByPath(true, inlink.Split('/')) ?? resolved;
        }
        else if (!string.IsNullOrEmpty(source))
        {
            return null; // 다른 WZ 파일 검색은 하네스 범위 밖
        }
        var png = (Wz_Png)linkNode.Value;
        var originNode = resolved.Nodes["origin"];
        var vec = originNode?.GetValue<Wz_Vector>();
        return new
        {
            has_png = png != null,
            width = png?.Width ?? 0,
            height = png?.Height ?? 0,
            origin_x = vec?.X ?? 0,
            origin_y = vec?.Y ?? 0,
        };
    }

    static void SealedInfo(params string[] dataRoots)
    {
        var rows = new List<object>();
        foreach (var wz in dataRoots.SelectMany(SplitWzFiles))
        {
            foreach (var (file, image) in EnumerateImages(wz))
            {
                var sealedNode = image.Nodes["info"]?.Nodes["sealed"];
                if (sealedNode == null) continue;
                var infoNode = sealedNode.Nodes["info"];
                var seals = new List<object>();
                if (infoNode != null)
                {
                    foreach (Wz_Node levelNode in infoNode.Nodes)
                    {
                        int lv;
                        Int32.TryParse(levelNode.Text, out lv);
                        // GDI `BitmapOrigin` 대신 UOL/Png/원점만 덤프한다.
                        // (실데이터 0건이라 이 경로는 아직 비어 있다.)
                        int exp = 0;
                        bool hasIcon = false;
                        var props = new SortedDictionary<int, (string? name, int value)>();
                        foreach (Wz_Node sub in levelNode.Nodes)
                        {
                            switch (sub.Text)
                            {
                                case "exp": exp = sub.GetValue(0); break;
                                case "icon":
                                case "iconRaw": hasIcon = true; break;
                                default:
                                    var type = (WzComparerR2.CharaSim.GearPropType)Enum.Parse(
                                        typeof(WzComparerR2.CharaSim.GearPropType), sub.Text, true);
                                    props[(int)type] = (Enum.GetName(
                                        typeof(WzComparerR2.CharaSim.GearPropType), type), sub.GetValue(0));
                                    break;
                            }
                        }
                        seals.Add(new
                        {
                            level = lv,
                            exp,
                            has_icon = hasIcon,
                            icon = DumpOrigin(levelNode.Nodes["icon"]),
                            icon_raw = DumpOrigin(levelNode.Nodes["iconRaw"]),
                            bonus_props = props.Select(kv => new
                            {
                                value = kv.Key,
                                name = kv.Value.name,
                                value_int = kv.Value.value,
                            }).ToList(),
                        });
                    }
                }
                rows.Add(new { file, image = image.Text, seals });
            }
        }
        Console.WriteLine(JsonSerializer.Serialize(new { count = rows.Count, rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }

    // 실제 `Morph` 데이터. `BitmapOrigin` 대신 UOL/Png/origin 만 덤프한다.
    static void MorphModels(string morphWzPath)
    {
        var st = new Wz_Structure();
        st.Load(morphWzPath);
        var rows = new List<object>();
        foreach (Wz_Node node in st.WzNode.Nodes)
        {
            if (node.Value is not Wz_Image img) continue;
            if (!img.TryExtract()) continue;
            var image = img.Node;
            var m = System.Text.RegularExpressions.Regex.Match(image.Text, @"^(\d+)\.img$");
            if (!(m.Success && Int32.TryParse(m.Result("$1"), out var id))) continue;

            int speed = 0, jump = 0, swim = 0, fs = 0, morphEffect = 0;
            bool noCancelDamage = false, noCancelMouse = false, superman = false, kaiser = false;
            var infoNode = image.FindNodeByPath("info")?.ResolveUol();
            if (infoNode != null)
            {
                foreach (var propNode in infoNode.Nodes)
                {
                    switch (propNode.Text)
                    {
                        case "speed": speed = propNode.GetValueEx<int>(0); break;
                        case "jump": jump = propNode.GetValueEx<int>(0); break;
                        case "swim": swim = propNode.GetValueEx<int>(0); break;
                        case "fs": fs = propNode.GetValueEx<int>(0); break;
                        case "morphEffect": morphEffect = propNode.GetValueEx<int>(0); break;
                        case "noCancelDamage": noCancelDamage = propNode.GetValueEx<int>(0) != 0; break;
                        case "noCancelMouse": noCancelMouse = propNode.GetValueEx<int>(0) != 0; break;
                        case "kaiser": kaiser = propNode.GetValueEx<int>(0) != 0; break;
                        case "superman": superman = propNode.GetValueEx<int>(0) != 0; break;
                    }
                }
            }

            // Morph.cs 의 프레임 루프. Bitmap 대신 Png 크기로 1x1 판정.
            object chosen = new { has_png = false, width = 0, height = 0, origin_x = 0, origin_y = 0 };
            foreach (var action in new[] { @"stand\0", @"walk\0", @"fly\0" })
            {
                var actNode = image.FindNodeByPath(action);
                chosen = actNode == null
                    ? new { has_png = false, width = 0, height = 0, origin_x = 0, origin_y = 0 }
                    : DumpOrigin(actNode)!;
                var png = actNode?.ResolveUol()?.Value as Wz_Png;
                if (png != null && !(png.Width == 1 && png.Height == 1)) break;
            }

            rows.Add(new
            {
                image = image.Text,
                id,
                speed,
                jump,
                swim,
                fs,
                morph_effect = morphEffect,
                no_cancel_damage = noCancelDamage,
                no_cancel_mouse = noCancelMouse,
                superman,
                kaiser,
                @default = chosen,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(new { count = rows.Count, rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }

    // 합성 sealed 노드 (`{name, children}` JSON) — 아이콘이 없는 케이스만
    // 실제 `GearSealedInfo.CreateFromNode` 로 돌린다.
    // ── Familiar 모델 (합성 노드) ─────────────────────────────────────
    //
    // `Familiar.CreateFromNode` 는 GDI `BitmapOrigin` 을 만들기 때문에
    // Png 값을 잠시 null 로 바꿔 픽셀 생성을 건너뛰고, UOL 해석 후
    // PNG 존재/크기/origin 만 따로 덤프한다 (Rust `BitmapOriginRef` 와 동일).
    static void FamiliarModels(string path)
    {
        var doc = JsonDocument.Parse(File.ReadAllText(path));
        var results = new List<object>();
        foreach (var elem in doc.RootElement.GetProperty("nodes").EnumerateArray())
        {
            var root = Build(elem);
            var pngs = new Dictionary<Wz_Node, (int w, int h)>();
            NeutralizePng(root, pngs);

            var fam = WzComparerR2.CharaSim.Familiar.CreateFromNode(root, null, null);
            if (fam == null)
            {
                results.Add(null);
                continue;
            }

            var cover = FamiliarCoverNode(root);
            (int w, int h) size = default;
            if (cover != null) pngs.TryGetValue(cover, out size);
            var origin = cover?.FindNodeByPath("origin")?.GetValue<Wz_Vector>();
            results.Add(new
            {
                familiar_id = fam.FamiliarID,
                mob_id = fam.MobID,
                monster_card_id = fam.MonsterCardID,
                familiar_category = fam.FamiliarCategory,
                skill_id = fam.SkillID,
                skill_effect_after = fam.SkillEffectAfter,
                range = fam.Range,
                familiar_attribute = fam.FamiliarAttribute,
                cover = new
                {
                    has_png = cover != null && pngs.ContainsKey(cover),
                    width = size.w,
                    height = size.h,
                    origin_x = origin?.X ?? 0,
                    origin_y = origin?.Y ?? 0,
                },
            });
        }

        Console.WriteLine(JsonSerializer.Serialize(
            new { nodes = results },
            new JsonSerializerOptions { WriteIndented = true }));
    }

    internal static void NeutralizePng(Wz_Node node, Dictionary<Wz_Node, (int w, int h)> pngs)
    {
        if (node.Value is Wz_Png png)
        {
            pngs[node] = (png.Width, png.Height);
            node.Value = null;
        }
        foreach (Wz_Node child in node.Nodes)
            NeutralizePng(child, pngs);
    }

    internal static Wz_Node FamiliarCoverNode(Wz_Node root)
    {
        Wz_Node cover = root.FindNodeByPath("stand\\0")?.ResolveUol();
        var info = root.FindNodeByPath("info")?.ResolveUol();
        if (info != null)
        {
            foreach (Wz_Node sub in info.Nodes)
            {
                if (sub.Text == "portrait")
                    cover = sub.ResolveUol();
            }
        }
        return cover;
    }

    static void SealedFixture(string fixturePath)
    {
        var root = Build(JsonDocument.Parse(File.ReadAllText(fixturePath)).RootElement);
        var rows = new List<object>();
        foreach (var child in root.Nodes["sealed"].Nodes["info"].Nodes)
        {
            int lv;
            Int32.TryParse(child.Text, out lv);

            // 아이콘이 있으면 GDI `BitmapOrigin` 대신 UOL/Png/원점만 확인한다.
            bool hasIconNode = child.Nodes["icon"] != null || child.Nodes["iconRaw"] != null;
            if (!hasIconNode)
            {
                var info = WzComparerR2.CharaSim.GearSealedInfo.CreateFromNode(child, null, null);
                info.Level = lv;
                rows.Add(new
                {
                    name = child.Text,
                    level = info.Level,
                    exp = info.Exp,
                    has_icon = info.HasIcon,
                    icon = (object?)null,
                    icon_raw = (object?)null,
                    bonus_props = info.BonusProps.OrderBy(kv => (int)kv.Key)
                        .Select(kv => new
                        {
                            value = (int)kv.Key,
                            name = Enum.GetName(typeof(WzComparerR2.CharaSim.GearPropType), kv.Key),
                            value_int = kv.Value,
                        }).ToList(),
                });
                continue;
            }

            int exp = 0;
            var props = new SortedDictionary<int, (string? name, int value)>();
            foreach (Wz_Node sub in child.Nodes)
            {
                switch (sub.Text)
                {
                    case "exp": exp = sub.GetValue(0); break;
                    case "icon":
                    case "iconRaw": break;
                    default:
                        var type = (WzComparerR2.CharaSim.GearPropType)Enum.Parse(
                            typeof(WzComparerR2.CharaSim.GearPropType), sub.Text, true);
                        props[(int)type] = (Enum.GetName(typeof(WzComparerR2.CharaSim.GearPropType), type),
                            sub.GetValue(0));
                        break;
                }
            }
            rows.Add(new
            {
                name = child.Text,
                level = lv,
                exp,
                has_icon = true,
                icon = DumpOrigin(child.Nodes["icon"]),
                icon_raw = DumpOrigin(child.Nodes["iconRaw"]),
                bonus_props = props.Select(kv => new
                {
                    value = kv.Key,
                    name = kv.Value.name,
                    value_int = kv.Value.value,
                }).ToList(),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = false }));
    }

    // ── Item 모델 대조 (Item.cs / ItemPropType / ItemSpecType / ItemCoreSpecType) ──

    // 세 enum 의 실제 이름/값 표.
    static void ItemEnums()
    {
        static List<object> Table(Type t) => Enum.GetNames(t)
            .Select(name =>
            {
                var value = (int)Enum.Parse(t, name);
                return (object)new { name, value };
            })
            .ToList();
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            props = Table(typeof(WzComparerR2.CharaSim.ItemPropType)),
            specs = Table(typeof(WzComparerR2.CharaSim.ItemSpecType)),
            core_specs = Table(typeof(WzComparerR2.CharaSim.ItemCoreSpecType)),
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    static string ItemWzPath(string dataRoot, string group)
    {
        return group == "Item"
            ? Path.Combine(dataRoot, "Item", "Item_000.wz")
            : Path.Combine(dataRoot, "Item", group, group + "_000.wz");
    }

    // `BitmapOrigin.CreateFromNode` 의 해석부 (source 는 다른 WZ 라 범위 밖).
    static (Wz_Node resolved, Wz_Node link) ResolveOriginNode(Wz_Node node)
    {
        if (node == null) return (null, null);
        var resolved = node.ResolveUol();
        if (resolved == null) return (null, null);
        var source = resolved.Nodes["source"]?.GetValueEx<string>(null);
        Wz_Node linkNode = resolved;
        var inlink = resolved.Nodes["_inlink"]?.GetValueEx<string>(null);
        if (!string.IsNullOrEmpty(inlink))
        {
            var img = resolved.GetNodeWzImage();
            linkNode = img?.Node.FindNodeByPath(true, inlink.Split('/')) ?? resolved;
        }
        else if (!string.IsNullOrEmpty(source))
        {
            // 다른 WZ 파일 검색은 하네스 범위 밖 — png 없음으로 둔다.
            return (resolved, null);
        }
        return (resolved, linkNode);
    }

    // (has_png, width, height, origin_x, origin_y) — 서명과 JSON 이 공유한다.
    static (int has, int w, int h, int ox, int oy) OriginSig(Wz_Node node)
    {
        var (resolved, linkNode) = ResolveOriginNode(node);
        var png = linkNode?.Value as Wz_Png;
        var vec = resolved?.Nodes["origin"]?.GetValue<Wz_Vector>();
        return (png != null ? 1 : 0, png?.Width ?? 0, png?.Height ?? 0, vec?.X ?? 0, vec?.Y ?? 0);
    }

    static object OriginJson((int has, int w, int h, int ox, int oy) sig) => new
    {
        has_png = sig.has != 0,
        width = sig.w,
        height = sig.h,
        origin_x = sig.ox,
        origin_y = sig.oy,
    };

    sealed class ItemIconSlots
    {
        public Wz_Node Icon, IconRaw, Sample;
        public object IconValue, IconRawValue, SampleValue;
        public (int has, int w, int h, int ox, int oy) IconSig, IconRawSig, SampleSig;
    }

    // `Item.CreateFromNode` 은 `BitmapOrigin.CreateFromNode` 로 GDI 픽셀을 만든다.
    // macOS 에서는 불가능하므로 icon/iconRaw/sample 노드 값을 잠시 null 로
    // 바꿔 그 분기만 건너뛴다. 원본/크기/origin 은 미리 덤프해 둔다.
    static ItemIconSlots NeutralizeItemIcons(Wz_Node itemNode)
    {
        var slots = new ItemIconSlots();
        var resolved = itemNode.ResolveUol() ?? itemNode;
        var info = resolved.FindNodeByPath("info")?.ResolveUol();
        if (info != null)
        {
            slots.Icon = info.Nodes["icon"];
            slots.IconRaw = info.Nodes["iconRaw"];
            slots.Sample = info.Nodes["sample"];
        }
        slots.IconSig = OriginSig(slots.Icon);
        slots.IconRawSig = OriginSig(slots.IconRaw);
        slots.SampleSig = OriginSig(slots.Sample);
        slots.IconValue = slots.Icon?.Value;
        slots.IconRawValue = slots.IconRaw?.Value;
        slots.SampleValue = slots.Sample?.Value;
        if (slots.Icon != null) slots.Icon.Value = null;
        if (slots.IconRaw != null) slots.IconRaw.Value = null;
        if (slots.Sample != null) slots.Sample.Value = null;

        // 원본 `Item.CreateFromNode` 의 icon/iconRaw 대체.
        if (slots.IconSig.has == 0) slots.IconSig = slots.IconRawSig;
        else if (slots.IconRawSig.has == 0) slots.IconRawSig = slots.IconSig;
        return slots;
    }

    static void RestoreItemIcons(ItemIconSlots slots)
    {
        if (slots.Icon != null) slots.Icon.Value = slots.IconValue;
        if (slots.IconRaw != null) slots.IconRaw.Value = slots.IconRawValue;
        if (slots.Sample != null) slots.Sample.Value = slots.SampleValue;
    }

    static long? ItemNodeValue(Wz_Node node)
    {
        if (node == null || node.Value == null) return 0;
        try { return Convert.ToInt64(node.Value); }
        catch { return (long?)null; }
    }

    static int? ItemNodeInt(Wz_Node node)
    {
        if (node == null || node.Value == null) return 0;
        try { return Convert.ToInt32(node.Value); }
        catch { return (int?)null; }
    }

    static object ItemCoreSpecJson(Wz_Node node)
    {
        var children = node.Nodes
            .Select(sub => new object[] { sub.Text, ItemNodeValue(sub) })
            .ToList();
        int? firstNumeric = null;
        foreach (Wz_Node sub in node.Nodes)
        {
            if (int.TryParse(sub.Text, out var value))
            {
                firstNumeric = value;
                break;
            }
        }
        return new
        {
            name = node.Text,
            value = ItemNodeValue(node),
            text = node.Value == null ? "" : Convert.ToString(node.Value),
            children,
            desc = Convert.ToString(node.Nodes["desc"]?.Value),
            mob_id = ItemNodeInt(node.Nodes["mobID"]),
            first_numeric_child = firstNumeric,
        };
    }

    static object ItemModelRow(
        WzComparerR2.CharaSim.Item item,
        ItemIconSlots icons)
    {
        int baseTypeCode = item.ItemID / 1000000;
        return new
        {
            id = item.ItemID,
            type = item.type.ToString(),
            type_code = (int)item.type,
            base_type_code = baseTypeCode,
            base_type = Enum.GetName(
                typeof(WzComparerR2.CharaSim.ItemBaseType), (WzComparerR2.CharaSim.ItemBaseType)baseTypeCode),
            level = item.Level,
            damage_skin_id = item.DamageSkinID,
            consumable_from = item.ConsumableFrom,
            end_use_date = item.EndUseDate,
            sample_path = item.SamplePath,
            familiar_id = item.FamiliarID,
            grade = item.Grade,
            props = item.Props.OrderBy(kv => (int)kv.Key).Select(kv => new
            {
                value = (int)kv.Key,
                name = Enum.GetName(typeof(WzComparerR2.CharaSim.ItemPropType), kv.Key),
                v = kv.Value,
            }).ToList(),
            specs = item.Specs.OrderBy(kv => (int)kv.Key).Select(kv => new
            {
                value = (int)kv.Key,
                name = Enum.GetName(typeof(WzComparerR2.CharaSim.ItemSpecType), kv.Key),
                v = kv.Value,
            }).ToList(),
            core_specs = item.CoreSpecs.OrderBy(kv => (int)kv.Key).Select(kv => new
            {
                value = (int)kv.Key,
                name = Enum.GetName(typeof(WzComparerR2.CharaSim.ItemCoreSpecType), kv.Key),
                node = ItemCoreSpecJson(kv.Value),
            }).ToList(),
            add_tooltips = item.AddTooltips,
            recipes = item.Recipes,
            levels = item.Levels == null ? (object)null : DumpLevels(item.Levels),
            cash = item.Cash,
            time_limited = item.TimeLimited,
            show_cosmetic = item.ShowCosmetic,
            is_pet = item.IsPet,
            icon = OriginJson(icons.IconSig),
            icon_raw = OriginJson(icons.IconRawSig),
            sample = OriginJson(icons.SampleSig),
        };
    }

    // 서명용 문자열 escape — 필드/레코드 구분자와 `\` 만 막는다.
    static string ItemEsc(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        return text.Replace("\\", "\\\\")
            .Replace("\u001e", "\\e")
            .Replace("\u001f", "\\f");
    }

    static void ItemSigField(StringBuilder sb, string text) =>
        sb.Append(ItemEsc(text)).Append('\u001f');

    static void ItemSigValue(StringBuilder sb, long value) =>
        sb.Append(value.ToString(CultureInfo.InvariantCulture)).Append('\u001f');

    // Rust `item_signature` 와 같은 순서/구분자. 해시 전용.
    static string ItemSignature(WzComparerR2.CharaSim.Item item, ItemIconSlots icons)
    {
        var sb = new StringBuilder();
        ItemSigValue(sb, item.ItemID);
        ItemSigValue(sb, (int)item.type);
        ItemSigValue(sb, item.ItemID / 1000000);
        ItemSigValue(sb, item.Level);
        ItemSigValue(sb, item.DamageSkinID ?? -1);
        ItemSigValue(sb, item.FamiliarID ?? -1);
        ItemSigValue(sb, item.Grade);
        ItemSigField(sb, item.ConsumableFrom == null ? "\u0001null" : item.ConsumableFrom);
        ItemSigField(sb, item.EndUseDate == null ? "\u0001null" : item.EndUseDate);
        ItemSigField(sb, item.SamplePath == null ? "\u0001null" : item.SamplePath);

        foreach (var kv in item.Props.OrderBy(kv => (int)kv.Key))
        {
            sb.Append('P');
            ItemSigValue(sb, (int)kv.Key);
            ItemSigField(sb, Enum.GetName(typeof(WzComparerR2.CharaSim.ItemPropType), kv.Key) ?? "\u0001null");
            ItemSigValue(sb, kv.Value);
        }
        foreach (var kv in item.Specs.OrderBy(kv => (int)kv.Key))
        {
            sb.Append('S');
            ItemSigValue(sb, (int)kv.Key);
            ItemSigField(sb, Enum.GetName(typeof(WzComparerR2.CharaSim.ItemSpecType), kv.Key) ?? "\u0001null");
            ItemSigValue(sb, kv.Value);
        }
        foreach (var kv in item.CoreSpecs.OrderBy(kv => (int)kv.Key))
        {
            sb.Append('C');
            ItemSigValue(sb, (int)kv.Key);
            ItemSigField(sb, Enum.GetName(typeof(WzComparerR2.CharaSim.ItemCoreSpecType), kv.Key) ?? "\u0001null");
            ItemSigField(sb, kv.Value.Text);
            ItemSigValue(sb, ItemNodeValue(kv.Value) ?? -9223372036854775807L);
            ItemSigField(sb, kv.Value.Value == null ? "" : Convert.ToString(kv.Value.Value));
            ItemSigField(sb, Convert.ToString(kv.Value.Nodes["desc"]?.Value));
            ItemSigValue(sb, ItemNodeInt(kv.Value.Nodes["mobID"]) ?? -2147483647);
            int? firstNumeric = null;
            foreach (Wz_Node sub in kv.Value.Nodes)
            {
                if (int.TryParse(sub.Text, out var value)) { firstNumeric = value; break; }
            }
            ItemSigValue(sb, firstNumeric ?? -2147483647);
            foreach (Wz_Node sub in kv.Value.Nodes)
            {
                ItemSigField(sb, sub.Text);
                ItemSigValue(sb, ItemNodeValue(sub) ?? -9223372036854775807L);
            }
        }
        foreach (var t in item.AddTooltips) ItemSigValue(sb, t);
        sb.Append('\u001e');
        foreach (var r in item.Recipes) ItemSigValue(sb, r);
        sb.Append('\u001e');
        if (item.Levels == null)
        {
            sb.Append("null");
        }
        else
        {
            ItemSigValue(sb, item.Levels.Count);
            foreach (var level in item.Levels)
            {
                ItemSigValue(sb, level.Level);
                ItemSigValue(sb, level.Exp);
                ItemSigValue(sb, level.Point);
                ItemSigValue(sb, level.DecPoint);
                foreach (var kv in level.BonusProps.OrderBy(kv => (int)kv.Key))
                {
                    ItemSigValue(sb, (int)kv.Key);
                    ItemSigValue(sb, kv.Value.Min);
                    ItemSigValue(sb, kv.Value.Max);
                }
                sb.Append('\u001e');
                ItemSigField(sb, level.HS);
                ItemSigValue(sb, level.Prob);
                ItemSigValue(sb, level.ProbTotal);
                foreach (var kv in level.Skills.OrderBy(kv => kv.Key))
                {
                    ItemSigValue(sb, kv.Key);
                    ItemSigValue(sb, kv.Value);
                }
                sb.Append('\u001e');
                foreach (var kv in level.EquipmentSkills.OrderBy(kv => kv.Key))
                {
                    ItemSigValue(sb, kv.Key);
                    ItemSigValue(sb, kv.Value);
                }
                sb.Append('\u001e');
            }
        }
        sb.Append('\u001e');
        sb.Append(item.Cash ? '1' : '0');
        sb.Append(item.TimeLimited ? '1' : '0');
        sb.Append(item.ShowCosmetic ? '1' : '0');
        sb.Append(item.IsPet ? '1' : '0');
        sb.Append('\u001e');
        foreach (var sig in new[] { icons.IconSig, icons.IconRawSig, icons.SampleSig })
        {
            ItemSigValue(sb, sig.has);
            ItemSigValue(sb, sig.w);
            ItemSigValue(sb, sig.h);
            ItemSigValue(sb, sig.ox);
            ItemSigValue(sb, sig.oy);
        }
        return sb.ToString();
    }

    // 이미지가 단일 아이템(Pet)인지, 하위 노드가 아이템들인지 판별한다.
    static IEnumerable<Wz_Node> ItemCandidates(System.Text.RegularExpressions.Regex idImage, Wz_Node image)
    {
        if (idImage.IsMatch(image.Text) && image.FindNodeByPath("info") != null)
        {
            return new[] { image };
        }
        return image.Nodes;
    }

    // 한 이미지의 모든 아이템을 전 필드 덤프한다.
    static void ItemModels(string dataRoot, string group, string imageName)
    {
        var path = ItemWzPath(dataRoot, group);
        var relative = Path.GetRelativePath(dataRoot, path).Replace('\\', '/');
        var st = new Wz_Structure();
        st.Load(path);
        var imgNode = st.WzNode.Nodes.FirstOrDefault(n => n.Text == imageName);
        var img = imgNode?.Value as Wz_Image;
        if (img == null) { Console.WriteLine("{\"error\":\"image not found\"}"); return; }
        img.TryExtract();

        var idImage = new System.Text.RegularExpressions.Regex(@"^\d+\.img$");
        var rows = new List<object>();
        foreach (Wz_Node itemNode in ItemCandidates(idImage, img.Node))
        {
            var icons = NeutralizeItemIcons(itemNode);
            WzComparerR2.CharaSim.Item item;
            try
            {
                item = WzComparerR2.CharaSim.Item.CreateFromNode(itemNode, null, null);
            }
            finally
            {
                RestoreItemIcons(icons);
            }
            if (item == null) continue;
            rows.Add(ItemModelRow(item, icons));
        }
        Console.WriteLine(JsonSerializer.Serialize(
            new { path = relative, image = imageName, count = rows.Count, rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }

    // 전체 Item WZ 를 훑어 파일별 아이템 수와 서명 SHA-256 을 낸다.
    static void ItemHash(string dataRoot)
    {
        var rows = new List<object>();
        var idImage = new System.Text.RegularExpressions.Regex(@"^\d+\.img$");
        // `Item_000.wz`(ItemOption/SkillOption 등)는 아이템이 아니므로 제외한다.
        var groups = new[] { "Cash", "Consume", "Etc", "Install", "Pet", "Special" };
        foreach (var wz in groups.SelectMany(g => SplitWzFiles(Path.Combine(dataRoot, "Item", g))))
        {
            var relative = Path.GetRelativePath(dataRoot, wz).Replace('\\', '/');
            var sb = new StringBuilder();
            int count = 0;
            int withLevels = 0, withSpecs = 0, withCoreSpecs = 0, withRecipes = 0,
                withAddTooltips = 0, withGrade = 0, withDamageSkin = 0, withSamplePath = 0,
                withConsumableFrom = 0, cashCount = 0, timeLimitedCount = 0, petCount = 0;
            var coreSamples = new List<string>();
            var levelSamples = new List<string>();
            var recipeSamples = new List<string>();
            var specSamples = new List<string>();
            var gradeSamples = new List<string>();
            var skinSamples = new List<string>();
            var samplePathSamples = new List<string>();
            var fromSamples = new List<string>();
            var addTooltipSamples = new List<string>();
            var timeLimitedSamples = new List<string>();
            foreach (var (_, image) in EnumerateImages(wz))
            {
                foreach (Wz_Node itemNode in ItemCandidates(idImage, image))
                {
                    var icons = NeutralizeItemIcons(itemNode);
                    WzComparerR2.CharaSim.Item item;
                    try
                    {
                        item = WzComparerR2.CharaSim.Item.CreateFromNode(itemNode, null, null);
                    }
                    finally
                    {
                        RestoreItemIcons(icons);
                    }
                    if (item == null) continue;
                    sb.Append(ItemSignature(item, icons)).Append('\u001e');
                    count++;
                    if (item.Levels != null) withLevels++;
                    if (item.Specs.Count > 0) withSpecs++;
                    if (item.CoreSpecs.Count > 0)
                    {
                        withCoreSpecs++;
                        if (coreSamples.Count < 5)
                            coreSamples.Add(image.Text + "/" + item.ItemID.ToString("d8"));
                    }
                    if (item.Recipes.Count > 0) withRecipes++;
                    if (item.AddTooltips.Count > 0) withAddTooltips++;
                    if (item.Grade != 0) withGrade++;
                    if (item.DamageSkinID != null) withDamageSkin++;
                    if (item.SamplePath != null) withSamplePath++;
                    if (item.ConsumableFrom != null) withConsumableFrom++;
                    if (item.Cash) cashCount++;
                    if (item.TimeLimited) timeLimitedCount++;
                    if (item.IsPet) petCount++;

                    var sampleId = image.Text + "/" + item.ItemID.ToString("d8");
                    if (item.Levels != null && levelSamples.Count < 5) levelSamples.Add(sampleId);
                    if (item.Recipes.Count > 0 && recipeSamples.Count < 5) recipeSamples.Add(sampleId);
                    if (item.Specs.Count > 0 && specSamples.Count < 5) specSamples.Add(sampleId);
                    if (item.Grade != 0 && gradeSamples.Count < 5) gradeSamples.Add(sampleId);
                    if (item.DamageSkinID != null && skinSamples.Count < 5) skinSamples.Add(sampleId);
                    if (item.SamplePath != null && samplePathSamples.Count < 5) samplePathSamples.Add(sampleId);
                    if (item.ConsumableFrom != null && fromSamples.Count < 5) fromSamples.Add(sampleId);
                    if (item.AddTooltips.Count > 0 && addTooltipSamples.Count < 5) addTooltipSamples.Add(sampleId);
                    if (item.TimeLimited && timeLimitedSamples.Count < 5) timeLimitedSamples.Add(sampleId);
                }
            }
            using var sha = SHA256.Create();
            var hash = sha.ComputeHash(Encoding.UTF8.GetBytes(sb.ToString()));
            rows.Add(new
            {
                file = relative,
                count,
                sha256 = Convert.ToHexString(hash).ToLowerInvariant(),
                with_levels = withLevels,
                with_specs = withSpecs,
                with_core_specs = withCoreSpecs,
                with_recipes = withRecipes,
                with_add_tooltips = withAddTooltips,
                with_grade = withGrade,
                with_damage_skin = withDamageSkin,
                with_sample_path = withSamplePath,
                with_consumable_from = withConsumableFrom,
                cash = cashCount,
                time_limited = timeLimitedCount,
                pets = petCount,
                core_samples = coreSamples,
                level_samples = levelSamples,
                recipe_samples = recipeSamples,
                spec_samples = specSamples,
                grade_samples = gradeSamples,
                skin_samples = skinSamples,
                sample_path_samples = samplePathSamples,
                consumable_from_samples = fromSamples,
                add_tooltip_samples = addTooltipSamples,
                time_limited_samples = timeLimitedSamples,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(
            new { count = rows.Count, total = rows.Sum(r => (int)r.GetType().GetProperty("count").GetValue(r)), rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }


    static void ModelBoundCases()
    {
        var cases = new (float[] vertices, int count)[]
        {
            (Array.Empty<float>(), 0),
            (new[] { 2f, 3f }, 2),
            (new[] { 2f, 3f, 4f, 5f }, 4),
            (new[] { 10f, 20f, -5f, 40f, 7f, 8f, 3f, 9f }, 8),
            (new[] { 2f, 3f, 4f, 5f, 6f, 7f }, 6),
            (new[] { 0.5f, 0.5f, 1.5f, 1.5f }, 4),
            (new[] { -1.5f, -2.5f, -0.5f, -1.5f }, 4),
            (new[] { 0.5f, 1.5f, 2.5f, 3.5f }, 4),
            (new[] { -3f, -4f, -1f, -2f, 5f, 6f, 9f, 10f }, 8),
        };
        var rows = new List<object>();
        foreach (var (vertices, count) in cases)
        {
            var b = WzComparerR2.Animation.ModelBound.Empty;
            b.Update(vertices, count);
            var r = b.GetBound();
            rows.Add(new
            {
                vertices,
                count,
                is_empty = b.IsEmpty,
                min_x = b.minX,
                min_y = b.minY,
                max_x = b.maxX,
                max_y = b.maxY,
                rect = new { x = r.X, y = r.Y, width = r.Width, height = r.Height },
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows));
    }

    static void Main(string[] args)
    {
        if (args[0] == "modelbound") ModelBoundCases();
        else if (args[0] == "mapui") MapUi();
        else if (args[0] == "mapmath") MapMathRef.MapMathHarness.Run();
        else if (args[0] == "fixture") Fixture(args[1]);
        else if (args[0] == "mapnodes") MapNodes(args[1], args[2]);
        else if (args[0] == "nodepaths") NodePaths(args[1], args[2]);
        else if (args[0] == "gear") GearTooltip(args[1], args[2]);
        else if (args[0] == "db2") Db2(args[1], args[2]);
        else if (args[0] == "icons") Icons(args[1], args[2]);
        else if (args[0] == "items") ItemGrid(args[1], args[2], args[3]);
        else if (args[0] == "maps") MapGrid(args[1], args[2]);
        else if (args[0] == "mobs") MobGrid(args[1], args[2]);
        else if (args[0] == "skills") SkillGrid(args[1], args[2]);
        else if (args[0] == "npcs") NpcGrid(args[1], args[2]);
        else if (args[0] == "reactors") ReactorGrid(args[1]);
        else if (args[0] == "music") MusicGrid(args[1]);
        else if (args[0] == "damageskins") DamageSkinGrid(args[1], args[2]);
        else if (args[0] == "morphs") MorphGrid(args[1], args[2], args[3]);
        else if (args[0] == "tamingmobs") TamingMobGrid(args[1], args[2]);
        else if (args[0] == "characters") CharacterGrid(args[1], args[2]);
        else if (args[0] == "skillsummary") SkillSummary(args[1], int.Parse(args[2]));
        else if (args[0] == "itemtooltip") ItemTooltip(args[1], args[2], args[3], args[4]);
        else if (args[0] == "itemtab") ItemTab(args[1], args[2], args[3]);
        else if (args[0] == "itemtooltips") ItemTooltips(args[1], args[2], args[3]);
        else if (args[0] == "gearpropsigns") GearPropSigns(args[1]);
        else if (args[0] == "gearproppairs") GearPropPairs(args[1]);
        else if (args[0] == "dotline") Dotline(args[1]);
        else if (args[0] == "itemcategory") ItemCategory(args[1]);
        else if (args[0] == "skillreqamount") SkillReqAmount(args[1]);
        else if (args[0] == "cjknumber") CjkNumber(args[1]);
        else if (args[0] == "thousands") Thousands(args[1]);
        else if (args[0] == "mobskill") MobSkill(args[1]);
        else if (args[0] == "smallformatters") SmallFormatters(args[1]);
        else if (args[0] == "diff22jobreq") Diff22JobReq(args[1], args[2], args[3], args[4]);
        else if (args[0] == "geartypenames") GearTypeNames();
        else if (args[0] == "astrajob") AstraJob(args[1]);
        else if (args[0] == "itemtypes") ItemTypes(args[1]);
        else if (args[0] == "potcases") PotentialCases(args[1], args[2]);
        else if (args[0] == "setitems") SetItems(args[1], args[2]);
        else if (args[0] == "gearproptypes") GearPropTypes();
        else if (args[0] == "gearlevels") GearLevels(args.Skip(1).ToArray());
        else if (args[0] == "sealedinfo") SealedInfo(args.Skip(1).ToArray());
        else if (args[0] == "sealedfixture") SealedFixture(args[1]);
        else if (args[0] == "familiarmodels") FamiliarModels(args[1]);
        else if (args[0] == "updaterfixture") UpdaterReference.Run(args);
        else if (args[0] == "additions") Additions(args.Skip(1).ToArray());
        else if (args[0] == "morphmodels") MorphModels(args[1]);
        else if (args[0] == "itemenums") ItemEnums();
        else if (args[0] == "itemmodels") ItemModels(args[1], args[2], args[3]);
        else if (args[0] == "itemhash") ItemHash(args[1]);
        else if (args[0] == "questmodels") QuestMapModelReference.Run(args);
        else if (args[0] == "questtooltipcanon") QuestMapModelReference.Run(args);
        else if (args[0] == "mapmodels") QuestMapModelReference.Run(args);
        else if (args[0] == "mobmodels") CharaModelReference.Run(args);
        else if (args[0] == "npcmodels") CharaModelReference.Run(args);
        else if (args[0] == "skillmodels") CharaModelReference.Run(args);
        else if (args[0] == "recipemodels") CharaModelReference.Run(args);
        else if (args[0] == "skillforce") TooltipTextReference.Run(args);
        else if (args[0] == "familiartooltip") TooltipTextReference.Run(args);
        else if (args[0] == "mobtooltip") TooltipTextReference.Run(args);
        else if (args[0] == "recipetooltip") TooltipTextReference.Run(args);
        else if (args[0] == "mobfixture") CharaModelReference.Run(args);
        else if (args[0] == "npcall") CharaModelReference.Run(args);
        else if (args[0] == "skillfixture") CharaModelReference.Run(args);
        else if (args[0] == "gearfx") GearModelReference.Run(args);
        else if (args[0] == "gearmodels") GearModelReference.Run(args);
        else if (args[0] == "gearhelpers") GearModelReference.Run(args);
        else if (args[0] == "gearupgrade") GearOpsReference.Run(args);
        else if (args[0] == "gearcombine") GearOpsReference.Run(args);
        else if (args[0] == "gearcombinev2") GearOpsReference.Run(args);
        else if (args[0] == "gearclone") GearOpsReference.Run(args);
#if HAS_HARMONY
        else if (args[0] == "settooltip") SetTooltipReference.Run(args);
#endif
        else if (args[0] == "charstatus") CharacterModelReference.Run(args);
        else if (args[0] == "charequip") CharacterModelReference.Run(args);
        else if (args[0] == "character") CharacterModelReference.Run(args);
        else if (args[0] == "openapi") OpenApi(args[1]);
        else if (args[0] == "networkrc4") NetworkRc4(args[1], args[2], args[3]);
        else if (args[0] == "jobnames") JobNames(int.Parse(args[1]));
        else if (args[0] == "corespec") CoreSpecs();
        else if (args[0] == "fifthjobnames") FifthJobNames();
        else if (args[0] == "achievements") AchievementTooltip(args[1]);
        else if (args[0] == "worldarchive") WorldArchive(args[1], args[2]);
        else if (args[0] == "findwz") FindWz(args, 1);
        else if (args[0] == "netpack") NetPack(args[1]);
        else if (args[0] == "netcontracts") NetContracts(args[1]);
        else if (args[0] == "charatooltips") CharaTooltips(args[1], args[2], args[3], args[4]);
        else if (args[0] == "damageskinmodel") DamageSkinModel(args[1], args[2]);
        else if (args[0] == "avatarstructure") AvatarStructure(int.Parse(args[1]));
        else if (args[0] == "avatarunpack") AvatarUnpack(int.Parse(args[1]), args[2]);
        else if (args[0] == "maptooltips") MapTooltips(args[1], args[2]);
        else if (args[0] == "questtooltips") QuestTooltips(args[1]);
        else if (args[0] == "pluginfiles") PluginFiles(args[1]);
        else if (args[0] == "itemextras") ItemExtras(args[1], args[2]);
        else if (args[0] == "itemcashlines") ItemCashLines(args[1], args[2]);
        else if (args[0] == "itemtextextras") ItemTextExtras(args[1], args[2], args[3]);
        else if (args[0] == "itemincline") ItemIncline(args[1], args[2]);
        else if (args[0] == "pluginentries") PluginEntries(args[1]);
        else if (args[0] == "itemrecipereq") ItemRecipeReq(args[1], args[2], args[3]);
        else if (args[0] == "itemexpire") ItemExpire(args[1], args[2]);
        else if (args[0] == "animtimeline") AnimTimeline();
        else if (args[0] == "mappart") MapPart(args[1], int.Parse(args[2]), args[3]);
        else if (args[0] == "mobpart") MobPart(args[1], int.Parse(args[2]), args[3]);
        else if (args[0] == "skilltooltips") SkillTooltips(args[1], args[2]);
        else if (args[0] == "luapath") LuaPath(args[1], args[2], args[3], args[4]);
        else if (args[0] == "pluginactivate") PluginActivate(args[1], args[2]);
        else if (args[0] == "itemcosmetic") ItemCosmeticEulo(args[1], args[2]);
        else if (args[0] == "db2bin") Db2Bin();
        else if (args[0] == "textlayout") TextLayout();
        else if (args[0] == "pixelops") PixelOps(args[1]);
        else if (args[0] == "iconblock") IconBlock(args[1]);
        else if (args[0] == "iconblend") IconBlend(args[1]);
        else if (args[0] == "drawmath") DrawMath();
        else if (args[0] == "luadelegate") LuaDelegate(args[1]);
        else if (args[0] == "itemlayout") ItemLayout(args[1]);
        else if (args[0] == "formatparse") FormatParse(args[1]);
        else if (args[0] == "luasyntax") LuaSyntax(args[1], args[2..]);
        else if (args[0] == "spritegeometry") SpriteGeometry(args[1]);
        else if (args[0] == "spritecompose") SpriteCompose(args[1]);
        else if (args[0] == "pluginribbon") PluginRibbon(args[1], args[2]);
        else if (args[0] == "pluginmodel") PluginModel(args[1]);
        else if (args[0] == "expr") CalcExpr(args[1], args.Length > 2 ? args[2] : "");
        else if (args[0] == "easycompare") EasyCompare(args[1], args[2]);
        else if (args[0] == "diffdata") DiffData();
        else if (args[0] == "diffdata-pixel") DiffDataPixel(args[1]);
        else if (args[0] == "commodities") Commodities(args[1]);
        else if (args[0] == "exclusiveequips") ExclusiveEquips(args[1]);
        else if (args[0] == "cashpackages") CashPackages(args[1], args[2]);
        else if (args[0] == "cashpackagetooltips") CashPackageTooltips(args[1], args[2], args[3]);
        else if (args[0] == "tooltiphelps") TooltipHelps(args[1]);
        else if (args[0] == "formatdesc") TooltipHelpReference.FormatCases();
        else if (args[0] == "mainwindow") MainWindow(args[1], args[2], args[3]);
        else if (args[0] == "framebake") FrameBake(args[1]);
        else if (args[0] == "framedata") FrameDataReference.Run(args);
        else if (args[0] == "desctags") DescTags(args[1], args[2]);
        else if (args[0] == "itemprops") ItemProps(args[1]);
        else if (args[0] == "gearprops") GearProps(args[1]);
        else if (args[0] == "controlsinput") ControlsInput();
        else if (args[0] == "luaclr") LuaClr();
#if HAS_MAPRENDER
        else if (args[0] == "particlesim") ParticleSimHarness.Run(args);
        else if (args[0] == "behavior") BehaviorHarness.Run(args);
        else if (args[0] == "mapmisc") MapMiscRef.MapMiscHarness.Run(args[1], args[2]);
#endif
        else if (args[0] == "summaryprobe")
        {
            var r = new NoSkillResolver();
            foreach (var text in new[] { "#[400011003]x%", "#c강조#됩니다", "#t2초", "#cooltime초" })
                Console.WriteLine(text + " => " + WzComparerR2.CharaSim.SummaryParser.GetSkillSummary(
                    text, 1, r, WzComparerR2.CharaSim.SummaryParams.Default));
        }
        else if (args[0] == "charaloader") CharaLoaderReference.Run(args);
        else if (args[0] == "config") ConfigHarness.Run(args);
        else if (args[0] == "set") SetTooltip(args[1], int.Parse(args[2]));
        else if (args[0] == "potential") PotentialTooltip(args[1], int.Parse(args[2]), int.Parse(args[3]));
        else Real(args[1]);
    }
}
