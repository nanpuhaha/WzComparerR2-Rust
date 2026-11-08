#if HAS_MAPRENDER
// 원본 `BehaviorController` 상태 머신 오라클.
//
// `BehaviorController` 는 `LifeItem`/`FootholdManager`/`IRandom`/XNA 수학
// 타입만 쓰고, 그리기(`SpriteBatch`)가 필요 없다. 그래서 macOS 에서
// 배포본 `WzComparerR2.MapRender.dll` 의 **실제 클래스**를 직접
// 인스턴스화해 상태 전이/이동 계산을 캡처할 수 있다. 이 파일은 원본
// 본문을 복사하지 않고 공개 API 만 호출하며, private 필드는 값 확인용
// 리플렉션으로만 읽는다.
//
// `IRandom` 구현은 원본 `ParticleRandom`(internal)의 전사다. 시드 고정
// `new Random(seed)` 를 쓰므로 Rust 쪽 `BehaviorRandom`(dotnet_random 기반)과
// 같은 수열을 소비한다.
#pragma warning disable CA1416
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using System.Text.Json;
using Microsoft.Xna.Framework;
using WzComparerR2.MapRender;
using WzComparerR2.MapRender.Patches2;

/// <summary>원본 `ParticleRandom` 전사 (internal 이라 하네스에서 재정의).</summary>
sealed class HarnessBehaviorRandom : IRandom
{
    public readonly Random Random;

    public HarnessBehaviorRandom(int seed)
    {
        this.Random = new Random(seed);
    }

    private double NextMinOneToOne() => this.Random.NextDouble() * 2 - 1;

    public float NextVar(float baseValue, float varRange, bool nonNegative = false)
    {
        if (varRange == 0)
        {
            return baseValue;
        }
        var val = baseValue + (float)this.NextMinOneToOne() * varRange;
        if (nonNegative && val < 0)
        {
            val = 0;
        }
        return val;
    }

    public int NextVar(int baseValue, int varRange, bool nonNegative = false)
    {
        if (varRange == 0)
        {
            return baseValue;
        }
        var val = this.Random.Next(baseValue - varRange, baseValue + varRange + 1);
        if (nonNegative && val < 0)
        {
            val = 0;
        }
        return val;
    }

    public Vector2 NextVar(Vector2 baseValue, Vector2 varRange) =>
        new Vector2(this.NextVar(baseValue.X, varRange.X), this.NextVar(baseValue.Y, varRange.Y));

    public Color NextVar(Color baseValue, Color varRange)
    {
        var b = baseValue.ToVector4();
        var v = varRange.ToVector4();
        return new Color(
            this.NextVar(b.X, v.X),
            this.NextVar(b.Y, v.Y),
            this.NextVar(b.Z, v.Z),
            this.NextVar(b.W, v.W));
    }

    public int Next(int maxValue) => this.Random.Next(maxValue);

    public bool NextPercent(float percent) => this.Random.NextDouble() < percent;
}

static class BehaviorHarness
{
    static string F(float v) => "0x" + BitConverter.SingleToInt32Bits(v).ToString("X8");

    static int I32(JsonElement e, string name, int def = 0) =>
        e.TryGetProperty(name, out var v) ? v.GetInt32() : def;

    static bool B(JsonElement e, string name, bool def = false) =>
        e.TryGetProperty(name, out var v) ? v.GetInt32() != 0 : def;

    static float F32(JsonElement e, string name, float def = 0f) =>
        e.TryGetProperty(name, out var v) ? v.GetSingle() : def;

    static int? NullableI32(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind != JsonValueKind.Null
            ? v.GetInt32()
            : (int?)null;

    static readonly BindingFlags Priv = BindingFlags.NonPublic | BindingFlags.Instance;

    static FieldInfo PrivField(string name)
    {
        var f = typeof(BehaviorController).GetField(name, Priv);
        if (f == null) throw new Exception("private field not found: " + name);
        return f;
    }

    // 상태 이름 표 (private enum 은 값만 덤프).
    static int EnumInt(object value) => Convert.ToInt32(value, CultureInfo.InvariantCulture);

    sealed class Harness
    {
        public BehaviorController Controller;
        public LifeItem Life;
        public FootholdManager Manager;
        public readonly List<object> Events = new();

        public void Attach()
        {
            Controller.StateChanged += (_, e) => Events.Add(new
            {
                type = "state",
                s_type = (int)e.StateType,
                prev = EnumInt(e.PrevState),
                prev_name = e.PrevState.ToString(),
                b = (int)e.BState,
                h = (int)e.HState,
                v = (int)e.VState,
                p = (int)e.PState,
            });
            Controller.LayerChanged += (_, e) => Events.Add(new
            {
                type = "layer",
                prev = e.PrevLayer,
                next = e.NewLayer,
            });
            Controller.MobHit += (_, _) => Events.Add(new { type = "mob_hit" });
        }

        public List<object> TakeEvents()
        {
            var copy = new List<object>(Events);
            Events.Clear();
            return copy;
        }

        public object Snapshot()
        {
            var c = Controller;
            var fState = PrivField("fState").GetValue(c);
            var flyingPhase = (TimeSpan)PrivField("flyingPhaseTime").GetValue(c);
            var flyPos = (Vector2)PrivField("fly_TargetPos").GetValue(c);
            var flyFh = (FootholdItem)PrivField("fly_TargetFoothold").GetValue(c);
            var basePos = (Vector2)PrivField("basePos").GetValue(c);
            var rest = (TimeSpan)PrivField("restTime").GetValue(c);
            var hSpeed = (float)PrivField("hSpeed").GetValue(c);
            var vSpeed = (float)PrivField("vSpeed").GetValue(c);
            var events = TakeEvents();

            return new
            {
                b = (int)c.BState,
                h = (int)c.HState,
                v = (int)c.VState,
                p = (int)c.PState,
                b_name = c.BState.ToString(),
                h_name = c.HState.ToString(),
                v_name = c.VState.ToString(),
                p_name = c.PState.ToString(),
                flip = c.FlipX,
                is_fixed = c.Fixed,
                cur_fh = c.CurFoothold,
                cur_layer_fh = c.CurLayerFoothold,
                rel = new[] { F(c.RelPos.X), F(c.RelPos.Y) },
                pos = new[] { F(c.CurPos.X), F(c.CurPos.Y) },
                int_rel = new[] { (int)c.IntRelPos.X, (int)c.IntRelPos.Y },
                int_pos = new[] { (int)c.IntCurPos.X, (int)c.IntCurPos.Y },
                base_pos = new[] { F(basePos.X), F(basePos.Y) },
                hp = (int)PrivField("hp").GetValue(c),
                attack = c.SelectedAttack,
                can_move = c.CanMove,
                can_jump = c.CanJump,
                can_fly = c.CanFly,
                can_chase = c.CanChase,
                can_attack = c.CanAttack,
                can_hit = c.CanHit,
                can_die = c.CanDie,
                force_stop = c.ForceMoveStop,
                internals = new
                {
                    f_state = (int)EnumInt(fState),
                    f_state_name = fState.ToString(),
                    flying_phase_ticks = flyingPhase.Ticks,
                    fly_target = new[] { F(flyPos.X), F(flyPos.Y) },
                    fly_target_fh = flyFh?.ID,
                    finish_fly_x = (bool)PrivField("finishFlyX").GetValue(c),
                    finish_fly_y = (bool)PrivField("finishFlyY").GetValue(c),
                    fly_dir_x = (int)PrivField("fly_ToTargetDirX").GetValue(c),
                    fly_dir_y = (int)PrivField("fly_ToTargetDirY").GetValue(c),
                    min_move_x = (int)PrivField("minMovePosX").GetValue(c),
                    max_move_x = (int)PrivField("maxMovePosX").GetValue(c),
                    speed = (int)PrivField("speed").GetValue(c),
                    fly_speed = (int)PrivField("flySpeed").GetValue(c),
                    chase_speed = (int)PrivField("chaseSpeed").GetValue(c),
                    rest_ticks = rest.Ticks,
                    h_speed = F(hSpeed),
                    v_speed = F(vSpeed),
                    has_move_target = (bool)PrivField("HasMoveTarget").GetValue(c),
                    cur_fh_group = (int)PrivField("curFootholdGroupID").GetValue(c),
                    cur_layer = (int)PrivField("curLayer").GetValue(c),
                    attack_idx = (int)PrivField("attackIdx").GetValue(c),
                    attack_type = (int)PrivField("attackType").GetValue(c),
                    inited = (int)EnumInt(PrivField("inited").GetValue(c)),
                },
                events,
            };
        }

        public object Frame(int index, double millis)
        {
            var c = Controller;
            var fState = PrivField("fState").GetValue(c);
            var rest = (TimeSpan)PrivField("restTime").GetValue(c);
            return new
            {
                i = index,
                t = F((float)millis),
                b = (int)c.BState,
                h = (int)c.HState,
                v = (int)c.VState,
                flip = c.FlipX,
                cur_fh = c.CurFoothold,
                cur_layer_fh = c.CurLayerFoothold,
                rel = new[] { F(c.RelPos.X), F(c.RelPos.Y) },
                pos = new[] { F(c.CurPos.X), F(c.CurPos.Y) },
                rest_ticks = rest.Ticks,
                h_speed = F((float)PrivField("hSpeed").GetValue(c)),
                v_speed = F((float)PrivField("vSpeed").GetValue(c)),
                f_state = (int)EnumInt(fState),
                finish_fly_x = (bool)PrivField("finishFlyX").GetValue(c),
                finish_fly_y = (bool)PrivField("finishFlyY").GetValue(c),
                has_move_target = (bool)PrivField("HasMoveTarget").GetValue(c),
            };
        }
    }

    static FootholdManager BuildFootholds(JsonElement layers, out int groupCount)
    {
        var manager = new FootholdManager();
        int groupIndex = 0;
        int layerIdx = 0;
        foreach (var layer in layers.EnumerateArray())
        {
            foreach (var group in layer.EnumerateArray())
            {
                var fhGroup = new FootholdGroup(groupIndex++);
                foreach (var e in group.EnumerateArray())
                {
                    int x1 = I32(e, "x1"), y1 = I32(e, "y1");
                    int x2 = I32(e, "x2"), y2 = I32(e, "y2");
                    var item = new FootholdItem
                    {
                        ID = I32(e, "id"),
                        X1 = x1,
                        Y1 = y1,
                        X2 = x2,
                        Y2 = y2,
                        Prev = I32(e, "prev"),
                        Next = I32(e, "next"),
                        Piece = I32(e, "piece"),
                        Vertical = x1 == x2,
                        Flat = y1 == y2,
                        Reversed = x1 > x2,
                        FootholdArea = new Rectangle(
                            Math.Min(x1, x2), Math.Min(y1, y2),
                            Math.Abs(x2 - x1), Math.Abs(y2 - y1)),
                        LayerLevel = layerIdx,
                    };
                    fhGroup.Add(item);
                }
                manager.Add(fhGroup, layerIdx);
            }
            layerIdx++;
        }
        manager.Build();
        groupCount = groupIndex;
        return manager;
    }

    static LifeItem BuildLife(JsonElement e) => new LifeItem
    {
        ID = I32(e, "id"),
        X = I32(e, "x"),
        Y = I32(e, "y"),
        Cy = I32(e, "cy"),
        Flip = B(e, "flip"),
        Fh = I32(e, "fh"),
        Rx0 = NullableI32(e, "rx0"),
        Rx1 = NullableI32(e, "rx1"),
        Index = I32(e, "index"),
    };

    static Harness Create(JsonElement e, out int seed)
    {
        seed = e.GetProperty("seed").GetInt32();
        var h = new Harness();
        h.Manager = BuildFootholds(e.GetProperty("layers"), out _);
        h.Life = BuildLife(e.GetProperty("life"));
        bool movement = !e.TryGetProperty("movement_enabled", out var mv) || mv.GetInt32() != 0;
        bool summoned = e.TryGetProperty("summoned", out var sm) && sm.GetInt32() != 0;
        bool regenMotion = !e.TryGetProperty("play_regen_motion", out var pr) || pr.GetInt32() != 0;
        h.Controller = new BehaviorController(h.Life, h.Manager, movement, summoned, regenMotion);
        h.Attach();
        h.Controller.InitRandom(new HarnessBehaviorRandom(seed));
        var anims = new List<string>();
        foreach (var a in e.GetProperty("animations").EnumerateArray()) anims.Add(a.GetString());
        h.Controller.SetAnimationList(anims.AsReadOnly());
        var speed = e.GetProperty("speed");
        h.Controller.SetSpeed(speed[0].GetInt32(), speed[1].GetInt32(), speed[2].GetInt32());
        // 원본 `MapData.PreloadResource` 는 fly 애니메이션이 없어도 항상
        // `InitFlyState()` 를 호출한다 (내부에서 `CanFly` 로 분기). 이 호출이
        // 없으면 `inited != All` 이라 `Update` 가 아무것도 하지 않는다.
        h.Controller.InitFlyState();
        return h;
    }

    static void HandleOp(Harness h, string op, JsonElement e, out object result)
    {
        var c = h.Controller;
        result = null;
        switch (op)
        {
            case "reset": c.Reset(); break;
            case "set_regen": c.SetRegen(); break;
            case "set_idle": c.SetBaseIdle(); break;
            case "set_hit": c.SetHit(); break;
            case "set_died": c.SetDied(I32(e, "block") != 0); break;
            case "set_attack": c.SetAttack(); break;
            case "set_chase": c.SetChase(); break;
            case "recover_hit": c.RecoverHit(); break;
            case "recover_died": c.RecoverDied(); break;
            case "end_attack": c.EndAttack(); break;
            case "end_regen": c.EndRegen(); break;
            case "do_damage":
                c.DoDamage(e.TryGetProperty("value", out var dv) ? dv.GetInt32() : (int?)null);
                break;
            case "decide_die":
                result = new { returned = c.DecideDie() };
                break;
            case "decide_attack":
                result = new { returned = c.DecideAttack() };
                break;
            case "enable_movement": c.EnableMovement(I32(e, "value") != 0); break;
            case "set_fixed": c.Fixed = I32(e, "value") != 0; break;
            default: throw new Exception("unknown op " + op);
        }
    }

    static object DumpCase(JsonElement e)
    {
        var h = Create(e, out int seed);
        var c = h.Controller;

        var steps = new List<object>();
        steps.Add(new { name = "setup", snap = h.Snapshot() });

        int frameCursor = 0;
        double millis = 0;
        foreach (var step in e.GetProperty("script").EnumerateArray())
        {
            string op = step.GetProperty("op").GetString();
            if (op == "run")
            {
                int frames = I32(step, "frames");
                int dtMs = I32(step, "dt_ms", 33);
                var rows = new List<object>();
                var ev = new List<object>(h.TakeEvents());
                for (int i = 0; i < frames; i++)
                {
                    c.Update(TimeSpan.FromMilliseconds(dtMs));
                    millis += dtMs;
                    rows.Add(h.Frame(frameCursor++, millis));
                    foreach (var x in h.TakeEvents()) ev.Add(x);
                }
                steps.Add(new { name = op, frames = rows, events = ev });
            }
            else if (op == "probe")
            {
                var pos = step.GetProperty("pos");
                bool result = c.HasPossibleFoothold(
                    new Vector2(pos[0].GetSingle(), pos[1].GetSingle()),
                    I32(step, "dir"),
                    I32(step, "limit_x"),
                    I32(step, "min_limit_y"),
                    I32(step, "max_limit_y"),
                    F32(step, "start_v_speed"),
                    I32(step, "same_group") != 0);
                steps.Add(new
                {
                    name = op,
                    probe = new
                    {
                        pos = new[] { F(pos[0].GetSingle()), F(pos[1].GetSingle()) },
                        dir = I32(step, "dir"),
                        limit_x = I32(step, "limit_x"),
                        min_limit_y = I32(step, "min_limit_y"),
                        max_limit_y = I32(step, "max_limit_y"),
                        start_v_speed = F(F32(step, "start_v_speed")),
                        same_group = I32(step, "same_group") != 0,
                        result,
                    },
                    events = h.TakeEvents(),
                });
            }
            else
            {
                HandleOp(h, op, step, out var result);
                steps.Add(new { name = op, result, snap = h.Snapshot() });
            }
        }

        return new
        {
            name = e.GetProperty("name").GetString(),
            seed,
            steps,
        };
    }

    public static void Run(string[] args)
    {
        string input = args[1];
        string output = args[2];
        var root = JsonDocument.Parse(System.IO.File.ReadAllText(input)).RootElement;
        var cases = new List<object>();
        foreach (var e in root.GetProperty("cases").EnumerateArray()) cases.Add(DumpCase(e));
        var payload = new { cases };
        System.IO.File.WriteAllText(
            output,
            JsonSerializer.Serialize(payload, new JsonSerializerOptions { WriteIndented = false }));
        Console.WriteLine($"behavior cases={cases.Count} -> {output}");
    }
}
#endif
