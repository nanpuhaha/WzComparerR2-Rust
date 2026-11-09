// `Frame.CreateFromNode` / `FrameAnimationData.CreateFromNode` /
// `MultiFrameAnimationData.CreateFromNode` 의 **비-GPU(loadTexture=false)** 경로를
// 실제 WZ 데이터로 실행하는 하네스.
//
// 왜 원본 타입을 직접 쓰지 않는가
// ---------------------------------
// 원본 `Frame` 은 `Texture2D` 프로퍼티를 갖고, `Frame.CreateFromNode` 본문에는
// `png.ToTexture(graphicsDevice)` 호출이 있다. `loadTexture=false` 로 그 분기를
// 타지 않아도 JIT 이 메서드를 컴파일할 때 `WzComparerR2.Common` 의 ToTexture
// 확장(SharpDX.DXGI 의존)을 해석하려 해 macOS에서 `FileNotFoundException:
// SharpDX.DXGI` 로 실패한다. 그래서 이 파일은 원본 세 메서드의 본문을 그대로
// 옮기고 텍스처 생성 호출만 제거한 **참조 구현**이다.
// (원본 `Frame.cs`, `FrameAnimationData.cs`, `MultiFrameAnimationData.cs`)
//
// 출력은 Rust `wz-db::animation` parity 테스트가 그대로 읽는다.

using System.Text.Json;
using WzComparerR2;
using WzComparerR2.WzLib;

static class FrameDataReference
{
    sealed class Root
    {
        public string Prefix;
        public Wz_Node Node;
        public Wz_Structure Structure;
    }

    static readonly List<Root> Roots = new();
    static string DataRoot;

    public static void Run(string[] args)
    {
        // args: framedata <dataRoot> <cases.json>
        DataRoot = args[1];
        using var doc = JsonDocument.Parse(File.ReadAllText(args[2]));

        foreach (var r in doc.RootElement.GetProperty("roots").EnumerateArray())
        {
            string prefix = r.TryGetProperty("prefix", out var p) ? p.GetString() ?? "" : "";
            string rel = r.GetProperty("path").GetString()!;
            string path = Path.IsPathRooted(rel) ? rel : Path.Combine(DataRoot, rel);
            var st = new Wz_Structure();
            Wz_Node node;
            if (Directory.Exists(path))
            {
                node = null;
                st.LoadWzFolder(path, ref node);
            }
            else
            {
                st.Load(path);
                node = st.WzNode;
            }
            Roots.Add(new Root { Prefix = prefix, Node = node, Structure = st });
        }

        var results = new List<object>();
        foreach (var c in doc.RootElement.GetProperty("cases").EnumerateArray())
        {
            string kind = c.GetProperty("kind").GetString()!;
            string image = c.GetProperty("image").GetString()!;
            string relPath = c.TryGetProperty("path", out var pv) ? pv.GetString() ?? "" : "";
            try
            {
                switch (kind)
                {
                    case "frame":
                        results.Add(FrameCase(image, relPath));
                        break;
                    case "frames":
                        results.Add(FramesCase(image, relPath, c));
                        break;
                    case "multi":
                        results.Add(MultiCase(image, relPath));
                        break;
                    case "multilist":
                        results.Add(MultiListCase(image, relPath));
                        break;
                    case "scan":
                        results.AddRange(ScanCase(image, c));
                        break;
                    case "list":
                        results.Add(new { kind = "list", images = ListImages() });
                        break;
                    case "props":
                        results.Add(PropsCase(image, relPath));
                        break;
                    case "animescan":
                        results.AddRange(AnimeScanCase(image, c));
                        break;
                    case "multiscan":
                        results.AddRange(MultiScanCase(image, c));
                        break;
                    default:
                        results.Add(new { kind, image, path = relPath, error = "unknown kind" });
                        break;
                }
            }
            catch (Exception ex)
            {
                results.Add(new { kind, image, path = relPath, error = ex.GetType().Name, message = ex.Message });
            }
        }

        Console.WriteLine(JsonSerializer.Serialize(results));
    }

    static Wz_Node FindNode(string fullPath, Wz_File sourceWzFile = null)
    {
        var parts = fullPath.Replace('\\', '/')
            .Split('/', StringSplitOptions.RemoveEmptyEntries);
        foreach (var root in Roots)
        {
            string[] rest = parts;
            if (root.Prefix.Length > 0)
            {
                var prefixParts = root.Prefix.Split('/', StringSplitOptions.RemoveEmptyEntries);
                if (parts.Length < prefixParts.Length) continue;
                bool match = true;
                for (int i = 0; i < prefixParts.Length; i++)
                {
                    if (parts[i] != prefixParts[i]) { match = false; break; }
                }
                if (!match) continue;
                rest = parts[prefixParts.Length..];
            }
            var found = root.Node.FindNodeByPath(true, rest);
            if (found != null) return found;
        }
        return null;
    }

    static List<string> ListImages()
    {
        var names = new List<string>();
        foreach (var root in Roots)
        {
            var stack = new Stack<Wz_Node>();
            stack.Push(root.Node);
            while (stack.Count > 0)
            {
                var n = stack.Pop();
                if (n.Value is Wz_Image img) names.Add(img.Name);
                foreach (var ch in n.Nodes) stack.Push(ch);
            }
        }
        names.Sort(StringComparer.Ordinal);
        return names;
    }

    static Wz_Node FindImage(string imageName)
    {
        // 1) "Character/_Canvas/00002000.img" 처럼 prefix 가 붙은 경우 해당 root 만 본다.
        foreach (var root in Roots)
        {
            if (root.Prefix.Length == 0) continue;
            string needle = root.Prefix + "/";
            if (!imageName.StartsWith(needle, StringComparison.Ordinal)) continue;
            var found = FindImageIn(root.Node, imageName.Substring(needle.Length));
            if (found != null) return found;
        }
        // 2) 이름만 준 경우 로드 순서대로 첫 매치.
        foreach (var root in Roots)
        {
            var found = FindImageIn(root.Node, imageName);
            if (found != null) return found;
        }
        return null;
    }

    static Wz_Node FindImageIn(Wz_Node root, string imageName)
    {
        var stack = new Stack<Wz_Node>();
        stack.Push(root);
        while (stack.Count > 0)
        {
            var n = stack.Pop();
            if (n.Value is Wz_Image img && (img.Name == imageName || n.Text == imageName))
            {
                if (img.TryExtract()) return img.Node;
            }
            foreach (var ch in n.Nodes) stack.Push(ch);
        }
        return null;
    }

    static Wz_Node FindRelative(Wz_Node imageRoot, string relPath)
    {
        if (relPath.Length == 0) return imageRoot;
        return imageRoot.FindNodeByPath(true, relPath.Replace('\\', '/')
            .Split('/', StringSplitOptions.RemoveEmptyEntries));
    }

    static object PropsCase(string image, string relPath)
    {
        var imageRoot = FindImage(image);
        var node = imageRoot == null ? null : FindRelative(imageRoot, relPath);
        var props = new List<object>();
        if (node != null)
        {
            foreach (var ch in node.Nodes)
            {
                object value = ch.Value switch
                {
                    Wz_Vector v => new[] { v.X, v.Y },
                    Wz_Png => "<png>",
                    Wz_Uol u => "uol:" + u.Uol,
                    null => null,
                    _ => ch.Value.ToString(),
                };
                props.Add(new { name = ch.Text, type = ch.Value?.GetType().Name, value });
            }
        }
        return new
        {
            kind = "props",
            image,
            path = relPath,
            found = node != null,
            value_type = node?.Value?.GetType().Name,
            props,
        };
    }

    static object FrameCase(string image, string relPath)
    {
        var imageRoot = FindImage(image);
        var node = imageRoot == null ? null : FindRelative(imageRoot, relPath);
        var frame = node == null ? null : FrameRef.CreateFromNode(node, FindNode);
        return new
        {
            kind = "frame",
            image,
            path = relPath,
            found = node != null,
            frame = FrameJson(frame),
        };
    }

    static object FramesCase(string image, string relPath, JsonElement c)
    {
        var imageRoot = FindImage(image);
        var node = imageRoot == null ? null : FindRelative(imageRoot, relPath);
        bool scanAll = c.TryGetProperty("scan_all", out var sa) && sa.GetBoolean();
        var anime = node == null ? null : FrameAnimationDataRef.CreateFromNode(node, findNode: FindNode, scanAll);
        var delays = anime?.Frames.Select(f => f.Delay).ToArray();
        return new
        {
            kind = "frames",
            image,
            path = relPath,
            found = node != null,
            scan_all = scanAll,
            count = anime?.Frames.Count ?? 0,
            bound = anime == null ? null : LogicalBound(anime.Frames),
            frames = anime?.Frames.Select(FrameJson).ToArray(),
            timeline = anime == null ? null : Timeline(delays),
            length = anime == null ? (int?)null : Timeline(delays).Last(),
            key_frames = anime?.Frames.Select(f => new { length = f.Delay, animated = f.A0 != f.A1 }).ToArray(),
        };
    }

    static object MultiCase(string image, string relPath)
    {
        var imageRoot = FindImage(image);
        var node = imageRoot == null ? null : FindRelative(imageRoot, relPath);
        var anime = node == null ? null : MultiFrameAnimationDataRef.CreateFromNode(node, FindNode);
        var animations = new List<object>();
        if (anime != null)
        {
            foreach (var key in anime.Keys)
            {
                var frames = anime[key];
                var delays = frames.Select(f => f.Delay).ToArray();
                animations.Add(new
                {
                    name = key,
                    bound = LogicalBound(frames),
                    frames = frames.Select(FrameJson).ToArray(),
                    timeline = Timeline(delays),
                    length = Timeline(delays).Last(),
                });
            }
        }
        return new
        {
            kind = "multi",
            image,
            path = relPath,
            found = node != null,
            count = anime?.Count ?? 0,
            animations,
        };
    }

    static object MultiListCase(string image, string relPath)
    {
        var imageRoot = FindImage(image);
        var node = imageRoot == null ? null : FindRelative(imageRoot, relPath);
        var names = node == null ? null : MultiFrameAnimationDataRef.CreateListFromNode(node, FindNode);
        return new
        {
            kind = "multilist",
            image,
            path = relPath,
            found = node != null,
            names,
        };
    }

    // 이미지 전체를 훑어 Canvas/UOL 노드마다 Frame.CreateFromNode 를 호출한다.
    // 실제 데이터의 수백 프레임을 한 번에 비교하기 위한 모드.
    static IEnumerable<object> ScanCase(string image, JsonElement c)
    {
        var imageRoot = FindImage(image);
        int max = c.TryGetProperty("max", out var mv) ? mv.GetInt32() : int.MaxValue;
        var results = new List<object>();
        if (imageRoot == null)
        {
            results.Add(new { kind = "scan", image, path = "", found = false, frame = (object)null });
            return results;
        }

        var stack = new Stack<(Wz_Node node, string path)>();
        stack.Push((imageRoot, ""));
        while (stack.Count > 0 && results.Count < max)
        {
            var (node, path) = stack.Pop();
            // UOL wrapper 와 Canvas 만 시도한다. Property 노드는 Frame 이 null 이다.
            if (node.Value is Wz_Png || node.Value is Wz_Uol)
            {
                var frame = FrameRef.CreateFromNode(node, FindNode);
                if (frame != null)
                {
                    results.Add(new
                    {
                        kind = "frame",
                        image,
                        path,
                        found = true,
                        frame = FrameJson(frame),
                    });
                }
            }
            // C# Nodes 순서는 뒤에서부터 스택에 넣어야 원래 순서로 방문한다.
            for (int i = node.Nodes.Count - 1; i >= 0; i--)
            {
                var ch = node.Nodes[i];
                stack.Push((ch, path.Length == 0 ? ch.Text : path + "/" + ch.Text));
            }
        }
        return results;
    }

    // 이미지 전체에서 `0` 자식이 Canvas 인 노드를 찾아 FrameAnimationData 를 만든다.
    // (mob `stand`, `move`, effect 스프라이트 시퀀스 등)
    static IEnumerable<object> AnimeScanCase(string image, JsonElement c)
    {
        var imageRoot = FindImage(image);
        int max = c.TryGetProperty("max", out var mv) ? mv.GetInt32() : int.MaxValue;
        var results = new List<object>();
        if (imageRoot == null) return results;

        var stack = new Stack<(Wz_Node node, string path)>();
        stack.Push((imageRoot, ""));
        while (stack.Count > 0 && results.Count < max)
        {
            var (node, path) = stack.Pop();
            var zeroth = node.FindNodeByPath("0");
            if (zeroth != null && !(node.Value is Wz_Png))
            {
                var anime = FrameAnimationDataRef.CreateFromNode(node, findNode: FindNode, false);
                if (anime != null)
                {
                    var delays = anime.Frames.Select(f => f.Delay).ToArray();
                    results.Add(new
                    {
                        kind = "frames",
                        image,
                        path,
                        found = true,
                        scan_all = false,
                        count = anime.Frames.Count,
                        bound = LogicalBound(anime.Frames),
                        frames = anime.Frames.Select(FrameJson).ToArray(),
                        timeline = Timeline(delays),
                        length = Timeline(delays).Last(),
                        key_frames = anime.Frames.Select(f => new { length = f.Delay, animated = f.A0 != f.A1 }).ToArray(),
                    });
                }
            }
            for (int i = node.Nodes.Count - 1; i >= 0; i--)
            {
                var ch = node.Nodes[i];
                stack.Push((ch, path.Length == 0 ? ch.Text : path + "/" + ch.Text));
            }
        }
        return results;
    }

    // MultiFrameAnimationData 후보를 실제 데이터에서 찾는다.
    static IEnumerable<object> MultiScanCase(string image, JsonElement c)
    {
        var imageRoot = FindImage(image);
        int max = c.TryGetProperty("max", out var mv) ? mv.GetInt32() : int.MaxValue;
        var results = new List<object>();
        if (imageRoot == null) return results;

        var stack = new Stack<(Wz_Node node, string path)>();
        stack.Push((imageRoot, ""));
        while (stack.Count > 0 && results.Count < max)
        {
            var (node, path) = stack.Pop();
            if (node.FindNodeByPath("0") != null && !(node.Value is Wz_Png))
            {
                var anime = MultiFrameAnimationDataRef.CreateFromNode(node, FindNode);
                if (anime != null)
                {
                    var animations = new List<object>();
                    foreach (var key in anime.Keys)
                    {
                        var frames = anime[key];
                        var delays = frames.Select(f => f.Delay).ToArray();
                        animations.Add(new
                        {
                            name = key,
                            bound = LogicalBound(frames),
                            frames = frames.Select(FrameJson).ToArray(),
                            timeline = Timeline(delays),
                            length = Timeline(delays).Last(),
                        });
                    }
                    results.Add(new
                    {
                        kind = "multi",
                        image,
                        path,
                        found = true,
                        count = anime.Count,
                        animations,
                    });
                }
            }
            for (int i = node.Nodes.Count - 1; i >= 0; i--)
            {
                var ch = node.Nodes[i];
                stack.Push((ch, path.Length == 0 ? ch.Text : path + "/" + ch.Text));
            }
        }
        return results;
    }

    // 원본 `FrameAnimator.CreateTimeline` 그대로.
    static int[] Timeline(IEnumerable<int> delays)
    {
        var timeline = new List<int> { 0 };
        foreach (var ms in delays) timeline.Add(timeline[^1] + ms);
        return timeline.ToArray();
    }

    static object FrameJson(FrameRef f)
    {
        if (f == null) return null;
        return new
        {
            png = f.Png == null ? null : new
            {
                width = f.Png.Width,
                height = f.Png.Height,
                format = (int)f.Png.Format,
                scale = f.Png.Scale,
                pages = f.Png.Pages,
                unknown1 = f.Png.Unknown1,
                data_len = f.Png.DataLength,
            },
            page = f.Page,
            origin = new[] { f.OriginX, f.OriginY },
            z = f.Z,
            delay = f.Delay,
            a0 = f.A0,
            a1 = f.A1,
            blend = f.Blend,
            lt = new[] { f.LTX, f.LTY },
            rb = new[] { f.RBX, f.RBY },
            // `loadTexture=false` 면 원본 `Frame.Rectangle` 은 Empty 다.
            // GPU 경로(Texture 존재)가 만드는 논리 사각형을 대신 기록한다.
            rect = LogicalRect(f),
        };
    }

    static int[] LogicalRect(FrameRef f)
    {
        if (f?.Png == null) return new[] { 0, 0, 0, 0 };
        return new[] { -f.OriginX, -f.OriginY, f.Png.Width, f.Png.Height };
    }

    static int[] LogicalBound(IEnumerable<FrameRef> frames)
    {
        int[] bound = null;
        foreach (var f in frames)
        {
            var r = LogicalRect(f);
            if (bound == null)
            {
                bound = r;
                continue;
            }
            int x = Math.Min(bound[0], r[0]);
            int y = Math.Min(bound[1], r[1]);
            int right = Math.Max(bound[0] + bound[2], r[0] + r[2]);
            int bottom = Math.Max(bound[1] + bound[3], r[1] + r[3]);
            bound = new[] { x, y, right - x, bottom - y };
        }
        return bound ?? new[] { 0, 0, 0, 0 };
    }
}

// 원본 `Frame` 의 비-GPU 부분. 텍스처 필드/생성 호출만 제거했다.
sealed class FrameRef
{
    public Wz_Png Png;
    public int Page;
    public int OriginX, OriginY;
    public int Z;
    public int Delay;
    public int A0 = 255;
    public int A1 = 255;
    public bool Blend;
    public int LTX, LTY;
    public int RBX, RBY;

    public static FrameRef CreateFromNode(Wz_Node frameNode, GlobalFindNodeFunction findNode)
    {
        if (frameNode == null || frameNode.Value == null) return null;

        int guard = 0;
        while (frameNode.Value is Wz_Uol uol)
        {
            if (guard++ > 256) return null;
            Wz_Node uolNode = uol.HandleUol(frameNode);
            if (uolNode != null) frameNode = uolNode;
            else break;
        }

        if (!(frameNode.Value is Wz_Png)) return null;

        var linkNode = GetLinkedSourceNode(frameNode, findNode);
        var png = linkNode?.GetValue<Wz_Png>(null) ?? (Wz_Png)frameNode.Value;
        var frame = new FrameRef { Png = png };

        foreach (Wz_Node propNode in frameNode.Nodes)
        {
            switch (propNode.Text)
            {
                case "origin":
                    if (propNode.Value is Wz_Vector ov) { frame.OriginX = ov.X; frame.OriginY = ov.Y; }
                    break;
                case "lt":
                    if (propNode.Value is Wz_Vector lv) { frame.LTX = lv.X; frame.LTY = lv.Y; }
                    break;
                case "rb":
                    if (propNode.Value is Wz_Vector rv) { frame.RBX = rv.X; frame.RBY = rv.Y; }
                    break;
                case "delay":
                    frame.Delay = Math.Abs(propNode.GetValue<int>());
                    break;
                case "z":
                    frame.Z = propNode.GetValue<int>();
                    break;
                case "a0":
                    frame.A0 = propNode.GetValue<int>();
                    break;
                case "a1":
                    frame.A1 = propNode.GetValue<int>();
                    break;
            }
        }

        if (frame.Delay == 0) frame.Delay = 120;
        return frame;
    }

    // 원본 `Wz_NodeExtension2.GetLinkedSourceNode`.
    static Wz_Node GetLinkedSourceNode(Wz_Node node, GlobalFindNodeFunction findNode)
    {
        string path;
        if (!string.IsNullOrEmpty(path = node.Nodes["source"].GetValueEx<string>(null)))
            return findNode?.Invoke(path, null);
        if (!string.IsNullOrEmpty(path = node.Nodes["_inlink"].GetValueEx<string>(null)))
        {
            var img = node.GetNodeWzImage();
            return img?.Node.FindNodeByPath(true, path.Split('/'));
        }
        if (!string.IsNullOrEmpty(path = node.Nodes["_outlink"].GetValueEx<string>(null)))
            return findNode?.Invoke(path, null);
        return node;
    }
}

// 원본 `FrameAnimationData` 의 CreateFromNode/CreateFromPngNode/GetBound.
sealed class FrameAnimationDataRef
{
    public List<FrameRef> Frames = new();

    public static FrameAnimationDataRef CreateFromNode(
        Wz_Node node, GlobalFindNodeFunction findNode, bool scanAll)
    {
        if (node == null) return null;
        var anime = new FrameAnimationDataRef();
        if (scanAll)
        {
            foreach (Wz_Node frameNode in node.Nodes)
            {
                var frame = FrameRef.CreateFromNode(frameNode, findNode);
                if (frame != null) anime.Frames.Add(frame);
            }
        }
        else
        {
            for (int i = 0; ; i++)
            {
                var frameNode = node.FindNodeByPath(i.ToString());
                if (frameNode == null || frameNode.Value == null) break;
                var frame = FrameRef.CreateFromNode(frameNode, findNode);
                if (frame == null) break;
                anime.Frames.Add(frame);
            }
        }
        return anime.Frames.Count > 0 ? anime : null;
    }
}

// 원본 `MultiFrameAnimationData.CreateFromNode` / `CreateListFromNode` 본문을
// 그대로 옮기고 `loadTexture` 대신 텍스처 생성을 하지 않는 FrameRef 를 쓴다.
sealed class MultiFrameAnimationDataRef : Dictionary<string, List<FrameRef>>
{
    public static MultiFrameAnimationDataRef CreateFromNode(
        Wz_Node node, GlobalFindNodeFunction findNode)
    {
        if (node == null) return null;
        var anime = new MultiFrameAnimationDataRef();
        for (int i = 0; ; i++)
        {
            Wz_Node frameNode = node.FindNodeByPath(i.ToString());
            if (frameNode == null) break;

            int guard = 0;
            while (frameNode.Value is Wz_Uol uol)
            {
                if (guard++ > 256) return null;
                Wz_Node uolNode = uol.HandleUol(frameNode);
                if (uolNode == null) return null;
                frameNode = uolNode;
            }

            int delay = Math.Abs(frameNode.Nodes["delay"].GetValueEx<int>(120));
            int count = 0;
            foreach (Wz_Node aniNode in frameNode.Nodes)
            {
                FrameRef frame = FrameRef.CreateFromNode(aniNode, findNode);
                if (frame == null) continue;
                frame.Delay = delay;
                if (!anime.ContainsKey(aniNode.Text))
                {
                    if (i != 0) return null;
                    anime[aniNode.Text] = new List<FrameRef>();
                }
                anime[aniNode.Text].Add(frame);
                count++;
            }
            if (anime.Count != count) return null;
        }
        return anime.Count > 0 ? anime : null;
    }

    public static List<string> CreateListFromNode(Wz_Node node, GlobalFindNodeFunction findNode)
    {
        if (node == null) return null;
        var anime = new List<string>();
        for (int i = 0; ; i++)
        {
            Wz_Node frameNode = node.FindNodeByPath(i.ToString());
            if (frameNode == null) break;

            int guard = 0;
            while (frameNode.Value is Wz_Uol uol)
            {
                if (guard++ > 256) return null;
                Wz_Node uolNode = uol.HandleUol(frameNode);
                if (uolNode == null) return null;
                frameNode = uolNode;
            }

            foreach (Wz_Node aniNode in frameNode.Nodes)
            {
                if (!anime.Contains(aniNode.Text) && aniNode.Value is Wz_Png)
                {
                    if (i != 0) return null;
                    anime.Add(aniNode.Text);
                }
            }
        }
        return anime;
    }
}
