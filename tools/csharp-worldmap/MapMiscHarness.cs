#if HAS_MAPRENDER
// MapRender 의 XNA/SharpDX 비의존 순수 로직 오라클.
//
// 배포본 `WzComparerR2.MapRender.dll` 에서 다음 타입을 **직접** 실행한다.
//
// - `CommandParser` (+ `SummonSpecs`/`SkillSpecs`/`AniSpecs`) — 토큰 분해/옵션 소비
// - `SummonPreset` — 정적 프리셋 테이블 (맵 ID → 이름, 이름 → 소환 목록)
// - `MapEvent` — `Enum.TryParse<MapEventType>` 경로
// - `SceneNode` — 부모/자식 컬렉션 규칙과 `Descendants()` 전위 순회
//
// 다음은 원본 타입을 그대로 인스턴스화할 수 없어 본문을 복사했다.
//
// - `FpsCounter` — `DrawableGameComponent` 가 `Game` 인스턴스를 요구한다.
//   `Update`/`Draw` 본문은 `TimeSpan`/`Stopwatch` 만 쓰므로 그대로 옮겼다.
// - `CoroutineManager` — `GameComponent` 가 `Game` 을 요구하고 `Coroutine`/
//   `YieldCoroutine` 이 internal 이다. `Update` 루프를 그대로 옮기고,
//   스크립트는 실제 C# 제너레이터(`yield return`)로 만든다.
//
// 실행: `mapmisc <cases.json> <out.json>`

#pragma warning disable CA1416
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using WzComparerR2.MapRender;

namespace MapMiscRef
{
    // ── FpsCounter 원본 본문 ──────────────────────────────────────────
    sealed class FpsRef
    {
        public FpsRef() { this.CountInterval = TimeSpan.FromMilliseconds(1000); }

        public TimeSpan CountInterval { get; set; }
        public double UpdatePerSec { get; private set; }
        public double DrawPerSec { get; private set; }
        public bool UseStopwatch { get; set; }

        private TimeSpan lastUpdate;
        private int updateCount;
        private TimeSpan swUpdateElapsed;
        private bool swUpdateRunning;

        private TimeSpan lastDraw;
        private int drawCount;
        private TimeSpan swDrawElapsed;
        private bool swDrawRunning;

        public void Update(TimeSpan totalGameTime, TimeSpan stopwatchElapsed)
        {
            this.updateCount++;

            if (UseStopwatch)
            {
                if (!this.swUpdateRunning)
                {
                    this.swUpdateRunning = true;
                    return;
                }
                TimeSpan totalElapsed = stopwatchElapsed;
                if (totalElapsed >= CountInterval)
                {
                    this.swUpdateElapsed = TimeSpan.Zero;
                    this.UpdatePerSec = this.updateCount / totalElapsed.TotalSeconds;
                    this.updateCount = 0;
                    this.swUpdateRunning = true;
                }
            }
            else
            {
                TimeSpan totalElapsed = totalGameTime - lastUpdate;
                if (totalElapsed >= this.CountInterval)
                {
                    this.UpdatePerSec = this.updateCount / totalElapsed.TotalSeconds;
                    this.updateCount = 0;
                    this.lastUpdate = totalGameTime;
                }
            }
        }

        public void Draw(TimeSpan totalGameTime, TimeSpan stopwatchElapsed)
        {
            this.drawCount++;
            if (UseStopwatch)
            {
                if (!this.swDrawRunning)
                {
                    this.swDrawRunning = true;
                    return;
                }
                TimeSpan totalElapsed = stopwatchElapsed;
                if (totalElapsed >= CountInterval)
                {
                    this.swDrawElapsed = TimeSpan.Zero;
                    this.DrawPerSec = this.drawCount / totalElapsed.TotalSeconds;
                    this.drawCount = 0;
                    this.swDrawRunning = true;
                }
            }
            else
            {
                TimeSpan totalElapsed = totalGameTime - lastDraw;
                if (totalElapsed >= this.CountInterval)
                {
                    this.DrawPerSec = this.drawCount / totalElapsed.TotalSeconds;
                    this.drawCount = 0;
                    this.lastDraw = totalGameTime;
                }
            }
        }

        public int UpdateCount => this.updateCount;
        public int DrawCount => this.drawCount;
    }

    // ── CoroutineManager 원본 Update 루프 ─────────────────────────────
    class HCoroutine
    {
        public IEnumerator Enumerator { get; set; }
        public HCoroutine Prev { get; set; }
    }

    sealed class HYieldCoroutine : HCoroutine { }

    sealed class HCoroutineManager
    {
        public HCoroutineManager()
        {
            this.runList = new LinkedList<HCoroutine>();
            this.preAdd = new List<HCoroutine>();
            this.preRemove = new List<HCoroutine>();
        }

        public int Count => this.runList.Count;

        private LinkedList<HCoroutine> runList;
        private List<HCoroutine> preAdd;
        private List<HCoroutine> preRemove;
        private bool isUpdating;

        public void Update()
        {
            this.isUpdating = true;

            LinkedListNode<HCoroutine> node = null;
            while ((node = (node == null ? runList.First : node.Next)) != null)
            {
                preAdd.Clear();
                preRemove.Clear();
                bool removeMe = true;
                var coroutine = node.Value;

                while (coroutine != null)
                {
                    if (coroutine.Enumerator != null)
                    {
                        bool hasNext = coroutine.Enumerator.MoveNext();
                        if (hasNext)
                        {
                            removeMe = false;
                            var value = coroutine.Enumerator.Current;
                            if (value == null)
                            {
                                // 다음 update 까지 대기
                            }
                            else if (value is HYieldCoroutine)
                            {
                                node.Value = ((HYieldCoroutine)value);
                            }
                            else if (value is HCoroutine)
                            {
                                var nextCoroutine = (HCoroutine)value;
                                nextCoroutine.Prev = coroutine;
                                node.Value = nextCoroutine;
                                preAdd.Remove(nextCoroutine);
                            }
                            break;
                        }
                    }

                    coroutine = coroutine.Prev;
                }

                foreach (var c in preRemove)
                {
                    runList.Remove(c);
                }
                foreach (var c in preAdd)
                {
                    runList.AddLast(c);
                }
                if (removeMe)
                {
                    var nextNode = node.Previous;
                    runList.Remove(node);
                    node = nextNode;
                }
            }

            this.isUpdating = false;
        }

        public HCoroutine StartCoroutine(IEnumerator ie)
        {
            return this.StartCoroutine(new HCoroutine() { Enumerator = ie });
        }

        public HCoroutine StartCoroutine(HCoroutine coroutine)
        {
            lock (this)
            {
                if (this.isUpdating)
                {
                    preAdd.Add(coroutine);
                }
                else
                {
                    this.runList.AddLast(coroutine);
                }
                return coroutine;
            }
        }

        public void StopCoroutine(HCoroutine coroutine)
        {
            if (this.isUpdating)
            {
                preRemove.Add(coroutine);
            }
            else
            {
                this.runList.Remove(coroutine);
            }
        }
    }

    sealed class CoroutineCase
    {
        public string Name;
        public int Updates;
        public ScriptNode Script;
    }

    sealed class ScriptNode
    {
        public List<StepNode> Steps = new List<StepNode>();
    }

    sealed class StepNode
    {
        public string Kind;
        public string Label;
        public int Index;
        public ScriptNode Script;
    }

    sealed class CoroutineContext
    {
        public HCoroutineManager Manager;
        public List<string> Trace = new List<string>();
        public List<HCoroutine> Started = new List<HCoroutine>();
    }

    public static class MapMiscHarness
    {
        /// `SceneNode` 에는 데이터 필드가 없으므로 비교용 태그를 붙인다.
        sealed class TaggedNode : SceneNode
        {
            public string Tag;
        }

        static long DBits(double value) => BitConverter.DoubleToInt64Bits(value);

        public static void Run(string casesPath, string outPath)
        {
            var cases = JsonDocument.Parse(File.ReadAllText(casesPath)).RootElement;
            var root = new Dictionary<string, object>
            {
                ["dotnet_text"] = DotnetText(cases),
                ["map_event"] = MapEventCases(cases),
                ["summon_preset"] = SummonPresetDump(cases),
                ["command_parser"] = CommandParserCases(cases),
                ["scene_node"] = SceneNodeCases(),
                ["fps"] = FpsCases(cases),
                ["coroutine"] = CoroutineCases(cases),
            };
            File.WriteAllText(outPath, JsonSerializer.Serialize(root));
        }

        // ── .NET 문자열/숫자 규칙 ─────────────────────────────────────
        static object DotnetText(JsonElement cases)
        {
            var whitespace = new List<object>();
            foreach (var cp in new[]
            {
                0x0009, 0x000A, 0x000B, 0x000C, 0x000D, 0x001C, 0x001D, 0x001E, 0x001F,
                0x0020, 0x0085, 0x00A0, 0x1680, 0x180E, 0x2000, 0x200A, 0x200B, 0x2028,
                0x2029, 0x202F, 0x205F, 0x3000,
            })
            {
                whitespace.Add(new { cp, ws = char.IsWhiteSpace((char)cp) });
            }

            var splits = new List<object>();
            foreach (var line in cases.GetProperty("split_lines").EnumerateArray())
            {
                var text = line.GetString();
                var parts = text.Split((char[])null, StringSplitOptions.RemoveEmptyEntries);
                splits.Add(new { text, parts });
            }

            var ints = new List<object>();
            foreach (var s in cases.GetProperty("int_strings").EnumerateArray())
            {
                var text = s.GetString();
                bool ok = int.TryParse(text, out int value);
                ints.Add(new { text, ok, value });
            }

            return new { whitespace, splits, ints };
        }

        // ── MapEvent ──────────────────────────────────────────────────
        static object MapEventCases(JsonElement cases)
        {
            var rows = new List<object>();
            foreach (var item in cases.GetProperty("map_event_types").EnumerateArray())
            {
                string type = item.ValueKind == JsonValueKind.Null ? null : item.GetString();
                var ev = new MapEvent("00", type, "d", "c", "t");
                bool tryParse = Enum.TryParse<MapEventType>(type, out var parsed);
                rows.Add(new
                {
                    type,
                    try_parse = tryParse,
                    parsed_value = tryParse ? (int)parsed : (int?)null,
                    event_type = (int)ev.Type,
                    event_type_name = ev.Type.ToString(),
                });
            }
            return rows;
        }

        // ── SummonPreset ──────────────────────────────────────────────
        static object SummonPresetDump(JsonElement cases)
        {
            var maps = new List<object>();
            foreach (var kv in SummonPreset.MapPresets.OrderBy(kv => kv.Key))
            {
                maps.Add(new { map_id = kv.Key, names = kv.Value.ToArray() });
            }

            var presets = new List<object>();
            foreach (var kv in SummonPreset.AllPresets)
            {
                presets.Add(new
                {
                    name = kv.Key,
                    summons = kv.Value.Select(s => new
                    {
                        mob_id = s.MobID,
                        x = s.X,
                        y = s.Y,
                        z0 = s.Z0,
                        z1 = s.Z1,
                        foothold = s.Foothold,
                        flip = s.Flip,
                        regen = s.Regen,
                    }).ToArray(),
                });
            }

            // `FrmMapRender2.ChatCommand` 의 `/summon preset` 블록 본문.
            var resolved = new List<object>();
            foreach (var item in cases.GetProperty("summon_commands").EnumerateArray())
            {
                int mapID = item.GetProperty("map_id").GetInt32();
                string sx = item.GetProperty("arg").GetString();

                string kind;
                int? index = null;
                object summons = null;
                string[] list = null;

                if (!SummonPreset.MapPresets.TryGetValue(mapID, out var presetNames))
                {
                    kind = "no_preset";
                }
                else if (string.Equals(sx, "list", StringComparison.OrdinalIgnoreCase))
                {
                    kind = "list";
                    list = presetNames.ToArray();
                }
                else if (int.TryParse(sx, out int presetIndex))
                {
                    if (presetIndex >= 1 && presetIndex <= presetNames.Count
                        && SummonPreset.AllPresets.TryGetValue(presetNames[presetIndex - 1], out var found))
                    {
                        kind = "apply";
                        index = presetIndex;
                        summons = found.Select(s => new
                        {
                            mob_id = s.MobID,
                            x = s.X,
                            y = s.Y,
                            z0 = s.Z0,
                            z1 = s.Z1,
                            foothold = s.Foothold,
                            flip = s.Flip,
                            regen = s.Regen,
                        }).ToArray();
                    }
                    else
                    {
                        kind = "invalid_index";
                    }
                }
                else
                {
                    kind = "usage";
                }

                resolved.Add(new { map_id = mapID, arg = sx, kind, index, names = list, summons });
            }

            return new { maps, presets, resolved };
        }

        // ── CommandParser ─────────────────────────────────────────────
        static readonly Dictionary<string, (IReadOnlyList<CommandParser.ArgSpec> Specs, string[] OptionNames)> SpecSets =
            new Dictionary<string, (IReadOnlyList<CommandParser.ArgSpec>, string[])>
            {
                ["summon"] = (CommandParser.SummonSpecs, new[] { "Flip", "Regen", "xRange" }),
                ["skill"] = (CommandParser.SkillSpecs, new[] { "Flip", "Pos", "Range" }),
                ["ani"] = (CommandParser.AniSpecs, new[] { "Flip", "Pos" }),
            };

        static object CommandParserCases(JsonElement cases)
        {
            var rows = new List<object>();
            foreach (var item in cases.GetProperty("command_lines").EnumerateArray())
            {
                string line = item.GetProperty("line").GetString();
                string specName = item.GetProperty("specs").GetString();

                IReadOnlyList<CommandParser.ArgSpec> specs;
                string[] optionNames;
                if (specName == "custom")
                {
                    specs = CustomSpecs;
                    optionNames = new[] { "Triple", "Pair", "Flag" };
                }
                else
                {
                    (specs, optionNames) = SpecSets[specName];
                }

                string[] arguments = line.Split((char[])null, StringSplitOptions.RemoveEmptyEntries);
                var cp = new CommandParser(specs, arguments);

                var options = new List<object>();
                foreach (var name in optionNames)
                {
                    options.Add(new { name, values = cp.GetOption(name).ToArray() });
                }

                var positionals = new List<string>();
                for (int i = 0; i < 8; i++)
                {
                    var p = cp.GetPositional(i);
                    if (p == null) break;
                    positionals.Add(p);
                }

                rows.Add(new
                {
                    line,
                    specs = specName,
                    arguments,
                    command = cp.Command,
                    command_lower = cp.Command?.ToLower(),
                    flags = optionNames.Where(n => cp.HasFlag(n)).ToArray(),
                    options,
                    positionals,
                    unknown_flags = cp.UnknownFlags.OrderBy(x => x, StringComparer.Ordinal).ToArray(),
                });
            }
            return rows;
        }

        static readonly IReadOnlyList<CommandParser.ArgSpec> CustomSpecs = new List<CommandParser.ArgSpec>
        {
            new CommandParser.ArgSpec() { Name = "Triple", Type = CommandParser.ArgType.Option, OptionArgCount = 3, Aliases = new[] { "-t", "--triple" } },
            new CommandParser.ArgSpec() { Name = "Pair", Type = CommandParser.ArgType.Option, OptionArgCount = 2, Aliases = new[] { "-p" } },
            new CommandParser.ArgSpec() { Name = "Flag", Type = CommandParser.ArgType.Flag, OptionArgCount = 0, Aliases = new[] { "-z", "--pair-flag" } },
        };

        // ── SceneNode ─────────────────────────────────────────────────
        static object SceneNodeCases()
        {
            var events = new List<object>();

            static string T(SceneNode node) => (node as TaggedNode)?.Tag;
            static string P(SceneNode node) => T(node?.Parent);

            string Tags(IEnumerable<SceneNode> nodes) =>
                string.Join(",", nodes.Select(n => T(n)));
            string Desc(SceneNode node) =>
                string.Join(",", node.Descendants().Select(n => T(n)));

            var root = new TaggedNode { Tag = "root" };
            var a = new TaggedNode { Tag = "a" };
            var a1 = new TaggedNode { Tag = "a1" };
            var b = new TaggedNode { Tag = "b" };
            var c = new TaggedNode { Tag = "c" };

            events.Add(new { op = "roots_parent", value = new string[] { P(root), P(a) } });
            root.Nodes.Add(a);
            root.Nodes.Add(b);
            a.Nodes.Add(a1);
            events.Add(new { op = "add", parent = P(a), desc = Desc(root) });
            events.Add(new { op = "children", of = "root", tags = Tags(root.Nodes) });

            // 두 번째 부모 → ArgumentException.
            try
            {
                b.Nodes.Add(a);
                events.Add(new { op = "add_second_parent", error = (string)null });
            }
            catch (ArgumentException ex)
            {
                events.Add(new { op = "add_second_parent", error = ex.Message });
            }

            // SetItem: 기존 자식의 부모를 해제.
            root.Nodes[1] = c;
            events.Add(new
            {
                op = "set_child",
                children = Tags(root.Nodes),
                b_parent_null = b.Parent == null,
                c_parent = P(c),
            });

            // RemoveItem: 부모만 해제, 자기 자식은 유지.
            var removed = root.Nodes[0];
            root.Nodes.RemoveAt(0);
            events.Add(new
            {
                op = "remove",
                removed = T(removed),
                removed_parent_null = removed.Parent == null,
                removed_children = Tags(removed.Nodes),
                desc = Desc(root),
            });

            // AddRange + Insert(0).
            var d = new TaggedNode { Tag = "d" };
            root.Nodes.AddRange(new SceneNode[] { a, b });
            root.Nodes.Insert(0, d);
            events.Add(new { op = "add_range_insert", tags = Tags(root.Nodes), desc = Desc(root) });

            // Clear.
            root.Nodes.Clear();
            events.Add(new
            {
                op = "clear",
                count = root.Nodes.Count,
                a_parent_null = a.Parent == null,
                b_parent_null = b.Parent == null,
                d_parent_null = d.Parent == null,
            });

            // 범위 밖.
            try
            {
                root.Nodes.RemoveAt(0);
                events.Add(new { op = "remove_oob", error = (string)null });
            }
            catch (Exception ex)
            {
                events.Add(new { op = "remove_oob", error = ex.GetType().Name });
            }

            return events;
        }

        // ── FpsCounter ────────────────────────────────────────────────
        static object FpsCases(JsonElement cases)
        {
            var rows = new List<object>();
            foreach (var item in cases.GetProperty("fps").EnumerateArray())
            {
                string mode = item.GetProperty("mode").GetString();
                long intervalMs = item.GetProperty("interval_ms").GetInt64();
                var counter = new FpsRef { UseStopwatch = mode == "stopwatch" };
                counter.CountInterval = TimeSpan.FromMilliseconds(intervalMs);

                var updates = new List<object>();
                foreach (var t in item.GetProperty("updates").EnumerateArray())
                {
                    long gameTicks = t.GetProperty("game").GetInt64();
                    long swTicks = t.GetProperty("sw").GetInt64();
                    counter.Update(TimeSpan.FromTicks(gameTicks), TimeSpan.FromTicks(swTicks));
                    updates.Add(new
                    {
                        update_per_sec_bits = DBits(counter.UpdatePerSec),
                        update_count = counter.UpdateCount,
                    });
                }

                var draws = new List<object>();
                foreach (var t in item.GetProperty("draws").EnumerateArray())
                {
                    long gameTicks = t.GetProperty("game").GetInt64();
                    long swTicks = t.GetProperty("sw").GetInt64();
                    counter.Draw(TimeSpan.FromTicks(gameTicks), TimeSpan.FromTicks(swTicks));
                    draws.Add(new
                    {
                        draw_per_sec_bits = DBits(counter.DrawPerSec),
                        draw_count = counter.DrawCount,
                    });
                }

                rows.Add(new { mode, interval_ms = intervalMs, updates, draws });
            }
            return rows;
        }

        // ── Coroutine ─────────────────────────────────────────────────
        static object CoroutineCases(JsonElement cases)
        {
            var rows = new List<object>();
            foreach (var item in cases.GetProperty("coroutine").EnumerateArray())
            {
                var script = ParseScript(item.GetProperty("script"));
                int updates = item.GetProperty("updates").GetInt32();

                var manager = new HCoroutineManager();
                var ctx = new CoroutineContext { Manager = manager };
                manager.StartCoroutine(Gen(script, ctx));

                var perUpdate = new List<object>();
                var lengths = new List<int>();
                for (int u = 0; u < updates; u++)
                {
                    ctx.Trace.Clear();
                    manager.Update();
                    perUpdate.Add(ctx.Trace.ToArray());
                    lengths.Add(manager.Count);
                }

                // 시작된 코루틴 수 (스크립트 내 start 횟수).
                rows.Add(new { name = item.GetProperty("name").GetString(), per_update = perUpdate, lengths });
            }
            return rows;
        }

        static ScriptNode ParseScript(JsonElement element)
        {
            var node = new ScriptNode();
            foreach (var step in element.GetProperty("steps").EnumerateArray())
            {
                var parsed = new StepNode
                {
                    Kind = step.GetProperty("kind").GetString(),
                };
                if (step.TryGetProperty("label", out var label)) parsed.Label = label.GetString();
                if (step.TryGetProperty("index", out var index)) parsed.Index = index.GetInt32();
                if (step.TryGetProperty("script", out var child)) parsed.Script = ParseScript(child);
                node.Steps.Add(parsed);
            }
            return node;
        }

        static IEnumerator Gen(ScriptNode node, CoroutineContext ctx)
        {
            foreach (var step in node.Steps)
            {
                switch (step.Kind)
                {
                    case "wait":
                        yield return null;
                        break;

                    case "do":
                        ctx.Trace.Add(step.Label);
                        yield return null;
                        break;

                    case "doend":
                        ctx.Trace.Add(step.Label);
                        yield break;

                    case "push":
                        yield return new HCoroutine() { Enumerator = Gen(step.Script, ctx) };
                        break;

                    case "start":
                        ctx.Started.Add(ctx.Manager.StartCoroutine(Gen(step.Script, ctx)));
                        yield return null;
                        break;

                    case "stop":
                        ctx.Manager.StopCoroutine(ctx.Started[step.Index]);
                        yield return null;
                        break;

                    default:
                        throw new InvalidDataException("unknown step: " + step.Kind);
                }
            }
        }
    }
}
#endif
