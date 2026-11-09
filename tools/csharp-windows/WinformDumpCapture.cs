using System;
using System.Collections.Generic;
using System.Drawing;
using System.Threading;
using System.Windows.Forms;

// WinForms 컨트롤 인스턴스화/이벤트/Invalidate/Paint 덤프 (#17 검증 항목 03).
// 표준 WinForms만 사용한다 (DevComponents/NLua 등 외부 DLL 없음).
// 모든 컨트롤 생성은 STA 스레드에서 수행한다 (Application.EnableVisualStyles(),
// 폼은 Visible=false + CreateControl() + PerformLayout()).
internal static class WinformDumpCapture
{
    public static object Run()
    {
        object result = null;
        RunOnSta(() =>
        {
            Application.EnableVisualStyles();
            Application.SetHighDpiMode(System.Windows.Forms.HighDpiMode.SystemAware);
            result = RunAll();
        });
        return result;
    }

    private static object RunAll()
    {
        var cases = new List<object>();
        int id = 0;

        cases.Add(TreeCase(id++));
        cases.Add(SuspendCase(id++));
        cases.Add(DockAnchorCase(id++));
        cases.Add(AutoSizeCase(id++));
        cases.Add(InvalidateCase(id++, full: false));
        cases.Add(InvalidateCase(id++, full: true));
        cases.Add(OrderCase(id++));
        cases.Add(DpiCase(id++, autoScale: AutoScaleMode.Inherit, tag: "inherit"));
        cases.Add(DpiCase(id++, autoScale: AutoScaleMode.Font, tag: "font"));
        return cases.ToArray();
    }

    // ---------- 공통 헬퍼 ----------

    private static void RunOnSta(Action action)
    {
        Exception captured = null;
        var t = new Thread(() =>
        {
            try { action(); }
            catch (Exception ex) { captured = ex; }
        });
        t.SetApartmentState(ApartmentState.STA);
        t.IsBackground = true;
        t.Start();
        t.Join();
        if (captured != null) throw new InvalidOperationException("winformdump STA failed", captured);
    }

    private static void Pump()
    {
        Application.DoEvents();
        Thread.Sleep(20);
        Application.DoEvents();
    }

    private static Dictionary<string, object> Pt(Point p) =>
        new Dictionary<string, object> { ["x"] = p.X, ["y"] = p.Y };

    private static Dictionary<string, object> Sz(Size s) =>
        new Dictionary<string, object> { ["width"] = s.Width, ["height"] = s.Height };

    private static Dictionary<string, object> RectDict(Rectangle r) =>
        new Dictionary<string, object>
        {
            ["x"] = r.X, ["y"] = r.Y, ["width"] = r.Width, ["height"] = r.Height
        };

    private static List<string> ChildNames(Control c)
    {
        var names = new List<string>();
        foreach (Control child in c.Controls)
            names.Add(child.Name);
        return names;
    }

    private static Dictionary<string, object> DumpNode(Control c, Point setLocation, Size setSize)
    {
        object autoScale = null;
        // AutoScaleMode는 Form(=ContainerControl)에서만 의미가 있다.
        // 그 외 컨트롤은 null로 기록한다.
        if (c is Form f) autoScale = f.AutoScaleMode.ToString();

        object autoSize = null;
        if (c is Label l) autoSize = l.AutoSize;
        else if (c is Button b) autoSize = b.AutoSize;
        else if (c is CheckBox cb) autoSize = cb.AutoSize;

        return new Dictionary<string, object>
        {
            ["type"] = c.GetType().Name,
            ["name"] = c.Name,
            ["parent"] = c.Parent == null ? null : c.Parent.Name,
            ["children"] = ChildNames(c),
            ["index_in_parent"] = c.Parent == null ? -1 : c.Parent.Controls.GetChildIndex(c),
            ["location_set"] = Pt(setLocation),
            ["location_current"] = Pt(c.Location),
            ["size_set"] = Sz(setSize),
            ["size_current"] = Sz(c.Size),
            ["dock"] = c.Dock.ToString(),
            ["anchor"] = c.Anchor.ToString(),
            ["auto_scale_mode"] = autoScale,
            ["auto_size"] = autoSize,
            ["text"] = c.Text,
            ["text_len"] = c.Text == null ? 0 : c.Text.Length,
            ["visible"] = c.Visible,
            ["enabled"] = c.Enabled,
            ["tab_index"] = c.TabIndex,
        };
    }

    private static Form NewForm(string name, int w, int h, AutoScaleMode mode = AutoScaleMode.Inherit)
    {
        var form = new Form
        {
            Name = name,
            Text = name,
            ClientSize = new Size(w, h),
            AutoScaleMode = mode,
            Visible = false,
        };
        form.AutoScaleDimensions = new SizeF(8F, 16F);
        return form;
    }

    // ---------- 케이스: 기본 트리 ----------

    private static object TreeCase(int id)
    {
        var setLocations = new Dictionary<string, Point>(StringComparer.Ordinal);
        var setSizes = new Dictionary<string, Size>(StringComparer.Ordinal);

        using var form = NewForm("dumpForm", 480, 360);
        var panel = new Panel { Name = "panelMain", Location = new Point(10, 10), Size = new Size(200, 150), Dock = DockStyle.None };
        var button = new Button { Name = "btnOk", Location = new Point(10, 10), Size = new Size(100, 30), Text = "OK" };
        var label = new Label { Name = "lblTitle", Location = new Point(10, 45), Size = new Size(150, 20), Text = "Hello" };
        var textBox = new TextBox { Name = "txtName", Location = new Point(10, 70), Size = new Size(170, 23), Text = "abc" };
        var tabControl = new TabControl { Name = "tabMain", Location = new Point(10, 100), Size = new Size(180, 40) };
        var tabPage = new TabPage { Name = "pageOne", Text = "Page1" };
        tabControl.TabPages.Add(tabPage);
        var listBox = new ListBox { Name = "lstItems", Location = new Point(10, 120), Size = new Size(170, 25) };

        // 자식 순서 계약: 추가 순서 그대로 (Button, Label, TextBox, TabControl, ListBox)
        panel.Controls.Add(button);
        panel.Controls.Add(label);
        panel.Controls.Add(textBox);
        panel.Controls.Add(tabControl);
        panel.Controls.Add(listBox);
        form.Controls.Add(panel);

        foreach (Control c in new Control[] { form, panel, button, label, textBox, tabControl, tabPage, listBox })
        {
            setLocations[c.Name] = c.Location;
            setSizes[c.Name] = c.Size;
        }

        form.CreateControl();
        panel.CreateControl();
        button.CreateControl();
        label.CreateControl();
        textBox.CreateControl();
        tabControl.CreateControl();
        listBox.CreateControl();
        form.PerformLayout();
        panel.PerformLayout();

        var nodes = new List<object>();
        foreach (Control c in new Control[] { form, panel, button, label, textBox, tabControl, tabPage, listBox })
            nodes.Add(DumpNode(c, setLocations[c.Name], setSizes[c.Name]));

        var controlTypes = new HashSet<string>(StringComparer.Ordinal);
        foreach (var n in nodes)
            controlTypes.Add((string)((Dictionary<string, object>)n)["type"]);

        return new Dictionary<string, object>
        {
            ["id"] = id,
            ["kind"] = "tree",
            ["title"] = "Form>Panel>{Button,Label,TextBox,TabControl+TabPage,ListBox}",
            ["control_types"] = new List<string>(controlTypes),
            ["control_type_count"] = controlTypes.Count,
            ["nodes"] = nodes.ToArray(),
            // 자식 순서(그룹별)를 별도로도 기록해 Rust 순서 계약을 쉽게 확인한다.
            ["panel_child_order"] = ChildNames(panel),
            ["form_child_order"] = ChildNames(form),
            ["tab_page_order"] = new List<string> { tabPage.Name },
        };
    }

    // ---------- 케이스: SuspendLayout/ResumeLayout ----------

    private static object SuspendCase(int id)
    {
        using var form = NewForm("suspendForm", 400, 300);
        var outer = new Panel { Name = "outer", Location = new Point(10, 10), Size = new Size(200, 150) };
        var inner = new Panel { Name = "inner", Dock = DockStyle.Fill };
        outer.Controls.Add(inner);
        form.Controls.Add(outer);

        int layoutCount = 0;
        outer.Layout += (s, e) => layoutCount++;
        inner.Layout += (s, e) => layoutCount++;

        form.CreateControl();
        outer.CreateControl();
        inner.CreateControl();
        form.PerformLayout();
        int initialLayoutCount = layoutCount;
        Size innerBefore = inner.Size;
        Size outerBefore = outer.Size;

        outer.SuspendLayout();
        layoutCount = 0;
        outer.Size = new Size(300, 200);
        // Suspend 중에는 레이아웃이 연기되므로 inner 크기는 변하지 않아야 한다.
        Size innerDuringSuspend = inner.Size;
        int layoutDuringSuspend = layoutCount;

        outer.ResumeLayout(false);
        outer.PerformLayout();
        Size innerAfterResume = inner.Size;
        int layoutAfterResume = layoutCount;

        return new Dictionary<string, object>
        {
            ["id"] = id,
            ["kind"] = "layout",
            ["title"] = "SuspendLayout/ResumeLayout toggles Dock.Fill layout",
            ["outer_before"] = Sz(outerBefore),
            ["inner_before"] = Sz(innerBefore),
            ["inner_during_suspend"] = Sz(innerDuringSuspend),
            ["inner_after_resume"] = Sz(innerAfterResume),
            ["layout_count_initial"] = initialLayoutCount,
            ["layout_count_during_suspend"] = layoutDuringSuspend,
            ["layout_count_after_resume"] = layoutAfterResume,
            ["suspend_defers_layout"] = innerDuringSuspend == innerBefore,
            ["resume_applies_layout"] = innerAfterResume != innerBefore,
        };
    }

    // ---------- 케이스: Dock/Anchor 조합 ----------

    private static object DockAnchorCase(int id)
    {
        using var form = NewForm("dockAnchorForm", 400, 300);
        var panel = new Panel { Name = "dockPanel", Dock = DockStyle.Fill };
        var button = new Button { Name = "btnAnchor", Size = new Size(80, 30), Anchor = AnchorStyles.Top | AnchorStyles.Right, Text = "Resize" };
        var label = new Button { Name = "lblAnchor", Size = new Size(120, 30), Anchor = AnchorStyles.Bottom | AnchorStyles.Left, Text = "Bottom" };
        panel.Controls.Add(button);
        panel.Controls.Add(label);
        form.Controls.Add(panel);

        form.CreateControl();
        panel.CreateControl();
        button.CreateControl();
        label.CreateControl();
        form.PerformLayout();
        // Dock.Fill 패널이 실제 크기를 받은 뒤 앵커 기준 위치를 잡는다.
        // 핸들 생성 전에 잡으면 패널 0-크기 기준으로 right/bottom 앵커가 어긋난다.
        button.Location = new Point(300, 10);
        label.Location = new Point(10, 250);
        form.PerformLayout();
        Point btnBefore = button.Location;
        Point lblBefore = label.Location;
        Size panelBefore = panel.Size;

        form.ClientSize = new Size(500, 350);
        form.PerformLayout();
        Point btnAfter = button.Location;
        Point lblAfter = label.Location;
        Size panelAfter = panel.Size;

        return new Dictionary<string, object>
        {
            ["id"] = id,
            ["kind"] = "layout",
            ["title"] = "Dock.Fill panel + Anchor Top|Right / Bottom|Left on resize",
            ["form_before"] = Sz(new Size(400, 300)),
            ["form_after"] = Sz(new Size(500, 350)),
            ["panel_before"] = Sz(panelBefore),
            ["panel_after"] = Sz(panelAfter),
            ["button_anchor"] = button.Anchor.ToString(),
            ["button_before"] = Pt(btnBefore),
            ["button_after"] = Pt(btnAfter),
            ["button_dx"] = btnAfter.X - btnBefore.X,
            ["button_dy"] = btnAfter.Y - btnBefore.Y,
            ["label_anchor"] = label.Anchor.ToString(),
            ["label_before"] = Pt(lblBefore),
            ["label_after"] = Pt(lblAfter),
            ["label_dx"] = lblAfter.X - lblBefore.X,
            ["label_dy"] = lblAfter.Y - lblBefore.Y,
            ["dock_fill_follows_form"] = panelAfter.Width - panelBefore.Width == 100 && panelAfter.Height - panelBefore.Height == 50,
        };
    }

    // ---------- 케이스: AutoSize ----------

    private static object AutoSizeCase(int id)
    {
        using var form = NewForm("autosizeForm", 400, 200);
        var label = new Label { Name = "lblAuto", AutoSize = true, Location = new Point(10, 10), Text = "A" };
        form.Controls.Add(label);
        form.CreateControl();
        label.CreateControl();
        form.PerformLayout();
        Size shortSize = label.Size;
        int shortW = shortSize.Width;

        label.Text = "Hello World";
        form.PerformLayout();
        Size midSize = label.Size;

        label.Text = "Hello World, longer text for autosize width check";
        form.PerformLayout();
        Size longSize = label.Size;

        return new Dictionary<string, object>
        {
            ["id"] = id,
            ["kind"] = "layout",
            ["title"] = "AutoSize Label grows with text",
            ["auto_size"] = label.AutoSize,
            ["short_text"] = "A",
            ["short_size"] = Sz(shortSize),
            ["mid_text"] = "Hello World",
            ["mid_size"] = Sz(midSize),
            ["long_text"] = "Hello World, longer text for autosize width check",
            ["long_size"] = Sz(longSize),
            ["width_grows"] = longSize.Width > midSize.Width && midSize.Width > shortW,
        };
    }

    // ---------- 케이스: Invalidate -> Paint ----------

    private static object InvalidateCase(int id, bool full)
    {
        using var form = NewForm(full ? "invalidateFullForm" : "invalidateRectForm", 300, 200);
        var panel = new Panel { Name = "paintPanel", Location = new Point(10, 10), Size = new Size(200, 150) };
        form.Controls.Add(panel);

        int paintCount = 0;
        var clips = new List<Rectangle>();
        panel.Paint += (s, e) =>
        {
            paintCount++;
            clips.Add(e.ClipRectangle);
        };

        form.CreateControl();
        panel.CreateControl();
        form.PerformLayout();
        PanelPump(panel);
        paintCount = 0;
        clips.Clear();

        Rectangle? invalidateRect = null;
        if (full)
        {
            panel.Invalidate();
        }
        else
        {
            invalidateRect = new Rectangle(5, 5, 50, 50);
            panel.Invalidate(invalidateRect.Value);
        }

        PanelPump(panel);

        // 숨김 상태에서는 Paint가 지연될 수 있어 Show 플러시로 한 번 더 시도한다.
        if (paintCount == 0)
        {
            bool wasVisible = form.Visible;
            form.Show();
            Pump();
            if (!wasVisible) form.Hide();
        }

        var clipDicts = new List<object>();
        foreach (Rectangle r in clips) clipDicts.Add(RectDict(r));

        object firstClip = clips.Count > 0 ? RectDict(clips[0]) : null;
        object invRectObj = invalidateRect.HasValue ? RectDict(invalidateRect.Value) : null;

        return new Dictionary<string, object>
        {
            ["id"] = id,
            ["kind"] = "invalidate",
            ["title"] = full ? "Invalidate() full" : "Invalidate(rect)",
            ["invalidate_rect"] = invRectObj,
            ["paint_count"] = paintCount,
            ["clip_rects"] = clipDicts.ToArray(),
            ["first_clip"] = firstClip,
            ["paint_fired"] = paintCount >= 1,
        };
    }

    private static void PanelPump(Control c)
    {
        c.Update();
        Application.DoEvents();
        Thread.Sleep(20);
        Application.DoEvents();
    }

    // ---------- 케이스: Load/Shown/Resize/Layout/Paint 순서 ----------

    private static object OrderCase(int id)
    {
        var order = new List<string>();
        using var form = NewForm("orderForm", 300, 200);
        // Panel Dock Fill 로 Layout 이벤트를 관측한다.
        var panel = new Panel { Name = "orderPanel", Dock = DockStyle.Fill };
        form.Controls.Add(panel);

        form.Load += (s, e) => order.Add("Load");
        form.Shown += (s, e) => order.Add("Shown");
        form.Resize += (s, e) => order.Add("Resize");
        form.Layout += (s, e) => order.Add("Layout");
        panel.Paint += (s, e) => order.Add("Paint");
        form.Paint += (s, e) => order.Add("Paint");

        form.Show();
        Pump();
        form.ClientSize = new Size(350, 250);
        Pump();
        form.PerformLayout();
        form.Invalidate();
        form.Update();
        Pump();
        form.Hide();

        return new Dictionary<string, object>
        {
            ["id"] = id,
            ["kind"] = "order",
            ["title"] = "Load/Shown/Resize/Layout/Paint handler order",
            ["order"] = order,
            ["has_load"] = order.Contains("Load"),
            ["has_shown"] = order.Contains("Shown"),
            ["has_resize"] = order.Contains("Resize"),
            ["has_layout"] = order.Contains("Layout"),
            ["has_paint"] = order.Contains("Paint"),
        };
    }

    // ---------- 케이스: DPI ----------

    private static object DpiCase(int id, AutoScaleMode autoScale, string tag)
    {
        using var form = NewForm("dpi" + tag + "Form", 400, 300, autoScale);
        form.Font = new Font("Segoe UI", 9F);
        form.AutoScaleDimensions = new SizeF(8F, 16F);

        var panel = new Panel { Name = "dpiPanel", Location = new Point(10, 10), Size = new Size(200, 150) };
        var button = new Button { Name = "dpiButton", Location = new Point(20, 20), Size = new Size(100, 30), Text = "DPI" };
        var label = new Label { Name = "dpiLabel", Location = new Point(20, 60), Size = new Size(150, 20), Text = "DPI label" };
        panel.Controls.Add(button);
        panel.Controls.Add(label);
        form.Controls.Add(panel);

        form.CreateControl();
        panel.CreateControl();
        button.CreateControl();
        label.CreateControl();
        form.PerformLayout();
        panel.PerformLayout();

        int deviceDpi = 96;
        try { deviceDpi = form.DeviceDpi; } catch { /* 구 버전 폴백 */ }

        using var bmp = new Bitmap(1, 1);
        using var g = Graphics.FromImage(bmp);

        int gapButtonLeft = button.Location.X - panel.Location.X;
        int gapButtonTop = button.Location.Y - panel.Location.Y;
        int gapLabelTop = label.Location.Y - button.Location.Y;

        return new Dictionary<string, object>
        {
            ["id"] = id,
            ["kind"] = "dpi",
            ["title"] = "AutoScaleMode " + tag + " layout keys (96 DPI baseline)",
            ["auto_scale_mode"] = autoScale.ToString(),
            ["auto_scale_dimensions"] = new Dictionary<string, object> { ["w"] = form.AutoScaleDimensions.Width, ["h"] = form.AutoScaleDimensions.Height },
            ["device_dpi"] = deviceDpi,
            ["dpi_x"] = g.DpiX,
            ["dpi_y"] = g.DpiY,
            ["dpi_note"] = "96 DPI baseline; DeviceDpi/DpiX/DpiY recorded on host",
            ["panel_size"] = Sz(panel.Size),
            ["panel_location"] = Pt(panel.Location),
            ["button_location"] = Pt(button.Location),
            ["button_size"] = Sz(button.Size),
            ["label_location"] = Pt(label.Location),
            ["label_size"] = Sz(label.Size),
            ["gap_button_left"] = gapButtonLeft,
            ["gap_button_top"] = gapButtonTop,
            ["gap_label_top"] = gapLabelTop,
        };
    }
}
