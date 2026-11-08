// 도움말 툴팁(TooltipHelp)의 macOS 검증용 참조 구현.
//
// 원본:
// - WzComparerR2.Common/CharaSim/TooltipHelp.cs
// - WzComparerR2/CharaSimControl/HelpTooltipRender.cs
// - WzComparerR2/CharaSimControl/AfrmStat.cs:430-456 (로딩 경로)
// - WzComparerR2.MapRender/MapData.cs:394, :517 (PortalTooltip/Mapobject)
//
// HelpTooltipRender 는 private `RenderHelp` 안에서 Bitmap/Graphics 로 직접
// 그리므로 macOS 에서 호출할 수 없다. 이 파일은 `RenderHelp` 의 **텍스트
// 산출**만 옮긴다.
//
//   - `Pair.Title` / `Pair.Desc` 존재 여부 — :67-82
//   - `string.Format(Pair.Desc, 0)` — :80
//   - FlexibleWidth 분기는 폭 측정(GDI)이므로 값만 기록한다.
//
// WZ 로딩 경로는 `String/ToolTipHelp.img` 이다. AfrmStat 은
// `Game/UIWnd/Stat`, `Game/UIWnd/StatDetail` 을 읽고, 각 자식의
// lt/rb/Title/Desc 를 TooltipHelpEntry 로 만든다. 여기서는 같은 규칙을
// 경로에 묶지 않고 "자식이 모두 오브젝트이고 하나 이상이 Title/Desc 를
// 가진 노드"를 그룹으로 본다(실데이터에서 Stat/Button/Mapobject 그룹이 잡힌다).
//
// ⚠️ 원본 private 메서드 호출이 아니라 본문 이식이다.

using System;
using System.Collections.Generic;
using System.Text.Json;
using WzComparerR2.WzLib;

static class TooltipHelpReference
{
    public static void Run(Wz_Node root)
    {
        var groups = new List<object>();
        var named = new List<object>();
        if (root != null)
        {
            Walk(root, "", groups, named);
        }
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            groups,
            named,
        }));
    }

    static void Walk(Wz_Node node, string path, List<object> groups, List<object> named)
    {
        var children = node.Nodes;
        if (children == null || children.Count == 0) return;

        bool allObjects = true;
        bool hasHelp = false;
        foreach (Wz_Node child in children)
        {
            if (child.Value != null) allObjects = false;
            if (child.Nodes["Title"] != null || child.Nodes["Desc"] != null) hasHelp = true;
        }

        if (allObjects && hasHelp)
        {
            var entries = new List<object>();
            foreach (Wz_Node child in children)
            {
                entries.Add(Entry(child));
            }
            groups.Add(new { path, entries });
            // 그룹 항목도 `named` 으로 계속 내려가 Title/Desc 를 검증한다.
        }

        foreach (Wz_Node child in children)
        {
            string name = child.Text;
            string next = string.IsNullOrEmpty(path) ? name : path + "/" + name;
            if (child.Nodes["Title"] != null || child.Nodes["Desc"] != null)
            {
                string title = child.Nodes["Title"]?.GetValueEx<string>(null);
                string desc = child.Nodes["Desc"]?.GetValueEx<string>(null);
                named.Add(new
                {
                    path = next,
                    title,
                    desc,
                    formatted_desc = FormatOrNull(desc),
                });
            }
            Walk(child, next, groups, named);
        }
    }

    static object Entry(Wz_Node node)
    {
        var lt = node.Nodes["lt"]?.Value as Wz_Vector;
        var rb = node.Nodes["rb"]?.Value as Wz_Vector;
        object[] ltArr = lt == null ? null : new object[] { lt.X, lt.Y };
        object[] rbArr = rb == null ? null : new object[] { rb.X, rb.Y };
        string title = node.Nodes["Title"]?.GetValueEx<string>(null);
        string desc = node.Nodes["Desc"]?.GetValueEx<string>(null);
        return new
        {
            key = node.Text,
            lt = ltArr,
            rb = rbArr,
            title,
            desc,
            formatted_desc = FormatOrNull(desc),
        };
    }

    static string FormatOrNull(string desc)
    {
        if (string.IsNullOrEmpty(desc)) return null;
        return string.Format(desc, 0);
    }

    /// `string.Format(desc, 0)` 자체를 실제 .NET 으로 실행해 Rust 모델과 대조한다.
    public static void FormatCases()
    {
        var inputs = new[]
        {
            "{0}",
            "레벨 {0} 이상",
            "{{0}}",
            "{0:D4}",
            "{0:X}",
            "{0:x4}",
            "{0:N0}",
            "{0:N2}",
            "{0:F1}",
            "{0,4}|",
            "{0,-4}|",
            "값 {0} / {0}",
        };
        var rows = new List<object>();
        foreach (var input in inputs)
        {
            string output;
            try
            {
                output = string.Format(input, 0);
            }
            catch (FormatException ex)
            {
                output = "ERROR:" + ex.GetType().Name;
            }
            rows.Add(new { input, output });
        }
        Console.WriteLine(JsonSerializer.Serialize(rows));
    }
}
