// MapRender 카메라/수학/가시성/애니메이션/배경 계산 검증용 C# 참조 구현.
//
// 원본 `WzComparerR2.MapRender` 어셈블리는 `Microsoft.Xna.Framework` +
// `GraphicsDeviceManager` 가 있어야 타입이 로드되고, `Camera` 생성자는
// 실제 그래픽 디바이스를 요구한다. 그래서 이 파일은
//
// - `MathHelper2.cs`        → **원본 소스를 그대로** 복사 (XNA `Vector2`/
//                             `Matrix`/`Color` 는 MonoGame 구현을 그대로 쓴다)
// - `Camera.cs`             → `graphics.PreferredBackBufferWidth/Height` 만
//                             `int width/height` 로 바꾸고 나머지 본문은 동일
// - `PatchVisibility.cs`    → 본문 그대로
// - `RenderAnimate`/`RenderPatch.UpdateCurrentFrameIndex` → 본문 그대로
// - `BackItem.GetBackTileMode` + `GetMeshBack` 좌표/타일 블록 → 본문 그대로
//
// 로 구성한 참조 구현이다. MonoGame 3.8.2.1105 의 순수 수학 타입은 macOS에서
// 정상 동작함을 확인했고(원본도 같은 DLL 을 쓴다), 여기서 나온 값과 Rust
// `crates/wz-db` 구현이 bit-exact 로 일치하는지 비교한다.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using Microsoft.Xna.Framework;

namespace MapMathRef
{
    // ── 원본 MathHelper2.cs (본문 그대로) ──────────────────────────────
    public static class MathHelper2
    {
        public static Vector2 Round(Vector2 vector2)
        {
            var rounding = MidpointRounding.AwayFromZero;
            return new Vector2((float)Math.Round(vector2.X, rounding), (float)Math.Round(vector2.Y, rounding));
        }

        public static Rectangle Transform(Rectangle rectangle, Matrix matrix)
        {
            Vector2 lt = new Vector2(rectangle.Left, rectangle.Top);
            Vector2 rb = new Vector2(rectangle.Right, rectangle.Bottom);
            Vector2.Transform(ref lt, ref matrix, out lt);
            Vector2.Transform(ref rb, ref matrix, out rb);
            return new Rectangle((int)lt.X, (int)lt.Y, (int)(rb.X - lt.X), (int)(rb.Y - lt.Y));
        }

        public static float Max(params float[] values)
        {
            if (values != null && values.Length > 0)
            {
                float maxValue = values[0];
                for (int i = 1; i < values.Length; i++)
                {
                    maxValue = Math.Max(maxValue, values[i]);
                }
                return maxValue;
            }
            else
            {
                return 0;
            }
        }

        public static float Min(params float[] values)
        {
            if (values != null && values.Length > 0)
            {
                float minValue = values[0];
                for (int i = 1; i < values.Length; i++)
                {
                    minValue = Math.Min(minValue, values[i]);
                }
                return minValue;
            }
            else
            {
                return 0;
            }
        }

        public static Color Lerp(Color[] colors, float amount)
        {
            if (colors == null || colors.Length <= 0)
            {
                return Color.Transparent;
            }
            if (colors.Length == 1)
            {
                return colors[0];
            }
            amount = amount % (colors.Length - 1);
            int index = (int)amount;
            amount = amount - index;
            return new Color(
                (byte)MathHelper.Lerp(colors[index].R, colors[index + 1].R, amount),
                (byte)MathHelper.Lerp(colors[index].G, colors[index + 1].G, amount),
                (byte)MathHelper.Lerp(colors[index].B, colors[index + 1].B, amount),
                (byte)MathHelper.Lerp(colors[index].A, colors[index + 1].A, amount)
                );
        }

        public static Color HSVtoColor(float hue, float saturation, float value)
        {
            Vector3 color = Vector3.Zero;
            if (saturation == 0)
            {
                color = new Vector3(value);
            }
            else
            {
                hue /= 60;
                var i = (int)hue;
                var f = hue - i;
                var a = value * (1 - saturation);
                var b = value * (1 - saturation * f);
                var c = value * (1 - saturation * (1 - f));
                switch (i)
                {
                    case 0: color = new Vector3(value, c, a); break;
                    case 1: color = new Vector3(b, value, a); break;
                    case 2: color = new Vector3(a, value, c); break;
                    case 3: color = new Vector3(a, b, value); break;
                    case 4: color = new Vector3(c, a, value); break;
                    case 5: color = new Vector3(value, a, b); break;
                }
            }
            return new Color(color);
        }
    }

    // ── 원본 Camera.cs (graphics → int width/height) ───────────────────
    public class CameraRef
    {
        public int Width { get; set; }
        public int Height { get; set; }
        public Vector2 Center { get; set; }
        public Rectangle WorldRect { get; set; }
        public bool UseWorldRect { get; set; }
        public int ZoomLevel { get; set; }
        public bool AdjustRectEnabled { get; set; } = true;

        public Rectangle ClipRect
        {
            get
            {
                if (UseWorldRect)
                    return WorldRect;
                else
                    return new Rectangle((int)Center.X - Width / 2, (int)Center.Y - Height / 2, Width, Height);
            }
        }

        public Rectangle ScaledClipRect
        {
            get
            {
                var rect = this.ClipRect;
                return new Rectangle((int)(rect.X / Scale), (int)(rect.Y / Scale), (int)(rect.Width / Scale), (int)(rect.Height / Scale));
            }
        }

        public Vector2 Origin
        {
            get
            {
                Rectangle rect = ClipRect;
                return new Vector2(rect.X, rect.Y);
            }
        }

        public float Scale
        {
            get { return (float)Math.Pow(1.1, ZoomLevel); }
        }

        public void AdjustToWorldRect()
        {
            if (this.UseWorldRect)
                return;

            if (!this.AdjustRectEnabled)
                return;

            if (this.Width > WorldRect.Width * Scale)
            {
                this.Center = new Vector2(WorldRect.Center.X * Scale, this.Center.Y);
            }
            else
            {
                this.Center = new Vector2(MathHelper.Clamp(this.Center.X,
                    WorldRect.Left * Scale + this.Width / 2,
                    WorldRect.Right * Scale - this.Width / 2), this.Center.Y);
            }

            if (this.Height > WorldRect.Height * Scale)
            {
                this.Center = new Vector2(this.Center.X, WorldRect.Center.Y * Scale);
            }
            else
            {
                this.Center = new Vector2(this.Center.X, MathHelper.Clamp(this.Center.Y,
                    WorldRect.Top * Scale + this.Height / 2,
                    WorldRect.Bottom * Scale - this.Height / 2));
            }
        }

        public static Rectangle MeasureDrawingRect(int width, int height, Vector2 position, Vector2 origin, bool flipX)
        {
            Rectangle drawingRect;
            drawingRect.Width = width;
            drawingRect.Height = height;
            if (flipX)
            {
                drawingRect.X = (int)(position.X + origin.X - width);
                drawingRect.Y = (int)(position.Y - origin.Y);
            }
            else
            {
                drawingRect.X = (int)(position.X - origin.X);
                drawingRect.Y = (int)(position.Y - origin.Y);
            }
            return drawingRect;
        }

        public bool CheckSpriteVisible(int width, int height, Vector2 position, Vector2 origin, bool flipX, out Rectangle drawingRect)
        {
            drawingRect = MeasureDrawingRect(width, height, position, origin, flipX);
            return this.ClipRect.Intersects(drawingRect);
        }

        public Point CameraToWorld(Point cameraPoint)
        {
            cameraPoint.X += this.ClipRect.X;
            cameraPoint.Y += this.ClipRect.Y;
            cameraPoint = DivideByScale(cameraPoint);
            return cameraPoint;
        }

        public Point DivideByScale(Point cameraPoint)
        {
            cameraPoint.X = (int)(cameraPoint.X / this.Scale);
            cameraPoint.Y = (int)(cameraPoint.Y / this.Scale);
            return cameraPoint;
        }
    }

    // ── 원본 Patches/RenderObjectType.cs ───────────────────────────────
    public enum RenderObjectType
    {
        Back = 1,
        Reactor,
        Obj,
        Tile,
        Npc,
        Mob,
        Foothold,
        LadderRope,
        Portal,
        Front,
        NpcName,
        MobName,
        Effect,
    }

    // ── 원본 PatchVisibility.cs (본문 그대로) ──────────────────────────
    public class PatchVisibilityRef
    {
        public PatchVisibilityRef()
        {
            this.dictVisible = new Dictionary<RenderObjectType, bool>();
            this.tagsVisible = new SortedDictionary<string, bool>();
            this.questVisible = new Dictionary<int, int>();
            this.questexVisible = new Dictionary<Tuple<int, string>, int>();
            foreach (RenderObjectType type in Enum.GetValues(typeof(RenderObjectType)))
            {
                this.dictVisible[type] = true;
            }
            this.PortalInEditMode = false;
            this.DefaultTagVisible = true;
            this.IlluminantClusterVisible = true;
            this.SpringPortalPathVisible = true;
            this.PortalRangeVisible = true;
            this.ObstacleAreaVisible = true;
            this.MobHitboxVisible = true;
            this.CaptureRectVisible = true;
        }

        public bool SkyWhaleVisible { get; set; }
        public bool IlluminantClusterPathVisible { get; set; }
        public bool SpringPortalPathVisible { get; set; }
        public bool PortalRangeVisible { get; set; }
        public bool ObstacleAreaVisible { get; set; }
        public bool MobHitboxVisible { get; set; }
        public bool CaptureRectVisible { get; set; }
        public bool PortalInEditMode { get; set; }
        public bool IlluminantClusterVisible { get; set; }
        public bool DefaultTagVisible { get; set; }

        public IReadOnlyDictionary<string, bool> TagsVisible
        {
            get { return this.tagsVisible; }
        }

        private Dictionary<RenderObjectType, bool> dictVisible;
        private SortedDictionary<string, bool> tagsVisible;
        private Dictionary<int, int> questVisible;
        private Dictionary<Tuple<int, string>, int> questexVisible;

        public bool IsVisible(RenderObjectType type)
        {
            bool visible;
            dictVisible.TryGetValue(type, out visible);
            return visible;
        }

        public bool IsTagVisible(string tag)
        {
            return this.tagsVisible.TryGetValue(tag, out var isVisible) ? isVisible : this.DefaultTagVisible;
        }

        public void SetTagVisible(string tag, bool isVisible)
        {
            this.tagsVisible[tag] = isVisible;
        }

        public void ResetTagVisible()
        {
            this.tagsVisible.Clear();
        }

        public void ResetTagVisible(string[] tags)
        {
            foreach (var tag in tags)
            {
                this.tagsVisible.Remove(tag);
            }
        }

        public void SetVisible(RenderObjectType type, bool visible)
        {
            this.dictVisible[type] = visible;
        }

        public bool IsQuestVisible(int questID, int questState)
        {
            int visible;
            if (!this.questVisible.TryGetValue(questID, out visible))
            {
                return true;
            }
            return visible == -1 || visible == questState;
        }

        public bool IsQuestVisibleExact(int questID, int questState)
        {
            int visible;
            if (!this.questVisible.TryGetValue(questID, out visible))
            {
                return false;
            }
            return visible == questState;
        }

        public void SetQuestVisible(int questID, int questState)
        {
            this.questVisible[questID] = questState;
        }

        public bool IsQuestVisible(int questID, string qkey, int questState)
        {
            int visible;
            if (!this.questexVisible.TryGetValue(new Tuple<int, string>(questID, qkey), out visible))
            {
                return true;
            }
            return visible == -1 || visible == questState;
        }

        public bool IsQuestVisibleExact(int questID, string qkey, int questState)
        {
            int visible;
            if (!this.questexVisible.TryGetValue(new Tuple<int, string>(questID, qkey), out visible))
            {
                return false;
            }
            return visible == questState;
        }

        public void SetQuestVisible(int questID, string qkey, int questState)
        {
            this.questexVisible[new Tuple<int, string>(questID, qkey)] = questState;
        }
    }

    // ── 원본 RenderAnimate.cs + RenderPatch.UpdateCurrentFrameIndex ────
    public class RenderAnimateRef
    {
        public RenderAnimateRef(int[] delays)
        {
            this.delays = delays;
            UpdateTimeLine();
        }

        int[] delays;
        public int Repeat { get; set; }
        public int[] TimeLine { get; private set; }

        public int Length
        {
            get { return delays == null ? -1 : delays.Length; }
        }

        private void UpdateTimeLine()
        {
            if (this.delays == null || this.delays.Length == 0)
            {
                TimeLine = new int[] { 0 };
                return;
            }
            if (this.TimeLine == null || (this.TimeLine.Length != this.delays.Length + 1))
            {
                this.TimeLine = new int[this.delays.Length + 1];
            }
            for (int i = 0; i < this.delays.Length; i++)
            {
                this.TimeLine[i + 1] = this.TimeLine[i] + this.delays[i];
            }
        }

        public int UpdateCurrentFrameIndex(TimeSpan totalTime, out float framePlayed)
        {
            return UpdateCurrentFrameIndex(totalTime, TimeSpan.Zero, out framePlayed);
        }

        // `RenderPatch.UpdateCurrentFrameIndex(TimeSpan totalTime, out float)` 본문.
        // `playStateChangedTime` 을 인자로 뺀 것 말고는 동일하다.
        public int UpdateCurrentFrameIndex(TimeSpan totalTime, TimeSpan playStateChangedTime, out float framePlayed)
        {
            framePlayed = 0f;
            if (this.delays == null || this.delays.Length == 0)
            {
                return -1;
            }
            int[] timeLine = this.TimeLine;
            if (timeLine[timeLine.Length - 1] <= 0)
            {
                return 0;
            }

            double ms = (totalTime.TotalMilliseconds - playStateChangedTime.TotalMilliseconds);
            int startTimeLine = 1;
            if (this.Repeat <= 0 || this.Repeat >= this.delays.Length) //使用全帧绘制
            {
                ms %= timeLine[timeLine.Length - 1];
            }
            else
            {
                if (ms < timeLine[timeLine.Length - 1]) //首次绘制
                {
                    ms %= timeLine[timeLine.Length - 1];
                }
                else //循环段
                {
                    startTimeLine = this.Repeat + 1;
                    ms -= timeLine[timeLine.Length - 1];
                    int newDelay = timeLine[timeLine.Length - 1] - timeLine[this.Repeat];
                    if (newDelay <= 0)
                        return this.Repeat;
                    ms = ms % newDelay + timeLine[this.Repeat];
                }
            }

            for (int i = startTimeLine; i < timeLine.Length; i++)
            {
                if (ms < timeLine[i])
                {
                    framePlayed = (float)((ms - timeLine[i - 1]) / (timeLine[i] - timeLine[i - 1]));
                    return i - 1;
                }
            }
            return this.Repeat;
        }
    }

    // ── 원본 TileMode.cs + BackItem.GetBackTileMode + GetMeshBack ──────
    [Flags]
    public enum TileMode
    {
        None = 0,
        Horizontal = 1,
        Vertical = 2,
        BothTile = Horizontal | Vertical,
        ScrollHorizontal = 4,
        ScrollVertical = 8
    }

    public class BackRef
    {
        public int X, Y, Cx, Cy, Rx, Ry;
        public bool W;
        public int Wx, Wy;
        public int? FlowX, FlowY;
        public TileMode TileMode;
        public bool Flip;
        /// `BackItem.View.Time` (ms).
        public int Time;
        /// `BackItem.View.Bounds` (스프라이트 크기).
        public Rectangle Bounds;

        public static TileMode GetBackTileMode(int type)
        {
            switch (type)
            {
                case 0: return TileMode.None;
                case 1: return TileMode.Horizontal;
                case 2: return TileMode.Vertical;
                case 3: return TileMode.BothTile;
                case 4: return TileMode.Horizontal | TileMode.ScrollHorizontal;
                case 5: return TileMode.Vertical | TileMode.ScrollVertical;
                case 6: return TileMode.BothTile | TileMode.ScrollHorizontal;
                case 7: return TileMode.BothTile | TileMode.ScrollVertical;
                default: return TileMode.None;
            }
        }

        /// `GetMeshBack` 의 좌표 계산 블록 (mesh 생성 제외).
        public (int cx, int cy, Vector2 position, Rectangle? tileRect) GetMesh()
        {
            int cx = this.Cx;
            int cy = this.Cy;
            if ((this.TileMode & TileMode.BothTile) != 0 && (cx == 0 || cy == 0))
            {
                Point renderSize = this.Bounds.Size;
                if (cx == 0) cx = renderSize.X;
                if (cy == 0) cy = renderSize.Y;
            }

            float GetBackScrollOffset(BackRef back, int rate, int explicitDistance, int tileDistance)
            {
                int referenceDistance = back.W && explicitDistance != 0 ? Math.Abs(explicitDistance) : 100;
                double offset = (double)rate * referenceDistance * back.Time / 20000.0;
                if (tileDistance > 0)
                    offset %= tileDistance;
                return (float)offset;
            }

            Vector2 position = new Vector2(this.X, this.Y);
            bool hasBackFlow = this.FlowX.HasValue || this.FlowY.HasValue;

            if (hasBackFlow)
            {
                int flowX = this.FlowX.GetValueOrDefault();
                int flowY = this.FlowY.GetValueOrDefault();
                if (flowX != 0)
                {
                    position.X += GetBackScrollOffset(this, flowX, this.Wx, cx);
                }
                if (flowY != 0)
                {
                    position.Y += GetBackScrollOffset(this, flowY, this.Wy, cy);
                }
            }
            else
            {
                if ((this.TileMode & TileMode.ScrollHorizontal) != 0)
                {
                    position.X += GetBackScrollOffset(this, this.Rx, this.Wx, cx);
                }
                else
                {
                    position.X += _cameraCenter.X * (100 + this.Rx) / 100;
                }

                if ((this.TileMode & TileMode.ScrollVertical) != 0)
                {
                    position.Y += GetBackScrollOffset(this, this.Ry, this.Wy, cy);
                }
                else
                {
                    position.Y += _cameraCenter.Y * (100 + this.Ry) / 100;
                }
            }

            position.X = (float)Math.Floor(position.X);
            position.Y = (float)Math.Floor(position.Y);

            Rectangle? tileRect = null;
            if (this.TileMode != TileMode.None)
            {
                var cameraRect = _cameraRect;
                var bounds = this.Bounds;
                if (this.Flip)
                {
                    bounds.X = -bounds.Right;
                }

                int l, t, r, b;
                if ((this.TileMode & TileMode.Horizontal) != 0 && cx > 0)
                {
                    l = (int)Math.Floor((cameraRect.Left - position.X - bounds.Right) / cx) - 1;
                    r = (int)Math.Ceiling((cameraRect.Right - position.X - bounds.Left) / cx) + 2;
                }
                else
                {
                    l = 0;
                    r = 1;
                }

                if ((this.TileMode & TileMode.Vertical) != 0 && cy > 0)
                {
                    t = (int)Math.Floor((cameraRect.Top - position.Y - bounds.Bottom) / cy) - 1;
                    b = (int)Math.Ceiling((cameraRect.Bottom - position.Y - bounds.Top) / cy) + 2;
                }
                else
                {
                    t = 0;
                    b = 1;
                }

                tileRect = new Rectangle(l, t, r - l, b - t);
            }
            return (cx, cy, position, tileRect);
        }

        // `GetMeshBack` 는 렌더 환경에서 카메라 중심/사각형을 읽는다.
        public Vector2 _cameraCenter;
        public Rectangle _cameraRect;
    }

    public static class MapMathHarness
    {
        static int Bits(float f) => BitConverter.SingleToInt32Bits(f);
        static int[] Bits2(Vector2 v) => new[] { Bits(v.X), Bits(v.Y) };
        static int[] Rect(Rectangle r) => new[] { r.X, r.Y, r.Width, r.Height };
        static int[] ColorBytes(Color c) => new[] { (int)c.R, (int)c.G, (int)c.B, (int)c.A };

        public static void Run()
        {
            var root = new Dictionary<string, object>();
            root["round"] = RoundCases();
            root["transform"] = TransformCases();
            root["max"] = MaxMinCases(true);
            root["min"] = MaxMinCases(false);
            root["lerp_color"] = LerpColorCases();
            root["hsv"] = HsvCases();
            root["camera"] = CameraCases();
            root["anim"] = AnimCases();
            root["visibility"] = VisibilityCases();
            root["background"] = BackgroundCases();
            Console.WriteLine(JsonSerializer.Serialize(root, new JsonSerializerOptions { WriteIndented = false }));
        }

        static List<object> RoundCases()
        {
            float[] values = { 0.5f, -0.5f, 2.5f, -2.5f, 1.4999f, -1.4999f, 123.456f, -123.456f, 0f, 1e6f, -1e6f };
            var rows = new List<object>();
            foreach (var x in values)
            {
                foreach (var y in new[] { 0.5f, -3.7f, 123.456f })
                {
                    var r = MathHelper2.Round(new Vector2(x, y));
                    rows.Add(new { v = new[] { x, y }, out_bits = Bits2(r) });
                }
            }
            return rows;
        }

        static List<object> TransformCases()
        {
            var matrices = new List<(string, Matrix, float[])>
            {
                ("identity", Matrix.Identity, new float[] { 1, 0, 0, 1, 0, 0 }),
                ("scale_translate", Matrix.CreateScale(2f, 3f, 1f) * Matrix.CreateTranslation(10f, 20f, 0f), new float[] { 2, 0, 0, 3, 10, 20 }),
                ("rot90", Matrix.CreateRotationZ(MathHelper.ToRadians(90)), null),
                ("flip_x", Matrix.CreateScale(-1f, 1f, 1f) * Matrix.CreateTranslation(800f, 0f, 0f), new float[] { -1, 0, 0, 1, 800, 0 }),
                ("minimap", Matrix.CreateScale(0.25f, 0.25f, 1f) * Matrix.CreateTranslation(12.5f, -7.5f, 0f), null),
                ("rot30_scale", Matrix.CreateRotationZ(MathHelper.ToRadians(30)) * Matrix.CreateScale(1.5f), null),
            };
            var rects = new[]
            {
                new Rectangle(-3, 5, 10, 20),
                new Rectangle(0, 0, 800, 600),
                new Rectangle(123, -45, 7, 9),
            };
            var rows = new List<object>();
            foreach (var (name, matrix, flat) in matrices)
            {
                foreach (var rect in rects)
                {
                    var transformed = MathHelper2.Transform(rect, matrix);
                    rows.Add(new
                    {
                        name,
                        rect = Rect(rect),
                        matrix = flat ?? new float[] { matrix.M11, matrix.M12, matrix.M21, matrix.M22, matrix.M41, matrix.M42 },
                        out_rect = Rect(transformed),
                    });
                }
            }
            return rows;
        }

        static List<object> MaxMinCases(bool isMax)
        {
            var sets = new[]
            {
                new float[] { -3f, 5f, 1f },
                new float[] { 0f },
                new float[] { 1.5f, -1.5f, 1e30f },
                new float[] { 3f, 3f, 3f },
                Array.Empty<float>(),
            };
            var rows = new List<object>();
            foreach (var set in sets)
            {
                float result = isMax ? MathHelper2.Max(set) : MathHelper2.Min(set);
                rows.Add(new { values = set, out_bits = Bits(result) });
            }
            return rows;
        }

        static List<object> LerpColorCases()
        {
            Color[][] palettes =
            {
                new[] { new Color(0, 0, 0, 255), new Color(100, 200, 0, 255) },
                new[] { new Color(0, 0, 0, 255), new Color(100, 200, 0, 255), new Color(10, 20, 30, 255) },
                new[] { new Color(5, 6, 7, 8), new Color(250, 250, 250, 250), new Color(1, 2, 3, 4), new Color(200, 100, 50, 25) },
                new[] { new Color(9, 9, 9, 9) },
                Array.Empty<Color>(),
            };
            float[] amounts = { 0f, 0.25f, 0.5f, 0.75f, 1f, 1.25f, 2f, 3.7f };
            var rows = new List<object>();
            foreach (var palette in palettes)
            {
                var colors = palette.Select(c => new[] { (int)c.R, (int)c.G, (int)c.B, (int)c.A }).ToArray();
                foreach (var amount in amounts)
                {
                    var result = MathHelper2.Lerp(palette, amount);
                    rows.Add(new { colors, amount, out_rgba = ColorBytes(result) });
                }
            }
            return rows;
        }

        static List<object> HsvCases()
        {
            float[] hues = { 0f, 30f, 60f, 90f, 150f, 210f, 270f, 300f, 330f, 359.9f, 360f, 400f, -30f };
            float[] sats = { 0f, 0.25f, 0.5f, 0.75f, 1f };
            float[] vals = { 0f, 0.25f, 0.5f, 1f };
            var rows = new List<object>();
            foreach (var h in hues)
                foreach (var s in sats)
                    foreach (var v in vals)
                    {
                        var c = MathHelper2.HSVtoColor(h, s, v);
                        rows.Add(new { hue = h, saturation = s, value = v, out_rgba = ColorBytes(c) });
                    }
            return rows;
        }

        static List<object> CameraCases()
        {
            var states = new[]
            {
                new { w = 800, h = 600, cx = 400f, cy = 300f, zoom = 0, useWorld = false, wr = new Rectangle(0, 0, 0, 0), adjust = true },
                new { w = 800, h = 600, cx = 400.7f, cy = 300.9f, zoom = 3, useWorld = false, wr = new Rectangle(0, 0, 0, 0), adjust = true },
                new { w = 1024, h = 768, cx = -50.7f, cy = 7000.9f, zoom = -2, useWorld = false, wr = new Rectangle(0, 0, 2000, 1200), adjust = true },
                new { w = 1366, h = 768, cx = 683f, cy = 384f, zoom = 1, useWorld = false, wr = new Rectangle(-100, -50, 900, 500), adjust = true },
                new { w = 800, h = 600, cx = 10f, cy = 10f, zoom = 2, useWorld = true, wr = new Rectangle(0, 0, 2000, 1200), adjust = true },
                new { w = 800, h = 600, cx = 10f, cy = 10f, zoom = 0, useWorld = false, wr = new Rectangle(0, 0, 2000, 1200), adjust = false },
                new { w = 801, h = 599, cx = -3.7f, cy = -0.5f, zoom = 0, useWorld = false, wr = new Rectangle(0, 0, 400, 200), adjust = true },
            };
            var sprites = new[]
            {
                new { w = 10, h = 20, px = 405f, py = 305f, ox = 5f, oy = 6f, flip = false },
                new { w = 10, h = 20, px = 405f, py = 305f, ox = 5f, oy = 6f, flip = true },
                new { w = 64, h = 32, px = -900f, py = 1200f, ox = 0f, oy = 0f, flip = false },
                new { w = 300, h = 200, px = 790f, py = 590f, ox = 150f, oy = 100f, flip = true },
            };
            var points = new[] { new Point(0, 0), new Point(400, 300), new Point(-7, -7), new Point(1365, 767) };
            var rows = new List<object>();
            foreach (var s in states)
            {
                var cam = new CameraRef
                {
                    Width = s.w,
                    Height = s.h,
                    Center = new Vector2(s.cx, s.cy),
                    ZoomLevel = s.zoom,
                    UseWorldRect = s.useWorld,
                    WorldRect = s.wr,
                    AdjustRectEnabled = s.adjust,
                };
                var clip = cam.ClipRect;
                var scaled = cam.ScaledClipRect;
                var origin = cam.Origin;
                var centerBefore = cam.Center;
                cam.AdjustToWorldRect();
                var centerAfter = cam.Center;
                var spriteRows = new List<object>();
                foreach (var sp in sprites)
                {
                    Rectangle drawing;
                    bool visible = cam.CheckSpriteVisible(sp.w, sp.h, new Vector2(sp.px, sp.py), new Vector2(sp.ox, sp.oy), sp.flip, out drawing);
                    spriteRows.Add(new
                    {
                        w = sp.w,
                        h = sp.h,
                        position = new[] { sp.px, sp.py },
                        origin = new[] { sp.ox, sp.oy },
                        flip = sp.flip,
                        drawing_rect = Rect(drawing),
                        visible,
                    });
                }
                var pointRows = new List<object>();
                foreach (var p in points)
                {
                    pointRows.Add(new
                    {
                        point = new[] { p.X, p.Y },
                        to_world = new[] { cam.CameraToWorld(p).X, cam.CameraToWorld(p).Y },
                        divided = new[] { cam.DivideByScale(p).X, cam.DivideByScale(p).Y },
                    });
                }
                rows.Add(new
                {
                    width = s.w,
                    height = s.h,
                    center = new[] { s.cx, s.cy },
                    zoom_level = s.zoom,
                    use_world_rect = s.useWorld,
                    world_rect = Rect(s.wr),
                    adjust_rect_enabled = s.adjust,
                    scale_bits = Bits(cam.Scale),
                    clip_rect = Rect(clip),
                    scaled_clip_rect = Rect(scaled),
                    origin_bits = Bits2(origin),
                    center_after_bits = Bits2(centerAfter),
                    center_before_bits = Bits2(centerBefore),
                    sprites = spriteRows,
                    points = pointRows,
                });
            }
            return rows;
        }

        static List<object> AnimCases()
        {
            int[][] delaySets =
            {
                new[] { 100, 200, 300 },
                new[] { 50 },
                new[] { 0, 0 },
                new[] { 100, 100, 0 },
                new[] { 33, 33, 33, 33 },
                new[] { 0 },
                Array.Empty<int>(),
            };
            int[] repeats = { 0, 1, 2, 5 };
            double[] times = { -50, 0, 50, 150, 600, 700, 900, 1200, 5000 };
            double[] offsets = { 0, 250 };
            var rows = new List<object>();
            foreach (var delays in delaySets)
            {
                var timeline = new RenderAnimateRef(delays).TimeLine;
                foreach (var repeat in repeats)
                {
                    foreach (var t in times)
                    {
                        foreach (var off in offsets)
                        {
                            var anim = new RenderAnimateRef(delays) { Repeat = repeat };
                            float played;
                            int index = anim.UpdateCurrentFrameIndex(
                                TimeSpan.FromMilliseconds(t),
                                TimeSpan.FromMilliseconds(off),
                                out played);
                            rows.Add(new
                            {
                                delays,
                                timeline,
                                repeat,
                                total_ms = t,
                                play_state_changed_ms = off,
                                index,
                                played_bits = Bits(played),
                            });
                        }
                    }
                }
            }
            return rows;
        }

        static List<object> VisibilityCases()
        {
            var cases = new List<(string name, Action<PatchVisibilityRef> apply)>
            {
                ("default", _ => { }),
                ("hide_types", v => { v.SetVisible(RenderObjectType.Obj, false); v.SetVisible(RenderObjectType.Effect, false); }),
                ("tags", v => { v.SetTagVisible("quest", true); v.SetTagVisible("aaa", false); v.SetTagVisible("zzz", true); }),
                ("tags_reset", v => { v.SetTagVisible("quest", true); v.SetTagVisible("other", false); v.ResetTagVisible(); }),
                ("tags_reset_some", v => { v.SetTagVisible("a", true); v.SetTagVisible("b", false); v.SetTagVisible("c", true); v.ResetTagVisible(new[] { "b", "missing" }); }),
                ("default_tag_false", v => { v.DefaultTagVisible = false; v.SetTagVisible("x", true); }),
                ("quests", v => { v.SetQuestVisible(100, -1); v.SetQuestVisible(200, 3); v.SetQuestVisible(300, 0); }),
                ("questex", v => { v.SetQuestVisible(100, "a", -1); v.SetQuestVisible(100, "b", 7); v.SetQuestVisible(200, "a", 5); }),
                ("flags", v =>
                {
                    v.PortalInEditMode = true;
                    v.IlluminantClusterVisible = false;
                    v.SpringPortalPathVisible = false;
                    v.PortalRangeVisible = false;
                    v.ObstacleAreaVisible = false;
                    v.MobHitboxVisible = false;
                    v.CaptureRectVisible = false;
                    v.SkyWhaleVisible = true;
                    v.IlluminantClusterPathVisible = true;
                }),
                ("all_hidden", v =>
                {
                    foreach (RenderObjectType t in Enum.GetValues(typeof(RenderObjectType)))
                        v.SetVisible(t, false);
                }),
            };

            var questQueries = new[]
            {
                new { id = 100, state = -1 },
                new { id = 100, state = 0 },
                new { id = 100, state = 3 },
                new { id = 200, state = 3 },
                new { id = 200, state = 4 },
                new { id = 300, state = 0 },
                new { id = 999, state = 0 },
            };
            var questExQueries = new[]
            {
                new { id = 100, key_ = "a", state = -1 },
                new { id = 100, key_ = "a", state = 0 },
                new { id = 100, key_ = "b", state = 7 },
                new { id = 100, key_ = "b", state = 8 },
                new { id = 200, key_ = "a", state = 5 },
                new { id = 200, key_ = "zz", state = 5 },
            };

            var rows = new List<object>();
            foreach (var (name, apply) in cases)
            {
                var v = new PatchVisibilityRef();
                apply(v);
                var types = new List<object>();
                foreach (RenderObjectType t in Enum.GetValues(typeof(RenderObjectType)))
                    types.Add(new { value = (int)t, name = t.ToString(), visible = v.IsVisible(t) });
                var tagProbes = new[] { "quest", "aaa", "zzz", "x", "missing", "a", "b", "c" }
                    .Select(t => new { tag = t, visible = v.IsTagVisible(t) }).ToList();
                rows.Add(new
                {
                    name,
                    types,
                    tags = v.TagsVisible.OrderBy(kv => kv.Key, StringComparer.Ordinal)
                        .Select(kv => new { key = kv.Key, value = kv.Value }).ToList(),
                    tag_probes = tagProbes,
                    quest_probes = questQueries.Select(q => new
                    {
                        id = q.id,
                        state = q.state,
                        visible = v.IsQuestVisible(q.id, q.state),
                        exact = v.IsQuestVisibleExact(q.id, q.state),
                    }).ToList(),
                    quest_ex_probes = questExQueries.Select(q => new
                    {
                        id = q.id,
                        qkey = q.key_,
                        state = q.state,
                        visible = v.IsQuestVisible(q.id, q.key_, q.state),
                        exact = v.IsQuestVisibleExact(q.id, q.key_, q.state),
                    }).ToList(),
                    flags = new
                    {
                        portal_in_edit_mode = v.PortalInEditMode,
                        default_tag_visible = v.DefaultTagVisible,
                        illuminant_cluster_visible = v.IlluminantClusterVisible,
                        spring_portal_path_visible = v.SpringPortalPathVisible,
                        portal_range_visible = v.PortalRangeVisible,
                        obstacle_area_visible = v.ObstacleAreaVisible,
                        mob_hitbox_visible = v.MobHitboxVisible,
                        capture_rect_visible = v.CaptureRectVisible,
                        sky_whale_visible = v.SkyWhaleVisible,
                        illuminant_cluster_path_visible = v.IlluminantClusterPathVisible,
                    },
                });
            }
            return rows;
        }

        static List<object> BackgroundCases()
        {
            int[] types = { 0, 1, 2, 3, 4, 5, 6, 7 };
            var sprites = new[] { new Point(100, 50), new Point(400, 300), new Point(7, 9) };
            var cameraRects = new[]
            {
                new Rectangle(0, 0, 800, 600),
                new Rectangle(-400, -300, 800, 600),
                new Rectangle(-100, -50, 2000, 1200),
            };
            var centers = new[] { new Vector2(0f, 0f), new Vector2(400f, 300f), new Vector2(-50.7f, 7000.9f) };
            int[] times = { 0, 1000, 37 };
            var cxcy = new[] { (0, 0), (1200, 700), (100, 0) };
            var rows = new List<object>();
            foreach (var type in types)
            {
                foreach (var sprite in sprites)
                {
                    foreach (var (cx, cy) in cxcy)
                    {
                        foreach (var flip in new[] { false, true })
                        {
                            var back = new BackRef
                            {
                                X = 10,
                                Y = 20,
                                Cx = cx,
                                Cy = cy,
                                Rx = -15,
                                Ry = 7,
                                W = true,
                                Wx = 300,
                                Wy = 0,
                                FlowX = null,
                                FlowY = null,
                                TileMode = BackRef.GetBackTileMode(type),
                                Flip = flip,
                                Bounds = new Rectangle(0, 0, sprite.X, sprite.Y),
                            };
                            foreach (var center in centers)
                            {
                                foreach (var time in times)
                                {
                                    foreach (var rect in cameraRects)
                                    {
                                        back.Time = time;
                                        back._cameraCenter = center;
                                        back._cameraRect = rect;
                                        var (ecx, ecy, position, tileRect) = back.GetMesh();
                                        rows.Add(new
                                        {
                                            type,
                                            tile_mode = (int)back.TileMode,
                                            sprite = new[] { sprite.X, sprite.Y },
                                            pos_x = back.X,
                                            pos_y = back.Y,
                                            rx = back.Rx,
                                            ry = back.Ry,
                                            w = back.W,
                                            wx = back.Wx,
                                            wy = back.Wy,
                                            cx,
                                            cy,
                                            effective_cx = ecx,
                                            effective_cy = ecy,
                                            flip,
                                            camera_center = new[] { center.X, center.Y },
                                            camera_rect = Rect(rect),
                                            time,
                                            position_bits = Bits2(position),
                                            tile_rect = tileRect.HasValue ? Rect(tileRect.Value) : null,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // flow 가 있는 케이스.
            foreach (var flow in new[] { (10, 0), (0, -5), (10, -5) })
            {
                foreach (var type in types)
                {
                    var back = new BackRef
                    {
                        X = 0,
                        Y = 0,
                        Cx = 0,
                        Cy = 0,
                        Rx = -15,
                        Ry = 7,
                        W = false,
                        Wx = 0,
                        Wy = 0,
                        FlowX = flow.Item1,
                        FlowY = flow.Item2,
                        TileMode = BackRef.GetBackTileMode(type),
                        Flip = false,
                        Bounds = new Rectangle(0, 0, 100, 50),
                        Time = 1000,
                        _cameraCenter = new Vector2(400f, 300f),
                        _cameraRect = new Rectangle(0, 0, 800, 600),
                    };
                    var (ecx, ecy, position, tileRect) = back.GetMesh();
                    rows.Add(new
                    {
                        type,
                        tile_mode = (int)back.TileMode,
                        sprite = new[] { 100, 50 },
                        pos_x = back.X,
                        pos_y = back.Y,
                        rx = back.Rx,
                        ry = back.Ry,
                        w = back.W,
                        wx = back.Wx,
                        wy = back.Wy,
                        cx = 0,
                        cy = 0,
                        effective_cx = ecx,
                        effective_cy = ecy,
                        flip = false,
                        camera_center = new[] { 400f, 300f },
                        camera_rect = Rect(new Rectangle(0, 0, 800, 600)),
                        time = 1000,
                        flow = new[] { flow.Item1, flow.Item2 },
                        position_bits = Bits2(position),
                        tile_rect = tileRect.HasValue ? Rect(tileRect.Value) : null,
                    });
                }
            }
            return rows;
        }
    }
}
