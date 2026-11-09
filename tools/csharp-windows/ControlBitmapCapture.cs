using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Windows.Forms;

/// <summary>
/// `Control.DrawToBitmap` 결합 텍스처 캡처 (#17 검증 항목 04).
///
/// 공통 프레임 320x240. 각 케이스는 폼 위에 루트 컨트롤을 올리고,
/// 핸들을 먼저 생성한 뒤(`EnsureHandles`) `DrawToBitmap` 으로
/// 32bppArgb 비트맵을 만든다. 핸들 생성 전에 DrawToBitmap 하면 빈
/// 비트맵이 되므로 사전 핸들 생성이 필수다. PNG는 저장하지 않고
/// 메모리상의 픽셀 바이트(Row-major, top-down, 32bppArgb 메모리 순서
/// B,G,R,A)에 대해서만 SHA-256과 채널 통계를 계산한다.
///
/// 한계(실측): 폼 `Visible=false` 에서는 루트 컨트롤 자체만 그려지고
/// 자식 컨트롤(Button/Label/TabControl/ListBox)이 전혀 렌더링되지
/// 않는다(WM_PRINT 가 비가시 자식을 건너뜀). 결합 텍스처라는 항목의
/// 목적(자식 포함 합성)을 달성하기 위해 폼을 화면 밖
/// (-10000,-10000, 작업표시줄 없음)에 `Show()` 한 뒤 캡처하고 닫는다.
/// 즉 사용자에게는 보이지 않지만 WS_VISIBLE 은 설정된다.
///
/// 조건 분리:
///   a. opaque_background    — 배경색이 채워진 폼 위(루트 불투명).
///   b. transparent_background — 투명 배경(`SupportsTransparentBackColor`
///      커스텀 패널 / Label, BackColor=Transparent). DrawToBitmap 결과는
///      GDI+ premultiplied 32bppArgb 라 투명 픽셀의 RGB는 0으로 기록된다.
///   c. double_buffered      — `SetStyle(OptimizedDoubleBuffer|
///      AllPaintingInWmPaint|UserPaint, true)` 인 커스텀 컨트롤.
///      (.NET Framework의 `DoubleBuffered`는 .NET 8에서
///      `OptimizedDoubleBuffer`로 개명된 동일 비트다.)
///   d. highcontrast_proxy   — 시스템 HighContrast 테마 토글은 프로세스
///      안에서 불가하므로 `SystemColors.HighContrast*` 대리색으로 기록하고
///      한계를 note에 명시한다.
///
/// 한계: `DrawToBitmap`(WM_PRINT)은 ListBox 스크롤바/FlatStyle 등 테마
/// 렌더링이 호스트 의존적이다. 픽셀 동일은 주장하지 않는다.
/// Rust `sprite_compose` 컬러 채널은 non-premultiplied 입력이므로
/// 이 fixture의 채널 평균(premultiplied 그대로) 과 직접 비교하지 않는다.
/// </summary>
internal static class ControlBitmapCapture
{
    private const int FrameW = 320;
    private const int FrameH = 240;

    internal sealed class AlphaStats
    {
        public double transparent_ratio { get; set; }
        public double r_mean { get; set; }
        public double g_mean { get; set; }
        public double b_mean { get; set; }
        public double a_mean { get; set; }
    }

    internal sealed class Case
    {
        public int id { get; set; }
        public string kind { get; set; }
        public string condition { get; set; }
        public int width { get; set; }
        public int height { get; set; }
        public string sha256 { get; set; }
        public AlphaStats alpha_stats { get; set; }
        public string error { get; set; }
        public string note { get; set; }
    }

    private sealed class CaseSpec
    {
        public string Kind;
        public string Condition;
        public Func<Control> Build;
        public Action<Control> AfterHandle;
        public string Note;
    }

    public static object Run()
    {
        var specs = new List<CaseSpec>
        {
            new() { Kind = "panel", Condition = "opaque_background", Build = BuildPanel },
            new() { Kind = "button", Condition = "opaque_background", Build = () => BuildButton(FlatStyle.Standard) },
            new() { Kind = "button", Condition = "opaque_background", Build = () => BuildButton(FlatStyle.Flat) },
            new() { Kind = "tabcontrol", Condition = "opaque_background", Build = BuildTabControl },
            new() { Kind = "listbox", Condition = "opaque_background", Build = BuildListBox, AfterHandle = ScrollListBox },
            new() { Kind = "animationview", Condition = "opaque_background", Build = () => BuildAnimation(0, false) },
            new() { Kind = "animationview", Condition = "opaque_background", Build = () => BuildAnimation(3, false) },
            new() { Kind = "panel", Condition = "transparent_background", Build = BuildTransparentPanel },
            new() { Kind = "label", Condition = "transparent_background", Build = BuildTransparentLabel },
            new() { Kind = "animationview", Condition = "double_buffered", Build = () => BuildAnimation(1, true) },
            new() { Kind = "panel", Condition = "double_buffered", Build = BuildDoubleBufferedPanel },
            new()
            {
                Kind = "button",
                Condition = "highcontrast_proxy",
                Build = BuildHighContrastButton,
                Note = "highcontrast_proxy: system HighContrast theme cannot be toggled in-process; " +
                       "uses SystemColors.HighContrast* proxy colors. Limitation: not a real theme capture.",
            },
        };

        var results = new List<object>();
        RunOnSta(() =>
        {
            for (int i = 0; i < specs.Count; i++)
            {
                results.Add(CaptureOne(i, specs[i]));
            }
        });
        return results.ToArray();
    }

    private static Case CaptureOne(int id, CaseSpec spec)
    {
        try
        {
            using var form = new Form
            {
                Visible = false,
                FormBorderStyle = FormBorderStyle.None,
                StartPosition = FormStartPosition.Manual,
                Location = new Point(-10000, -10000),
                ShowInTaskbar = false,
                ClientSize = new Size(FrameW, FrameH),
            };
            form.BackColor = Color.FromArgb(240, 240, 235);

            using var root = spec.Build();
            root.Bounds = new Rectangle(0, 0, FrameW, FrameH);
            form.Controls.Add(root);

            // DrawToBitmap 전에 핸들 생성 (필수 — 안 그러면 빈 비트맵).
            form.CreateControl();
            EnsureHandles(root);
            spec.AfterHandle?.Invoke(root);
            // 조건별 표시 전략:
            //   - 투명 배경: Visible=false 를 유지한다. Show() 하면 부모 폼
            //     배경(불투명)과 합성되어 알파가 사라지기 때문이다. 이 경우
            //     루트 자체의 OnPaint 로 그린 내용만 기록된다(자식 HWND
            //     컨트롤은 렌더링되지 않음 — 아래 실측 한계와 동일).
            //   - 그 외: Visible=false 에서는 자식이 렌더링되지 않으므로
            //     화면 밖으로 Show() 한다 (위 주석의 실측 한계 참조).
            if (spec.Condition != "transparent_background")
            {
                form.Show();
                Application.DoEvents();
            }

            using var bmp = new Bitmap(FrameW, FrameH, PixelFormat.Format32bppArgb);
            root.DrawToBitmap(bmp, new Rectangle(0, 0, FrameW, FrameH));
            string dumpDir = Environment.GetEnvironmentVariable("CONTROLBITMAP_DUMP");
            if (!string.IsNullOrEmpty(dumpDir))
            {
                Directory.CreateDirectory(dumpDir);
                bmp.Save(Path.Combine(dumpDir, $"case{id}_{spec.Kind}_{spec.Condition}.png"), ImageFormat.Png);
            }

            var (sha, stats) = Analyze(bmp);
            return new Case
            {
                id = id,
                kind = spec.Kind,
                condition = spec.Condition,
                width = FrameW,
                height = FrameH,
                sha256 = sha,
                alpha_stats = stats,
                error = null,
                note = spec.Note,
            };
        }
        catch (Exception ex)
        {
            // WinForms 한계(ListBox 스크롤바, FlatStyle 등)로 케이스가
            // 실패해도 전체 하네스는 실패하지 않는다.
            Console.Error.WriteLine($"controlbitmap case {id} ({spec.Kind}/{spec.Condition}) error: {ex}");
            return new Case
            {
                id = id,
                kind = spec.Kind,
                condition = spec.Condition,
                width = FrameW,
                height = FrameH,
                sha256 = "",
                alpha_stats = new AlphaStats(),
                error = ex.GetType().Name + ": " + ex.Message,
                note = spec.Note,
            };
        }
    }

    private static void EnsureHandles(Control c)
    {
        c.CreateControl();
        foreach (Control child in c.Controls)
            EnsureHandles(child);
    }

    private static (string Sha, AlphaStats Stats) Analyze(Bitmap bmp)
    {
        var rect = new Rectangle(0, 0, bmp.Width, bmp.Height);
        var data = bmp.LockBits(rect, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
        try
        {
            int w = bmp.Width;
            int h = bmp.Height;
            long transparent = 0;
            long sumR = 0, sumG = 0, sumB = 0, sumA = 0;
            using var sha = SHA256.Create();
            // 정준 바이트: stride가 w*4가 아닐 수 있으므로 행 단위로만 해싱한다.
            int rowBytes = w * 4;
            for (int y = 0; y < h; y++)
            {
                IntPtr rowPtr = IntPtr.Add(data.Scan0, y * data.Stride);
                byte[] row = new byte[rowBytes];
                System.Runtime.InteropServices.Marshal.Copy(rowPtr, row, 0, rowBytes);
                sha.TransformBlock(row, 0, rowBytes, null, 0);
                for (int x = 0; x < w; x++)
                {
                    int o = x * 4; // 32bppArgb 메모리 순서: B, G, R, A
                    byte b = row[o];
                    byte g = row[o + 1];
                    byte r = row[o + 2];
                    byte a = row[o + 3];
                    if (a == 0)
                        transparent++;
                    sumB += b;
                    sumG += g;
                    sumR += r;
                    sumA += a;
                }
            }
            sha.TransformFinalBlock(Array.Empty<byte>(), 0, 0);
            var sb = new StringBuilder(sha.Hash.Length * 2);
            foreach (byte b in sha.Hash)
                sb.Append(b.ToString("x2", CultureInfo.InvariantCulture));

            long total = (long)w * h;
            return (sb.ToString(), new AlphaStats
            {
                transparent_ratio = (double)transparent / total,
                r_mean = (double)sumR / total,
                g_mean = (double)sumG / total,
                b_mean = (double)sumB / total,
                a_mean = (double)sumA / total,
            });
        }
        finally
        {
            bmp.UnlockBits(data);
        }
    }

    // ---- 케이스 빌더 ----

    private static Control BuildPanel()
    {
        var panel = new Panel { BackColor = Color.LightSteelBlue, BorderStyle = BorderStyle.FixedSingle };
        var btn = new Button { Text = "확인", Bounds = new Rectangle(16, 120, 120, 44) };
        var lbl = new Label { Text = "결속의 반지", Bounds = new Rectangle(16, 24, 200, 40), BackColor = Color.Transparent };
        panel.Controls.Add(btn);
        panel.Controls.Add(lbl);
        return panel;
    }

    private static Control BuildButton(FlatStyle flat)
    {
        var panel = new Panel { BackColor = Color.FromArgb(240, 240, 235) };
        var btn = new Button
        {
            Text = "확인 OK",
            FlatStyle = flat,
            Bounds = new Rectangle(60, 90, 200, 60),
        };
        if (flat == FlatStyle.Flat)
        {
            btn.FlatAppearance.BorderColor = Color.DarkBlue;
            btn.FlatAppearance.BorderSize = 2;
        }
        panel.Controls.Add(btn);
        return panel;
    }

    private static Control BuildTabControl()
    {
        var tabs = new TabControl { Bounds = new Rectangle(8, 8, FrameW - 16, FrameH - 16) };
        var page1 = new TabPage("장비");
        page1.Controls.Add(new Label { Text = "장비 탭", Bounds = new Rectangle(20, 20, 160, 30) });
        page1.Controls.Add(new Button { Text = "장착", Bounds = new Rectangle(20, 60, 120, 40) });
        var page2 = new TabPage("스탯");
        page2.Controls.Add(new Label { Text = "스탯 탭", Bounds = new Rectangle(20, 20, 160, 30) });
        page2.Controls.Add(new Button { Text = "적용", Bounds = new Rectangle(20, 60, 120, 40) });
        tabs.TabPages.Add(page1);
        tabs.TabPages.Add(page2);
        tabs.SelectedIndex = 1;
        var panel = new Panel { BackColor = Color.FromArgb(240, 240, 235) };
        panel.Controls.Add(tabs);
        return panel;
    }

    private static Control BuildListBox()
    {
        var list = new ListBox { Bounds = new Rectangle(8, 8, FrameW - 16, FrameH - 16) };
        for (int i = 1; i <= 20; i++)
            list.Items.Add("아이템 " + i.ToString("00", CultureInfo.InvariantCulture));
        var panel = new Panel { BackColor = Color.FromArgb(240, 240, 235) };
        panel.Controls.Add(list);
        return panel;
    }

    private static void ScrollListBox(Control root)
    {
        foreach (Control c in root.Controls)
        {
            if (c is ListBox list)
            {
                list.SelectedIndex = 15;
                if (list.Items.Count > 10)
                    list.TopIndex = 8;
            }
        }
    }

    private static Control BuildAnimation(int frame, bool doubleBuffered)
    {
        return new AnimationView(frame, doubleBuffered) { Bounds = new Rectangle(0, 0, FrameW, FrameH) };
    }

    private static Control BuildTransparentPanel()
    {
        // 투명 케이스: Visible=false 캡처이므로 자식 HWND 컨트롤은 그려지지
        // 않는다. TransparentPanel.OnPaint 가 직접 그리는 내용만 기록된다.
        return new TransparentPanel();
    }

    private static Control BuildTransparentLabel()
    {
        return new Label
        {
            Text = "투명 라벨",
            BackColor = Color.Transparent,
            Bounds = new Rectangle(20, 40, 280, 120),
            Font = new Font("굴림", 14f),
        };
    }

    private static Control BuildDoubleBufferedPanel()
    {
        var panel = new DoubleBufferedPanel { BackColor = Color.Honeydew, BorderStyle = BorderStyle.FixedSingle };
        var btn = new Button { Text = "더블버퍼", Bounds = new Rectangle(16, 120, 140, 44) };
        var lbl = new Label { Text = "DoubleBuffered", Bounds = new Rectangle(16, 24, 200, 40), BackColor = Color.Transparent };
        panel.Controls.Add(btn);
        panel.Controls.Add(lbl);
        return panel;
    }

    private static Control BuildHighContrastButton()
    {
        var panel = new Panel { BackColor = SystemColors.Highlight };
        var btn = new Button
        {
            Text = "대조 확인",
            Bounds = new Rectangle(60, 90, 200, 60),
            BackColor = SystemColors.Highlight,
            ForeColor = SystemColors.HighlightText,
            FlatStyle = FlatStyle.Flat,
        };
        panel.Controls.Add(btn);
        return panel;
    }

    // ---- 커스텀 컨트롤 ----

    private sealed class TransparentPanel : Control
    {
        public TransparentPanel()
        {
            SetStyle(ControlStyles.SupportsTransparentBackColor, true);
            BackColor = Color.Transparent;
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            // 투명 배경: 배경은 채우지 않고(투명 유지), 버튼/라벨 내용은
            // Graphics 로 직접 그린다. 자식 HWND 컨트롤 없이도 Visible=false
            // 캡처에서 렌더링된다 (Label/AnimationView 와 동일 원리).
            using var btnBrush = new SolidBrush(Color.FromArgb(240, 240, 240));
            e.Graphics.FillRectangle(btnBrush, 16, 120, 120, 44);
            e.Graphics.DrawRectangle(Pens.Black, 16, 120, 120, 44);
            using var font = new Font("굴림", 12f);
            e.Graphics.DrawString("확인", font, Brushes.Black, 48, 132);
            e.Graphics.DrawString("투명 배경", font, Brushes.Black, 16, 24);
        }
    }

    private sealed class DoubleBufferedPanel : Panel
    {
        public DoubleBufferedPanel()
        {
            SetStyle(
                ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint,
                true);
        }
    }

    private sealed class AnimationView : Control
    {
        private readonly int _frame;

        public AnimationView(int frame, bool doubleBuffered)
        {
            _frame = frame;
            if (doubleBuffered)
            {
                SetStyle(
                    ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint,
                    true);
            }
            BackColor = Color.FromArgb(240, 240, 235);
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            // 결정적 애니메이션 프레임: 시간/랜덤 없이 Frame만으로 그린다.
            e.Graphics.Clear(Color.FromArgb(240, 240, 235));
            int x = (_frame * 37) % Math.Max(1, Width - 80);
            int y = 40 + (_frame * 23) % Math.Max(1, Height - 100);
            Color[] palette =
            {
                Color.Crimson, Color.Teal, Color.Navy, Color.DarkGoldenrod,
            };
            using var brush = new SolidBrush(palette[(((_frame % palette.Length) + palette.Length) % palette.Length)]);
            e.Graphics.FillEllipse(brush, x, y, 60, 40);
            using var font = new Font("굴림", 12f);
            e.Graphics.DrawString("frame " + _frame, font, Brushes.Black, 16, 16);
        }
    }

    private static void RunOnSta(Action action)
    {
        Exception captured = null;
        var t = new Thread(() =>
        {
            try { action(); }
            catch (Exception ex) { captured = ex; }
        });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        if (captured != null)
            throw new InvalidOperationException("controlbitmap STA run failed: " + captured.Message, captured);
    }
}
