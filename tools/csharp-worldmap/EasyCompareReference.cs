// EasyComparer HTML 생성 참조 구현 (C# 하네스).
//
// 원본 `EasyComparer` 를 직접 호출하지 않는 이유:
//  - `WzFileComparer.Compare` 는 `StrCmpLogicalW`(shlwapi.dll) P/Invoke 를 쓰므로
//    macOS 에서 DllNotFoundException 이 난다.
//  - `Wz_File` 은 실제 파일 스트림 없이는 만들 수 없다.
//  - `OutputNodeValue` 는 DevComponents `MessageBoxEx` 를 참조한다.
//
// 그래서 `EasyComparer.OutputFile` / `CompareImg` / `OutputImg` /
// `OutputNodeValue` / `CreateStyleSheet` / index 헤더 본문을 **원문 그대로**
// 옮기고, `Wz_File`/`Wz_Image` 자리만 동등한 메타 타입(`RF`, `RI`)으로 바꿨다.
// 정렬만 `StringComparer.Ordinal` 을 쓴다. 픽스처 이름은 0으로 채운 숫자라
// `StrCmpLogicalW` 와 순서가 같다.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace EasyCompareReference;

sealed class FM
{
    public string FileName;
    public long FileSize;
    public int Version;
}

sealed class RF
{
    public string Type;
    public string FileName;
    public long FileSize;
    public int Version;
    public List<FM> Merged = new();
    public List<RF> SubFiles = new();
    public RN Node;

    public int GetMergedVersion()
    {
        if (Version != 0) return Version;
        foreach (var m in Merged)
            if (m.Version != 0) return m.Version;
        return 0;
    }

    public IEnumerable<string> GetFileInfo(Func<FM, string> extractor)
    {
        var result = new List<string> { extractor(new FM { FileName = FileName, FileSize = FileSize, Version = GetMergedVersion() }) }
            .Concat(Merged.Select(extractor));
        if (Type != "Base")
            result = result.Concat(SubFiles.SelectMany(s => s.GetFileInfo(extractor)));
        return result;
    }
}

sealed class RN
{
    public string Name;
    public object Value;
    public RN Link;
    public RN ImageRoot;
    public List<RN> Children = new();
}

sealed class RI
{
    public long Size;
    public int Checksum;
    public RN Root;
}

sealed class RDiff
{
    // 0 changed, 1 append, 2 remove
    public int Type;
    public string NewPath = "";
    public string NewPathToFile = "";
    public string OldPath = "";
    public string OldPathToFile = "";
    public string MenuPath = "";
    public object NewValue;
    public object OldValue;
    public RN NewNode;
    public RN OldNode;
    public RN NewImage;
    public RN OldImage;
}

sealed class Opt
{
    public bool OutputPng;
    public bool OutputAddedImg;
    public bool OutputRemovedImg;
    public bool HashPngFileName;
    public string PngComparison = "SizeAndDataLength";
    public bool ResolvePngLink = true;
    public HashSet<string> SelectedOff = new();
    public List<Color> Colors = DefaultColors();
    public bool Windows;

    public static List<Color> DefaultColors() => new()
    {
        Color.FromArgb(0xFFFFFF), Color.FromArgb(0x000000), Color.FromArgb(0xFFF4C4),
        Color.FromArgb(0xEBF2F8), Color.FromArgb(0xFFFFFF), Color.FromArgb(0x000000),
        Color.FromArgb(0x000000), Color.FromArgb(0x000000), Color.FromArgb(0x0000FF),
    };
}

static class Reference
{
    static readonly WzComparerR2.Comparer.WzFileComparer Comparer = new();

    public static RN BuildNode(JsonElement e)
    {
        var n = new RN { Name = e.GetProperty("name").GetString() };
        if (e.TryGetProperty("value", out var v))
        {
            n.Value = ParseValue(v);
            if (n.Value is RI ri) n.ImageRoot = ri.Root;
        }
        if (e.TryGetProperty("link", out var l)) n.Link = new RN { Name = "__link", Value = ParseValue(l) };
        if (e.TryGetProperty("imageRoot", out var ir)) n.ImageRoot = BuildNode(ir);
        if (e.TryGetProperty("children", out var cs))
            foreach (var c in cs.EnumerateArray()) n.Children.Add(BuildNode(c));
        return n;
    }

    static object ParseValue(JsonElement v)
    {
        var kind = v.GetProperty("kind").GetString();
        switch (kind)
        {
            case "str": return v.GetProperty("value").GetString();
            case "int": return v.GetProperty("value").GetInt32();
            case "short": return (short)v.GetProperty("value").GetInt32();
            case "long": return v.GetProperty("value").GetInt64();
            case "uint": return v.GetProperty("value").GetUInt32();
            case "float": return (float)v.GetProperty("value").GetDouble();
            case "double": return v.GetProperty("value").GetDouble();
            case "bool": return v.GetProperty("value").GetBoolean();
            case "null": return null;
            case "png": return new WzComparerR2.WzLib.Wz_Png(
                v.GetProperty("width").GetInt32(),
                v.GetProperty("height").GetInt32(),
                v.GetProperty("len").GetInt32(),
                (WzComparerR2.WzLib.Wz_TextureFormat)v.GetProperty("format").GetInt32(),
                (byte)v.GetProperty("scale").GetInt32(),
                1, 0, 0, null);
            case "uol": return new WzComparerR2.WzLib.Wz_Uol(v.GetProperty("value").GetString());
            case "vector": return new WzComparerR2.WzLib.Wz_Vector(
                v.GetProperty("x").GetInt32(), v.GetProperty("y").GetInt32());
            case "sound": return new WzComparerR2.WzLib.Wz_Sound(
                0, v.GetProperty("len").GetInt32(), v.GetProperty("ms").GetInt32(), null, null);
            case "convex": return new WzComparerR2.WzLib.Wz_Convex(
                v.GetProperty("points").EnumerateArray()
                    .Select(p => new WzComparerR2.WzLib.Wz_Vector(p[0].GetInt32(), p[1].GetInt32()))
                    .ToArray());
            case "rawdata": return new WzComparerR2.WzLib.Wz_RawData(0, v.GetProperty("len").GetInt32(), null);
            case "video": return new WzComparerR2.WzLib.Wz_Video(0, v.GetProperty("len").GetInt32(), null);
            case "image": return new RI
            {
                Size = v.GetProperty("size").GetInt64(),
                Checksum = v.GetProperty("checksum").GetInt32(),
                Root = v.TryGetProperty("root", out var r) ? BuildNode(r) : null,
            };
            default: throw new Exception("unknown value kind " + kind);
        }
    }

    public static RF BuildFile(JsonElement e)
    {
        var f = new RF
        {
            Type = e.GetProperty("type").GetString(),
            FileName = e.GetProperty("file_name").GetString(),
            FileSize = e.GetProperty("file_size").GetInt64(),
            Version = e.GetProperty("version").GetInt32(),
            Node = BuildNode(e.GetProperty("root")),
        };
        if (e.TryGetProperty("merged", out var m))
            foreach (var x in m.EnumerateArray())
                f.Merged.Add(new FM
                {
                    FileName = x.GetProperty("file_name").GetString(),
                    FileSize = x.GetProperty("file_size").GetInt64(),
                    Version = x.GetProperty("version").GetInt32(),
                });
        if (e.TryGetProperty("sub_files", out var s))
            foreach (var x in s.EnumerateArray()) f.SubFiles.Add(BuildFile(x));
        return f;
    }

    static bool DataEqual(object a, object b)
    {
        if (a is RI || b is RI)
        {
            if (a is RI x && b is RI y) return x.Size == y.Size && x.Checksum == y.Checksum;
            return false;
        }
        return Comparer.CompareData(a, b);
    }

    static List<RN> Sorted(IEnumerable<RN> nodes)
    {
        var list = nodes.ToList();
        list.Sort((x, y) => string.CompareOrdinal(x.Name, y.Name));
        return list;
    }

    static List<RDiff> CompareRoot(RN newRoot, RN oldRoot)
    {
        var outList = new List<RDiff>();
        CompareChildren(newRoot, oldRoot, newRoot.Name, oldRoot.Name, outList);
        return outList;
    }

    static void CompareChildren(RN n, RN o, string np, string op, List<RDiff> outList)
    {
        var names = new List<string>();
        foreach (var c in n.Children) if (!names.Contains(c.Name)) names.Add(c.Name);
        foreach (var c in o.Children) if (!names.Contains(c.Name)) names.Add(c.Name);
        names.Sort(string.CompareOrdinal);

        foreach (var name in names)
        {
            var cn = n.Children.FirstOrDefault(c => c.Name == name);
            var co = o.Children.FirstOrDefault(c => c.Name == name);
            if (cn != null && co == null)
            {
                Collect(cn, np + "\\" + name, np + "\\" + name, 1, outList);
            }
            else if (cn == null && co != null)
            {
                Collect(co, op + "\\" + name, op + "\\" + name, 2, outList);
            }
            else if (cn != null && co != null)
            {
                if (!DataEqual(cn.Value, co.Value))
                {
                    outList.Add(new RDiff
                    {
                        Type = 0,
                        NewPath = np + "\\" + name,
                        NewPathToFile = np + "\\" + name,
                        OldPath = op + "\\" + name,
                        OldPathToFile = op + "\\" + name,
                        MenuPath = np + "\\" + name,
                        NewValue = cn.Value,
                        OldValue = co.Value,
                        NewNode = cn,
                        OldNode = co,
                        NewImage = cn.ImageRoot,
                        OldImage = co.ImageRoot,
                    });
                }
                CompareChildren(cn, co, np + "\\" + name, op + "\\" + name, outList);
            }
        }
    }

    static void Collect(RN node, string path, string pathToFile, int type, List<RDiff> outList)
    {
        var d = new RDiff { Type = type, MenuPath = path };
        if (type == 1)
        {
            d.NewPath = path; d.NewPathToFile = pathToFile; d.NewValue = node.Value; d.NewNode = node; d.NewImage = node.ImageRoot;
        }
        else
        {
            d.OldPath = path; d.OldPathToFile = pathToFile; d.OldValue = node.Value; d.OldNode = node; d.OldImage = node.ImageRoot;
        }
        outList.Add(d);
        foreach (var child in Sorted(node.Children))
            Collect(child, path + "\\" + child.Name, pathToFile + "\\" + child.Name, type, outList);
    }

    // ===== EasyComparer.RebuildWzStructure =====
    public static List<(string Type, RN Root)> Groups(List<RF> files)
    {
        var result = new List<(string, RN)>();
        foreach (var grp in files.GroupBy(f => f.Type))
        {
            var root = new RN { Name = grp.Key };
            bool first = true;
            foreach (var file in grp)
            {
                if (first)
                {
                    first = false;
                    root.Value = file.Node.Value;
                    foreach (var c in file.Node.Children) root.Children.Add(c);
                }
                else
                {
                    Combine(root, file.Node);
                }
            }
            result.Add((grp.Key, root));
        }
        return result;
    }

    static RN CloneNode(RN node)
    {
        return new RN
        {
            Name = node.Name,
            Value = node.Value,
            Link = node.Link,
            ImageRoot = node.ImageRoot,
            Children = node.Children.Select(CloneNode).ToList(),
        };
    }

    static void Combine(RN target, RN source)
    {
        bool needCheck = target.Children.Count > 0;
        foreach (var fromChild in source.Children)
        {
            RN toChild = needCheck ? target.Children.FirstOrDefault(c => c.Name == fromChild.Name) : null;
            if (toChild == null)
            {
                target.Children.Add(CloneNode(fromChild));
            }
            else if (fromChild.Value == null && toChild.Children.Count == 0 && toChild.Value == null)
            {
                Combine(toChild, fromChild);
            }
            else if (fromChild.Children.Count <= 0)
            {
                Combine(toChild, fromChild);
            }
            else
            {
                throw new Exception("WZ 병합 실패: " + fromChild.Name);
            }
        }
    }

    public static void RunCase(JsonElement c, string outRoot, List<object> manifest)
    {
        var name = c.GetProperty("name").GetString();
        var mode = c.GetProperty("mode").GetString();
        var now = c.GetProperty("now").GetString();
        var caseDir = Path.Combine(outRoot, name);
        if (Directory.Exists(caseDir)) Directory.Delete(caseDir, true);
        Directory.CreateDirectory(caseDir);

        var opts = new Opt();
        if (c.TryGetProperty("options", out var oe))
        {
            if (oe.TryGetProperty("output_png", out var v)) opts.OutputPng = v.GetBoolean();
            if (oe.TryGetProperty("output_added_img", out v)) opts.OutputAddedImg = v.GetBoolean();
            if (oe.TryGetProperty("output_removed_img", out v)) opts.OutputRemovedImg = v.GetBoolean();
            if (oe.TryGetProperty("hash_png_file_name", out v)) opts.HashPngFileName = v.GetBoolean();
            if (oe.TryGetProperty("png_comparison", out v)) opts.PngComparison = v.GetString();
            if (oe.TryGetProperty("resolve_png_link", out v)) opts.ResolvePngLink = v.GetBoolean();
            if (oe.TryGetProperty("os_windows", out v)) opts.Windows = v.GetBoolean();
            if (oe.TryGetProperty("selected_nodes_off", out v))
                foreach (var s in v.EnumerateArray()) opts.SelectedOff.Add(s.GetString());
            if (oe.TryGetProperty("colors", out v))
            {
                opts.Colors = v.EnumerateArray().Select(x => ParseColor(x.GetString())).ToList();
            }
        }
        Comparer.PngComparison = opts.PngComparison switch
        {
            "SizeOnly" => WzComparerR2.Comparer.WzPngComparison.SizeOnly,
            _ => WzComparerR2.Comparer.WzPngComparison.SizeAndDataLength,
        };
        Comparer.ResolvePngLink = opts.ResolvePngLink;

        var newFiles = c.GetProperty("new").GetProperty("files").EnumerateArray().Select(BuildFile).ToList();
        var oldFiles = c.GetProperty("old").GetProperty("files").EnumerateArray().Select(BuildFile).ToList();

        CreateStyleSheet(caseDir, opts);

        var rows = new StringBuilder();
        var pages = new List<object>();

        if (mode == "structures")
        {
            var newGroups = Groups(newFiles);
            var oldGroups = Groups(oldFiles).ToDictionary(x => x.Item1, x => x.Item2);
            foreach (var (type, rootNew) in newGroups)
            {
                if (opts.SelectedOff.Contains(type)) continue;
                if (!oldGroups.TryGetValue(type, out var rootOld)) continue;
                var diffs = CompareRoot(rootNew, rootOld);
                var fNew = newFiles.Where(f => f.Type == type).ToList();
                var fOld = oldFiles.Where(f => f.Type == type).ToList();
                var page = OutputFile(fNew, fOld, type, diffs, caseDir, rows, opts, now);
                pages.Add(page);
            }
        }
        else
        {
            var diffs = CompareRoot(newFiles[0].Node, oldFiles[0].Node);
            var page = OutputFile(new[] { newFiles[0] }.ToList(), new[] { oldFiles[0] }.ToList(),
                newFiles[0].Type, diffs, caseDir, rows, opts, now);
            pages.Add(page);
        }

        int newVer = c.TryGetProperty("new_version", out var nv) ? nv.GetInt32() : newFiles[0].GetMergedVersion();
        int oldVer = c.TryGetProperty("old_version", out var ov) ? ov.GetInt32() : oldFiles[0].GetMergedVersion();
        var index = IndexDocument(newVer, oldVer, rows.ToString(), opts);
        using (var fs = new FileStream(Path.Combine(caseDir, "index.html"), FileMode.Create, FileAccess.Write))
        using (var sw = new StreamWriter(fs, Encoding.UTF8))
            sw.Write(index);

        var files = Directory.GetFiles(caseDir, "*", SearchOption.AllDirectories)
            .OrderBy(x => x, StringComparer.Ordinal)
            .Select(p => new
            {
                path = Path.GetRelativePath(caseDir, p).Replace('\\', '/'),
                bytes = new FileInfo(p).Length,
                sha256 = Sha(File.ReadAllBytes(p)),
            }).ToList();
        manifest.Add(new { name, files, pages });
    }

    static Color ParseColor(string s)
    {
        s = s.TrimStart('#');
        return Color.FromArgb(
            Convert.ToInt32(s.Substring(0, 2), 16),
            Convert.ToInt32(s.Substring(2, 2), 16),
            Convert.ToInt32(s.Substring(4, 2), 16));
    }

    static string Sha(byte[] b) => Convert.ToHexString(SHA256.HashData(b)).ToLowerInvariant();

    // ===== EasyComparer.EasyCompareWzFiles 의 index.html 헤더/푸터 =====
    static string IndexDocument(int newVer, int oldVer, string rows, Opt opts)
    {
        var sb = new StringBuilder();
        sb.AppendLine("<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\">");
        sb.AppendLine("<html>");
        sb.AppendLine("<head>");
        sb.AppendLine("<meta http-equiv=\"content-type\" content=\"text/html;charset=utf-8\">");
        sb.AppendLine(string.Format("<title>Index {0}←{1}</title>", newVer, oldVer));
        sb.AppendLine("<link type=\"text/css\" rel=\"stylesheet\" href=\"style.css\" />");
        sb.AppendLine("</head>");
        sb.AppendLine("<body>");
        sb.AppendLine("<p class=\"wzf\">");
        sb.AppendLine("<table>");
        sb.AppendLine("<tr><th>파일명</th><th>신버전 용량</th><th>구버전 용량</th><th>변경</th><th>추가</th><th>제거</th></tr>");
        sb.Append(rows);
        sb.AppendLine("</table>");
        sb.AppendLine("</p>");
        sb.AppendLine("</body>");
        sb.AppendLine("</html>");
        return sb.ToString();
    }

    static object OutputFile(List<RF> fileNew, List<RF> fileOld, string type,
        List<RDiff> diffLst, string outputDir, StringBuilder index, Opt opts, string now)
    {
        string htmlFilePath = Path.Combine(outputDir, type + ".html");
        for (int i = 1; File.Exists(htmlFilePath); i++)
            htmlFilePath = Path.Combine(outputDir, string.Format("{0}_{1}.html", type, i));
        string srcDirPath = Path.Combine(outputDir, Path.GetFileNameWithoutExtension(htmlFilePath) + "_files");
        if (opts.OutputPng && !Directory.Exists(srcDirPath)) Directory.CreateDirectory(srcDirPath);

        var sb = new StringBuilder();
        sb.AppendLine("<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\">");
        sb.AppendLine("<html>");
        sb.AppendLine("<head>");
        sb.AppendLine("<meta http-equiv=\"content-type\" content=\"text/html;charset=utf-8\">");
        sb.AppendLine(string.Format("<title>{0} {1}←{2}</title>", type, fileNew[0].GetMergedVersion(), fileOld[0].GetMergedVersion()));
        sb.AppendLine("<link type=\"text/css\" rel=\"stylesheet\" href=\"style.css\" />");
        sb.AppendLine("</head>");
        sb.AppendLine("<body>");
        sb.AppendLine("<p class=\"wzf\">");
        sb.AppendLine("<table>");
        sb.AppendLine("<tr><th>&nbsp;</th><th>파일명</th><th>용량</th><th>버전</th></tr>");
        sb.AppendLine(string.Format("<tr><td>신버전</td><td>{0}</td><td>{1}</td><td>{2}</td></tr>",
            string.Join("<br/>", fileNew.SelectMany(wzf => wzf.GetFileInfo(m => m.FileName))),
            string.Join("<br/>", fileNew.SelectMany(wzf => wzf.GetFileInfo(m => m.FileSize.ToString("N0")))),
            string.Join("<br/>", fileNew.Select(wzf => wzf.GetMergedVersion()))));
        sb.AppendLine(string.Format("<tr><td>구버전</td><td>{0}</td><td>{1}</td><td>{2}</td></tr>",
            string.Join("<br/>", fileOld.SelectMany(wzf => wzf.GetFileInfo(m => m.FileName))),
            string.Join("<br/>", fileOld.SelectMany(wzf => wzf.GetFileInfo(m => m.FileSize.ToString("N0")))),
            string.Join("<br/>", fileOld.Select(wzf => wzf.GetMergedVersion()))));
        sb.AppendLine(string.Format("<tr><td>현재시각</td><td colspan='3'>{0}</td></tr>", now));
        sb.AppendLine(string.Format("<tr><td>옵션</td><td colspan='3'>{0}</td></tr>", string.Join("<br/>", new[] {
            opts.OutputPng ? "-OutputPng" : null,
            opts.OutputAddedImg ? "-OutputAddedImg" : null,
            opts.OutputRemovedImg ? "-OutputRemovedImg" : null,
            "-PngComparison " + opts.PngComparison,
            opts.ResolvePngLink ? "-ResolvePngLink" : null,
        }.Where(p => p != null))));
        sb.AppendLine("</table>");
        sb.AppendLine("</p>");

        var sbMenu = new[] { new StringBuilder(), new StringBuilder(), new StringBuilder() };
        int[] count = new int[6];
        string[] diffStr = { "변경", "추가", "제거" };
        foreach (RDiff diff in diffLst)
        {
            int idx = -1;
            string detail;
            switch (diff.Type)
            {
                case 0:
                    idx = 0;
                    detail = string.Format("<a name=\"m_{1}_{2}\" href=\"#a_{1}_{2}\">{0}</a>", diff.MenuPath, idx, count[idx]);
                    break;
                case 1:
                    idx = 1;
                    detail = opts.OutputAddedImg
                        ? string.Format("<a name=\"m_{1}_{2}\" href=\"#a_{1}_{2}\">{0}</a>", diff.MenuPath, idx, count[idx])
                        : diff.MenuPath;
                    break;
                case 2:
                    idx = 2;
                    detail = opts.OutputRemovedImg
                        ? string.Format("<a name=\"m_{1}_{2}\" href=\"#a_{1}_{2}\">{0}</a>", diff.MenuPath, idx, count[idx])
                        : diff.MenuPath;
                    break;
                default:
                    continue;
            }
            sbMenu[idx].Append("<tr><td>");
            sbMenu[idx].Append(detail);
            sbMenu[idx].AppendLine("</td></tr>");
            count[idx]++;
        }
        Array.Copy(count, 0, count, 3, 3);
        for (int i = 0; i < sbMenu.Length; i++)
        {
            sb.AppendLine(string.Format("<table class=\"lst{0}\">", i));
            sb.AppendLine(string.Format("<tr><th><a name=\"m_{0}\">{1}:{2}</a></th></tr>", i, diffStr[i], count[i]));
            sb.Append(sbMenu[i].ToString());
            sb.AppendLine("</table>");
            sbMenu[i] = null;
            count[i] = 0;
        }

        foreach (RDiff diff in diffLst)
        {
            switch (diff.Type)
            {
                case 0:
                    if (diff.NewImage != null && diff.OldImage != null)
                    {
                        string anchorName = "a_0_" + count[0];
                        string menuAnchorName = "m_0_" + count[0];
                        CompareImg(diff.NewImage, diff.OldImage, diff.NewPathToFile, anchorName, menuAnchorName, srcDirPath, sb, outputDir, opts);
                    }
                    count[0]++;
                    break;
                case 1:
                    if (opts.OutputAddedImg)
                    {
                        if (diff.NewImage != null)
                        {
                            string anchorName = "a_1_" + count[1];
                            string menuAnchorName = "m_1_" + count[1];
                            OutputImg(diff.NewImage, 1, diff.NewPathToFile, anchorName, menuAnchorName, srcDirPath, sb, opts);
                        }
                        count[1]++;
                    }
                    break;
                case 2:
                    if (opts.OutputRemovedImg)
                    {
                        if (diff.OldImage != null)
                        {
                            string anchorName = "a_2_" + count[2];
                            string menuAnchorName = "m_2_" + count[2];
                            OutputImg(diff.OldImage, 2, diff.OldPathToFile, anchorName, menuAnchorName, srcDirPath, sb, opts);
                        }
                        count[2]++;
                    }
                    break;
            }
        }
        sb.AppendLine("</body>");
        sb.AppendLine("</html>");

        var path = htmlFilePath;
        using (var fs = new FileStream(path, FileMode.Create, FileAccess.Write))
        using (var sw = new StreamWriter(fs, Encoding.UTF8))
            sw.Write(sb.ToString());

        index.AppendLine(string.Format(
            "<tr><td><a href=\"{0}.html\">{0}.wz</a></td><td>{1}</td><td>{2}</td><td><a href=\"{0}.html#m_0\">{3}</a></td><td><a href=\"{0}.html#m_1\">{4}</a></td><td><a href=\"{0}.html#m_2\">{5}</a></td></tr>",
            type,
            string.Join("<br/>", fileNew.SelectMany(wzf => wzf.GetFileInfo(m => m.FileSize.ToString("N0")))),
            string.Join("<br/>", fileOld.SelectMany(wzf => wzf.GetFileInfo(m => m.FileSize.ToString("N0")))),
            count[3], count[4], count[5]));

        return new { type, changed = count[3], added = count[4], removed = count[5] };
    }

    static void CompareImg(RN imgNew, RN imgOld, string imgName, string anchorName,
        string menuAnchorName, string srcDirPath, StringBuilder sw, string outputDir, Opt opts)
    {
        List<RDiff> diffList = CompareRoot(imgNew, imgOld);
        var sb = new StringBuilder();
        int[] count = new int[3];
        foreach (var diff in diffList)
        {
            int idx = -1;
            string fullPath = null, fullPathToFile = null;
            switch (diff.Type)
            {
                case 0: idx = 0; fullPath = diff.NewPath; fullPathToFile = diff.NewPathToFile; break;
                case 1: idx = 1; fullPath = diff.NewPath; fullPathToFile = diff.NewPathToFile; break;
                case 2: idx = 2; fullPath = diff.OldPath; fullPathToFile = diff.OldPathToFile; break;
            }
            fullPathToFile = ToFile(imgName, fullPathToFile);
            sb.AppendFormat("<tr class=\"r{0}\">", idx);
            sb.AppendFormat("<td>{0}</td>", fullPath ?? " ");
            // 원본 `CompareImg` 는 `srcDirPath`(`{page}_files`)를 넘긴다.
            sb.AppendFormat("<td>{0}</td>", OutputNodeValue(fullPathToFile, diff.NewNode, 0, srcDirPath, opts) ?? " ");
            sb.AppendFormat("<td>{0}</td>", OutputNodeValue(fullPathToFile, diff.OldNode, 1, srcDirPath, opts) ?? " ");
            sb.AppendLine("</tr>");
            count[idx]++;
        }
        bool noChange = diffList.Count <= 0;
        sw.AppendLine(string.Format("<table class=\"img{0}\">", noChange ? " noChange" : ""));
        sw.AppendLine(string.Format("<tr><th colspan=\"3\"><a name=\"{1}\">{0}</a> 변경:{2} 추가:{3} 제거:{4}</th></tr>",
            imgName, anchorName, count[0], count[1], count[2]));
        sw.Append(sb.ToString());
        sw.AppendLine(string.Format("<tr><td colspan=\"3\"><a href=\"#{1}\">{0}</a></td></tr>", "돌아가기", menuAnchorName));
        sw.AppendLine("</table>");
    }

    // 원본 `Wz_Node.FullPathToFile` 은 이미지 안 노드에서 `OwnerNode` 를 거쳐 파일까지 올라간다.
    // 이미지 안 경로는 이미지 이름부터 시작하므로, 이미지 경로(`imgName`)의 앞부분을 붙인다.
    static string ToFile(string imgName, string inner)
    {
        int i = imgName.LastIndexOf('\\');
        return i < 0 ? inner : imgName.Substring(0, i) + "\\" + inner;
    }

    static void OutputImg(RN img, int idx, string imgName, string anchorName,
        string menuAnchorName, string outputDir, StringBuilder sw, Opt opts)
    {
        var sb = new StringBuilder();
        void FnOutput(RN node, string path)
        {
            if (node == null) return;
            string fullPath = path;
            string fullPathToFile = ToFile(imgName, path);
            sb.AppendFormat("<tr class=\"r{0}\">", idx);
            sb.AppendFormat("<td>{0}</td>", fullPath ?? " ");
            sb.AppendFormat("<td>{0}</td>", OutputNodeValue(fullPathToFile, node, 0, outputDir, opts) ?? " ");
            sb.AppendLine("</tr>");
            foreach (var child in Sorted(node.Children))
                FnOutput(child, path + "\\" + child.Name);
        }
        sw.AppendLine("<table class=\"img\">");
        sw.AppendLine(string.Format("<tr><th colspan=\"2\"><a name=\"{1}\">{0}</a></th></tr>", imgName, anchorName));
        FnOutput(img, img.Name);
        sw.Append(sb.ToString());
        sw.AppendLine(string.Format("<tr><td colspan=\"2\"><a href=\"#{1}\">{0}</a></td></tr>", "돌아가기", menuAnchorName));
        sw.AppendLine("</table>");
    }

    static string OutputNodeValue(string fullPath, RN node, int col, string outputDir, Opt opts)
    {
        if (node == null) return null;
        if (node.Link != null) return "(link) " + OutputNodeValue(fullPath, node.Link, col, outputDir, opts);

        switch (node.Value)
        {
            case WzComparerR2.WzLib.Wz_Png png:
                if (opts.OutputPng)
                {
                    char[] invalidChars = Path.GetInvalidFileNameChars();
                    string colName = col == 0 ? "new" : (col == 1 ? "old" : col.ToString());
                    string fileName = fullPath.Replace('\\', '.');
                    string suffix = "_" + colName + ".png";
                    string canvas = "_Canvas";

                    if (opts.HashPngFileName)
                    {
                        fileName = ToHexString(MD5Hash(fileName));
                    }
                    else if (opts.Windows && fileName.Length + suffix.Length > 255)
                    {
                        fileName = ToHexString(MD5Hash(fileName));
                    }
                    else
                    {
                        for (int i = 0; i < invalidChars.Length; i++)
                            fileName = fileName.Replace(invalidChars[i], '_');
                    }

                    fileName = fileName + suffix;
                    string outputDirName = new DirectoryInfo(outputDir).Name;
                    bool isCanvas = fileName.Contains(canvas);
                    string dir = outputDir;
                    if (isCanvas)
                    {
                        dir = Path.Combine(outputDir, canvas);
                        if (!Directory.Exists(dir)) Directory.CreateDirectory(dir);
                    }
                    // 원본은 여기서 실제 PNG 를 저장한다. 하네스는 HTML만 만든다.
                    return string.Format("<img src=\"{0}/{1}\" />",
                        isCanvas ? Path.Combine(outputDirName, canvas) : outputDirName,
                        WebUtility.UrlEncode(fileName));
                }
                else
                {
                    return string.Format("PNG {0}*{1} ({2}B)", png.Width, png.Height, png.DataLength);
                }

            case WzComparerR2.WzLib.Wz_Uol uol:
                return "(uol) " + uol.Uol;

            case WzComparerR2.WzLib.Wz_Vector vector:
                return string.Format("({0}, {1})", vector.X, vector.Y);

            case WzComparerR2.WzLib.Wz_Sound sound:
                if (opts.OutputPng)
                {
                    char[] invalidChars = Path.GetInvalidFileNameChars();
                    string colName = col == 0 ? "new" : (col == 1 ? "old" : col.ToString());
                    string filePath = fullPath.Replace('\\', '.') + "_" + colName + ".mp3";
                    for (int i = 0; i < invalidChars.Length; i++)
                        filePath = filePath.Replace(invalidChars[i].ToString(), null);
                    // 원본은 MP3 를 저장한다. 하네스는 태그만 만든다.
                    return string.Format("<audio controls src=\"{0}\" type=\"audio/mpeg\">오디오 {1}ms\n</audio>",
                        Path.Combine(new DirectoryInfo(outputDir).Name, filePath), sound.Ms);
                }
                else
                {
                    return string.Format("오디오 {0}ms", sound.Ms);
                }

            case WzComparerR2.WzLib.Wz_Convex convex:
                return string.Format("convex {0}", string.Join(" ", convex.Points.Select(vec => $"({vec.X},{vec.Y})")));

            case WzComparerR2.WzLib.Wz_RawData rawData:
                return string.Format("rawdata {0} bytes", rawData.Length);

            case WzComparerR2.WzLib.Wz_Video video:
                return string.Format("video {0} bytes", video.Length);

            case RI _:
                return "(img)";

            default:
                return string.Format("<span title=\"{0}\">{1}</span>",
                    node.Value?.GetType().Name, WebUtility.HtmlEncode(Convert.ToString(node.Value)));
        }
    }

    static void CreateStyleSheet(string outputDir, Opt opts)
    {
        string path = Path.Combine(outputDir, "style.css");
        var css = new StringBuilder();
        css.AppendLine($"body {{ font-size:12px; background-color:{ColorToHex(opts.Colors[0])}; color:{ColorToHex(opts.Colors[1])}; }}");
        css.AppendLine($"a {{ color:{ColorToHex(opts.Colors[8])}; }}");
        css.AppendLine($"p.wzf {{ }}");
        css.AppendLine($"table, tr, th, td {{ border:1px solid #ff8000; border-collapse:collapse; }}");
        css.AppendLine($"table {{ margin-bottom:16px; }}");
        css.AppendLine($"th {{ text-align:left; }}");
        css.AppendLine($"table.lst0 {{ }}");
        css.AppendLine($"table.lst1 {{ }}");
        css.AppendLine($"table.lst2 {{ }}");
        css.AppendLine($"table.img {{ }}");
        css.AppendLine($"table.img tr.r0 {{ background-color:{ColorToHex(opts.Colors[2])}; color:{ColorToHex(opts.Colors[5])}; }}");
        css.AppendLine($"table.img tr.r1 {{ background-color:{ColorToHex(opts.Colors[3])}; color:{ColorToHex(opts.Colors[6])}; }}");
        css.AppendLine($"table.img tr.r2 {{ background-color:{ColorToHex(opts.Colors[4])}; color:{ColorToHex(opts.Colors[7])}; }}");
        css.AppendLine($"table.img.noChange {{ display:none; }}");
        using var fs = new FileStream(path, FileMode.Create, FileAccess.Write);
        using var sw = new StreamWriter(fs, Encoding.UTF8);
        sw.Write(css.ToString());
    }

    static byte[] MD5Hash(string text) => MD5.HashData(Encoding.UTF8.GetBytes(text));

    static string ToHexString(byte[] b)
    {
        var sb = new StringBuilder(b.Length * 2);
        foreach (byte x in b) sb.AppendFormat("{0:x2}", x);
        return sb.ToString();
    }

    static string ColorToHex(Color c) => $"#{c.R:X2}{c.G:X2}{c.B:X2}";
}
