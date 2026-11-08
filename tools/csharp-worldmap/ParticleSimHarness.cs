#if HAS_MAPRENDER
// 원본 MapRender 파티클 시뮬레이션 오라클.
//
// 배포본 `WzComparerR2.MapRender.dll` 의 `Particles.ParticleSystem` /
// `ParticleEmitter` 를 **직접** 인스턴스화한다. 이 클래스들은 XNA 수학 타입만
// 쓰고 그리기(`Draw`)에서만 `SpriteBatch` 가 필요하므로, macOS 에서도
// `MonoGame.Framework.dll` 참조만으로 생성/적분/회수 경로를 실행할 수 있다.
//
// `IRandom` 구현은 원본 `ParticleRandom`(internal)을 그대로 옮긴 것이다.
// `ParticleRandom` 자체는 internal 이라 하네스에서 직접 만들 수 없다.

#pragma warning disable CA1416
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using System.Text.Json;
using Microsoft.Xna.Framework;
using WzComparerR2.MapRender;
using WzComparerR2.MapRender.Particles;

/// <summary>원본 `ParticleRandom` 의 전사(transcription).</summary>
sealed class HarnessParticleRandom : IRandom
{
    public readonly Random Random;

    public HarnessParticleRandom(int seed)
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

static class ParticleSimHarness
{
    static string F(float v) => "0x" + BitConverter.SingleToInt32Bits(v).ToString("X8");
    static string D(double v) => "0x" + BitConverter.DoubleToInt64Bits(v).ToString("X16");

    static float F32(JsonElement e, string name, float def = 0f) =>
        e.TryGetProperty(name, out var v) ? v.GetSingle() : def;

    static int I32(JsonElement e, string name, int def = 0) =>
        e.TryGetProperty(name, out var v) ? v.GetInt32() : def;

    static bool B(JsonElement e, string name, bool def = false) =>
        e.TryGetProperty(name, out var v) ? v.GetInt32() != 0 : def;

    static Color DescColor(JsonElement e, string name)
    {
        if (!e.TryGetProperty(name, out var v))
        {
            return new Color();
        }
        uint packed = v.GetUInt32();
        return new Color(
            (byte)((packed >> 16) & 0xFF),
            (byte)((packed >> 8) & 0xFF),
            (byte)(packed & 0xFF),
            (byte)((packed >> 24) & 0xFF));
    }

    static ParticleDesc LoadDesc(JsonElement e)
    {
        var desc = new ParticleDesc
        {
            Name = e.TryGetProperty("name", out var n) ? n.GetString() : "case",
            TotalParticle = I32(e, "total_particle"),
            Angle = F32(e, "angle"),
            AngleVar = F32(e, "angle_var"),
            Duration = F32(e, "duration"),
            BlendFuncSrc = (ParticleBlendFunc)I32(e, "blend_func_src"),
            BlendFuncDst = (ParticleBlendFunc)I32(e, "blend_func_dst"),
            StartColor = DescColor(e, "start_color"),
            StartColorVar = DescColor(e, "start_color_var"),
            EndColor = DescColor(e, "end_color"),
            EndColorVar = DescColor(e, "end_color_var"),
            MiddlePoint0 = I32(e, "middle_point0"),
            MiddlePointAlpha0 = I32(e, "middle_point_alpha0"),
            MiddlePoint1 = I32(e, "middle_point1"),
            MiddlePointAlpha1 = I32(e, "middle_point_alpha1"),
            StartSize = F32(e, "start_size"),
            StartSizeVar = F32(e, "start_size_var"),
            EndSize = F32(e, "end_size"),
            EndSizeVar = F32(e, "end_size_var"),
            PosX = F32(e, "pos_x"),
            PosY = F32(e, "pos_y"),
            PosVarX = F32(e, "pos_var_x"),
            PosVarY = F32(e, "pos_var_y"),
            StartSpin = F32(e, "start_spin"),
            StartSpinVar = F32(e, "start_spin_var"),
            EndSpin = F32(e, "end_spin"),
            EndSpinVar = F32(e, "end_spin_var"),
            Life = F32(e, "life"),
            LifeVar = F32(e, "life_var"),
            OpacityModifyRGB = B(e, "opacity_modify_rgb"),
            PositionType = I32(e, "position_type"),
        };
        if (e.TryGetProperty("gravity", out var g) && g.ValueKind != JsonValueKind.Null)
        {
            desc.Gravity = new ParticleGravityDesc
            {
                X = F32(g, "x"),
                Y = F32(g, "y"),
                Speed = F32(g, "speed"),
                SpeedVar = F32(g, "speed_var"),
                RadialAccel = F32(g, "radial_accel"),
                RadialAccelVar = F32(g, "radial_accel_var"),
                TangentialAccel = F32(g, "tangential_accel"),
                TangentialAccelVar = F32(g, "tangential_accel_var"),
                RotationIsDir = B(g, "rotation_is_dir"),
            };
        }
        if (e.TryGetProperty("radius", out var r) && r.ValueKind != JsonValueKind.Null)
        {
            desc.Radius = new ParticleRadiusDesc
            {
                StartRadius = F32(r, "start_radius"),
                StartRadiusVar = F32(r, "start_radius_var"),
                EndRadius = F32(r, "end_radius"),
                EndRadiusVar = F32(r, "end_radius_var"),
                RotatePerSecond = F32(r, "rotate_per_second"),
                RotatePerSecondVar = F32(r, "rotate_per_second_var"),
            };
        }
        return desc;
    }

    static void ApplyEmitterOverrides(ParticleSystem ps, JsonElement e)
    {
        var em = ps.Emitter;
        foreach (var p in e.EnumerateObject())
        {
            switch (p.Name)
            {
                case "angle": em.Angle = p.Value.GetSingle(); break;
                case "angle_var": em.AngleVar = p.Value.GetSingle(); break;
                case "speed": em.Speed = p.Value.GetSingle(); break;
                case "speed_var": em.SpeedVar = p.Value.GetSingle(); break;
                case "start_radius": em.StartRadius = p.Value.GetSingle(); break;
                case "start_radius_var": em.StartRadiusVar = p.Value.GetSingle(); break;
                case "end_radius": em.EndRadius = p.Value.GetSingle(); break;
                case "end_radius_var": em.EndRadiusVar = p.Value.GetSingle(); break;
                case "rotate_per_second": em.RotatePerSecond = p.Value.GetSingle(); break;
                case "rotate_per_second_var": em.RotatePerSecondVar = p.Value.GetSingle(); break;
                case "emission_rate": em.EmissionRate = p.Value.GetSingle(); break;
                case "life": em.Life = p.Value.GetSingle(); break;
                case "life_var": em.LifeVar = p.Value.GetSingle(); break;
                case "radial_accel": em.RadialAccel = p.Value.GetSingle(); break;
                case "radial_accel_var": em.RadialAccelVar = p.Value.GetSingle(); break;
                case "tangential_accel": em.TangentialAccel = p.Value.GetSingle(); break;
                case "tangential_accel_var": em.TangentialAccelVar = p.Value.GetSingle(); break;
                case "rotation_is_dir": em.RotationIsDir = p.Value.GetInt32() != 0; break;
                default: throw new Exception("unknown emitter override " + p.Name);
            }
        }
    }

    static void DumpRandom(List<object> seeds, JsonElement e)
    {
        int seed = e.GetProperty("seed").GetInt32();
        int count = I32(e, "next_double", 0);
        var doubles = new List<string>();
        if (count > 0)
        {
            var r = new Random(seed);
            for (int i = 0; i < count; i++) doubles.Add(D(r.NextDouble()));
        }
        var nexts = new List<object>();
        if (e.TryGetProperty("next", out var nextArr))
        {
            foreach (var spec in nextArr.EnumerateArray())
            {
                int max = spec[0].GetInt32();
                int n = spec[1].GetInt32();
                var r = new Random(seed);
                var values = new List<int>();
                for (int i = 0; i < n; i++) values.Add(r.Next(max));
                nexts.Add(new { max, values });
            }
        }
        var ranges = new List<object>();
        if (e.TryGetProperty("ranges", out var rangeArr))
        {
            foreach (var spec in rangeArr.EnumerateArray())
            {
                int min = spec[0].GetInt32();
                int max = spec[1].GetInt32();
                int n = spec[2].GetInt32();
                var r = new Random(seed);
                var values = new List<int>();
                for (int i = 0; i < n; i++) values.Add(r.Next(min, max));
                ranges.Add(new { min, max, values });
            }
        }
        // ParticleRandom.NextVar(float) 시퀀스: (base, var, nonNegative, count).
        var vars = new List<object>();
        if (e.TryGetProperty("vars", out var varArr))
        {
            var r = new HarnessParticleRandom(seed);
            foreach (var spec in varArr.EnumerateArray())
            {
                float b = spec[0].GetSingle();
                float v = spec[1].GetSingle();
                bool nn = spec[2].GetInt32() != 0;
                int n = spec[3].GetInt32();
                var values = new List<string>();
                for (int i = 0; i < n; i++) values.Add(F(r.NextVar(b, v, nn)));
                vars.Add(new { b = F(b), v = F(v), nn, values });
            }
        }
        seeds.Add(new { seed, next_double = doubles, next = nexts, ranges, vars });
    }

    static MethodInfo FindMethod(Type t, string name, params Type[] args)
    {
        foreach (var m in t.GetMethods(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance))
        {
            if (m.Name != name) continue;
            var ps = m.GetParameters();
            if (ps.Length != args.Length) continue;
            bool ok = true;
            for (int i = 0; i < ps.Length; i++)
                if (ps[i].ParameterType != args[i]) { ok = false; break; }
            if (ok) return m;
        }
        throw new Exception($"method {name} not found on {t}");
    }

    static void DumpCase(List<object> cases, JsonElement e)
    {
        string name = e.GetProperty("name").GetString();
        int seed = e.GetProperty("seed").GetInt32();
        double dt = e.GetProperty("dt").GetDouble();
        int frames = e.GetProperty("frames").GetInt32();

        var desc = LoadDesc(e.GetProperty("desc"));
        var ps = new ParticleSystem(new HarnessParticleRandom(seed));
        ps.LoadDescription(desc);
        if (e.TryGetProperty("emitter", out var ov) && ov.ValueKind != JsonValueKind.Null)
        {
            ApplyEmitterOverrides(ps, ov);
        }

        var groups = new List<ParticleGroup>();
        if (e.TryGetProperty("groups", out var garr) && garr.ValueKind == JsonValueKind.Array)
        {
            int gi = 0;
            foreach (var gp in garr.EnumerateArray())
            {
                var group = ps.CreateGroup(gi.ToString(CultureInfo.InvariantCulture));
                group.Position = new Vector2(gp[0].GetSingle(), gp[1].GetSingle());
                group.Active();
                ps.Groups.Add(group);
                groups.Add(group);
                gi++;
            }
        }
        else
        {
            var group = ps.CreateGroup("0");
            group.Active();
            ps.Groups.Add(group);
            groups.Add(group);
        }

        var elapsed = TimeSpan.FromSeconds(dt);
        var lerpColor = FindMethod(typeof(ParticleSystem), "Lerp", typeof(Color), typeof(Color), typeof(float));
        var calcAlpha = FindMethod(typeof(ParticleSystem), "CalcAlphaFromPoints", typeof(Particle));
        var alphaField = typeof(ParticleSystem).GetField("alphaPoints", BindingFlags.NonPublic | BindingFlags.Instance);
        bool hasAlpha = alphaField != null && ((Array)alphaField.GetValue(ps)).Length > 0;

        var frameRows = new List<object>();
        for (int f = 0; f < frames; f++)
        {
            ps.Update(elapsed);
            var groupRows = new List<object>();
            foreach (var group in groups)
            {
                var particleRows = new List<object>();
                foreach (var p in group.Particles)
                {
                    var drawColor = (Color)lerpColor.Invoke(ps, new object[] { p.StartColor, p.EndColor, p.NormalizedTime });
                    if (hasAlpha)
                    {
                        drawColor.A = (byte)(int)calcAlpha.Invoke(ps, new object[] { p });
                    }
                    if (ps.OpacityModifyRGB && drawColor.R == 0 && drawColor.G == 0 && drawColor.B == 0)
                    {
                        drawColor.R = drawColor.G = drawColor.B = drawColor.A;
                    }
                    float drawSize = MathHelper.Lerp(p.StartSize, p.EndSize, p.NormalizedTime);
                    float drawRotation = MathHelper.ToRadians(MathHelper.Lerp(p.StartSpin, p.EndSpin, p.NormalizedTime));
                    particleRows.Add(new
                    {
                        pos = new[] { F(p.Pos.X), F(p.Pos.Y) },
                        dir = new[] { F(p.Dir.X), F(p.Dir.Y) },
                        angle = F(p.Angle),
                        start_color = new[] { (int)p.StartColor.R, p.StartColor.G, p.StartColor.B, p.StartColor.A },
                        end_color = new[] { (int)p.EndColor.R, p.EndColor.G, p.EndColor.B, p.EndColor.A },
                        start_size = F(p.StartSize),
                        end_size = F(p.EndSize),
                        start_spin = F(p.StartSpin),
                        end_spin = F(p.EndSpin),
                        life = F(p.Life),
                        time = F(p.Time),
                        normalized_time = F(p.NormalizedTime),
                        radial_acc = F(p.RadialAcc),
                        tangential_acc = F(p.TangentialAcc),
                        start_radius = F(p.StartRadius),
                        end_radius = F(p.EndRadius),
                        rotate_per_second = F(p.RotatePerSecond),
                        draw = new
                        {
                            color = new[] { (int)drawColor.R, drawColor.G, drawColor.B, drawColor.A },
                            size = F(drawSize),
                            rotation = F(drawRotation),
                        },
                    });
                }
                groupRows.Add(new
                {
                    time = F(group.Time),
                    active = group.IsActive,
                    count = group.Particles.Count,
                    particles = particleRows,
                });
            }
            frameRows.Add(groupRows);
        }

        cases.Add(new
        {
            name,
            seed,
            ticks = elapsed.Ticks,
            frame_time = F((float)elapsed.TotalSeconds),
            particle_count = ps.ParticleCount,
            duration = F(ps.Duration),
            gravity = new[] { F(ps.Gravity.X), F(ps.Gravity.Y) },
            emission_rate = F(ps.Emitter.EmissionRate),
            frames = frameRows,
        });
    }

    public static void Run(string[] args)
    {
        string input = args[1];
        string output = args[2];
        var root = JsonDocument.Parse(System.IO.File.ReadAllText(input)).RootElement;

        var randomRows = new List<object>();
        if (root.TryGetProperty("random", out var rand) && rand.ValueKind == JsonValueKind.Array)
        {
            foreach (var e in rand.EnumerateArray()) DumpRandom(randomRows, e);
        }
        var caseRows = new List<object>();
        if (root.TryGetProperty("cases", out var cs) && cs.ValueKind == JsonValueKind.Array)
        {
            foreach (var e in cs.EnumerateArray()) DumpCase(caseRows, e);
        }

        var payload = new { random = randomRows, cases = caseRows };
        System.IO.File.WriteAllText(
            output,
            JsonSerializer.Serialize(payload, new JsonSerializerOptions { WriteIndented = false }));
        Console.WriteLine($"random={randomRows.Count} cases={caseRows.Count} -> {output}");
    }
}
#endif
