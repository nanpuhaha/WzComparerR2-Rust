#if HAS_HARMONY
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text.Json;
using HarmonyLib;
using CharaSim = WzComparerR2.CharaSim;

// - `settooltip <cases.json>`: 원본 `SetItemTooltipRender22.RenderEffect` 를 그대로 돌리고,
//   제목(`TextRenderer.DrawText`)과 효과 줄(`GearGraphics.DrawPlainText`)에 넘어가는
//   문자열을 Harmony 로 가로채 덤프한다. 데이터가 필요 없다. `StringLinker` 는 null 이라
//   스킬 이름은 번호가 된다. `Option`·파츠 목록은 다루지 않는다.
static class SetTooltipReference
{
    static readonly List<string> Lines = new();

    static bool Title(string text) { Lines.Add(text); return false; }
    static bool Line(string s) { Lines.Add(s); return false; }

    public static void Run(string[] args)
    {
        // `GearGraphics` 가 쓰는 `CharaSimResource.dll` 은 빌드 참조가 아니다.
        // 릴리스 Lib/ 의 것을 실행 파일 옆에 두면 여기서 읽는다.
        System.Runtime.Loader.AssemblyLoadContext.Default.Resolving += (context, name) =>
        {
            var path = Path.Combine(AppContext.BaseDirectory, name.Name + ".dll");
            return File.Exists(path) ? context.LoadFromAssemblyPath(path) : null;
        };
        var asm = Assembly.Load("WzComparerR2");
        var renderType = asm.GetType("WzComparerR2.CharaSimControl.SetItemTooltipRender22", true);
        var graphicsType = asm.GetType("WzComparerR2.CharaSimControl.GearGraphics", true);

        var harmony = new Harmony("set-tooltip-reference");
        var plain = graphicsType.GetMethods().Single(m => m.Name == "DrawPlainText");
        var title = typeof(System.Windows.Forms.TextRenderer).GetMethod("DrawText", new[]
        {
            typeof(System.Drawing.IDeviceContext), typeof(string), typeof(System.Drawing.Font),
            typeof(System.Drawing.Point), typeof(System.Drawing.Color),
            typeof(System.Windows.Forms.TextFormatFlags),
        });
        harmony.Patch(plain, new HarmonyMethod(typeof(SetTooltipReference), nameof(Line)));
        harmony.Patch(title, new HarmonyMethod(typeof(SetTooltipReference), nameof(Title)));

        static CharaSim.GearPropType P(string name) =>
            (CharaSim.GearPropType)Enum.Parse(typeof(CharaSim.GearPropType), name);

        using var doc = JsonDocument.Parse(File.ReadAllText(args[1]));
        using var bitmap = new System.Drawing.Bitmap(1, 1);
        using var g = System.Drawing.Graphics.FromImage(bitmap);
        var cases = new List<object>();
        foreach (var c in doc.RootElement.GetProperty("cases").EnumerateArray())
        {
            var set = new CharaSim.SetItem
            {
                SetItemID = c.GetProperty("set_item_id").GetInt32(),
                CompleteCount = c.GetProperty("complete_count").GetInt32(),
            };
            foreach (var e in c.GetProperty("effects").EnumerateArray())
            {
                var effect = new CharaSim.SetItemEffect { Enabled = true };
                if (e.TryGetProperty("props", out var props))
                    foreach (var p in props.EnumerateObject())
                        effect.Props.Add(P(p.Name), p.Value.GetInt32());
                if (e.TryGetProperty("active_skill", out var skills))
                    effect.Props.Add(CharaSim.GearPropType.activeSkill, skills.EnumerateArray()
                        .Select(s => new CharaSim.SetItemActiveSkill
                        {
                            SkillID = s.GetProperty("skill_id").GetInt32(),
                            Level = s.GetProperty("level").GetInt32(),
                        }).ToList());
                if (e.TryGetProperty("bonus_by_time", out var bonuses))
                    effect.Props.Add(CharaSim.GearPropType.bonusByTime, bonuses.EnumerateArray()
                        .Select(b =>
                        {
                            var bonus = new CharaSim.SetItemBonusByTime
                            {
                                TermStart = b.GetProperty("term_start").GetInt32(),
                            };
                            // 원본은 넣은 순서로 그리므로 입력도 [이름, 값] 배열이다.
                            foreach (var p in b.GetProperty("props").EnumerateArray())
                                bonus.Props.Add(P(p[0].GetString()), p[1].GetInt32());
                            return bonus;
                        }).ToList());
                if (e.TryGetProperty("option_to_mob", out var mobOptions))
                    effect.Props.Add(CharaSim.GearPropType.OptionToMob, mobOptions.EnumerateArray()
                        .Select(o =>
                        {
                            var option = new CharaSim.SetItemOptionToMob();
                            if (o.TryGetProperty("mob_name", out var mobName))
                                option.MobName = mobName.GetString();
                            foreach (var m in o.GetProperty("mobs").EnumerateArray())
                                option.Mobs.Add(m.GetInt32());
                            foreach (var p in o.GetProperty("props").EnumerateArray())
                                option.Props.Add(P(p[0].GetString()), p[1].GetInt32());
                            return option;
                        }).ToList());
                set.Effects.Add(e.GetProperty("count").GetInt32(), effect);
            }

            foreach (var combine in new[] { true, false })
            {
                // 생성자는 배경 그림 리소스만 읽으므로 건너뛴다.
                var render = RuntimeHelpers.GetUninitializedObject(renderType);
                renderType.GetProperty("SetItem").SetValue(render, set);
                renderType.GetProperty("IsCombineProperties").SetValue(render, combine);
                Lines.Clear();
                string error = null;
                try
                {
                    renderType.GetMethod("RenderEffect", BindingFlags.NonPublic | BindingFlags.Instance)
                        .Invoke(render, new object[] { g, 0 });
                }
                catch (TargetInvocationException e)
                {
                    error = e.InnerException.GetType().Name;
                }
                cases.Add(new { id = c.GetProperty("id").GetString(), combine, lines = Lines.ToList(), error });
            }
        }

        Console.OutputEncoding = new System.Text.UTF8Encoding(false);
        Console.WriteLine(JsonSerializer.Serialize(new { cases }, new JsonSerializerOptions
        {
            Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
            WriteIndented = true,
        }));
    }
}
#endif
