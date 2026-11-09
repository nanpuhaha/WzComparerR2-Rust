#if PLUGINRIBBONLIVE_AVAILABLE
using System;
using System.Collections;
using System.Collections.Generic;
using System.Drawing;
using System.Reflection;
using System.Reflection.Emit;
using System.Threading;
using System.Windows.Forms;
using DevComponents.DotNetBar;
using WzComparerR2.PluginBase;

/// <summary>
/// `pluginribbonlive` 모드 — 실제 DevComponents RibbonBar + 실제
/// `PluginContext.AddRibbonBar` / 플러그인 `OnLoad` 경로를 Windows STA에서
/// 구동한 주입 기준값 캡처 (#17 검증 항목 05).
///
/// 원본 경로 (원본 리포 `WzComparerR2.PluginBase`):
///   - `PluginContext(tabName, barText)`는 `RibbonBar`를 새로 만들어
///     `AddRibbonBar(tabName, bar)`에 위임한다.
///   - `AddRibbonBar(tabName, bar)`는 `MainForm.Controls["ribbonControl1"]`에서
///     `RibbonControl`을 찾고, `Items` 중 `Tag == tabName`(OrdinalIgnoreCase)인
///     `RibbonTabItem`의 `Panel`을 얻어 `Panel.Controls[0]` 기준
///     `Location/Size`를 배치한 뒤 `Controls.Add` + `SetChildIndex(bar, 0)`
///     (새 바가 인덱스 0, 즉 가장 최근 추가가 맨 앞).
///   - 플러그인 `OnLoad`는 `PluginManager.PluginOnLoad`(internal static)이
///     플러그인별로 try/catch 로 감싸 호출한다. 예외 시 `MessageBoxEx` 모달을
///     띄우므로, 이 하네스는 모달을 띄우지 않기 위해 리플렉션으로 등록된
///     인스턴스의 `OnLoad`를 직접 호출하되 PluginManager와 동일한
///     플러그인별 격리(한 플러그인의 예외가 다음 플러그인을 막지 않음)를
///     유지한다. 모달 미사용 사유는 `onload_partial` 케이스에 명시한다.
///
/// `PluginContext` 생성자/프로바이더(`PluginContextProvider`)는 모두 internal 이고
/// `InternalsVisibleTo("WzComparerR2")` 한정이라, 이 하네스는
/// `Reflection.Emit` 으로 내부 인터페이스를 구현하는 프로바이더를 만들어
/// non-public 생성자를 호출해 실제 `PluginContext` 인스턴스를 사용한다.
/// </summary>
internal static class PluginRibbonLiveCapture
{
    // ------------------------------------------------------------------ Run

    public static object Run()
    {
        List<object> cases = null;
        Exception failed = null;
        var t = new Thread(() =>
        {
            try { cases = RunOnSta(); }
            catch (Exception ex) { failed = ex; }
        });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        if (failed != null)
            throw failed;
        return cases.ToArray();
    }

    private static List<object> RunOnSta()
    {
        var cases = new List<object>();

        // 케이스 0~3: 호스트 A (6회 AddRibbonBar + 덤프 + 클릭 순서)
        using (var host = BuildHost())
        {
            // 새 RibbonBar 기본 크기 (실측 — Rust 모델의 width 파라미터와 다름)
            var probe = new RibbonBar();
            int probeW = probe.Width, probeH = probe.Height;

            var calls = new List<object>();
            foreach (var (tab, text) in FixtureCalls)
            {
                calls.Add(AddOne(host, tab, text));
            }
            Application.DoEvents();

            cases.Add(new
            {
                id = 0,
                kind = "ribbon_collections",
                default_new_bar_size = new { width = probeW, height = probeH },
                tabs = DumpTabs(host),
                panels_in_ribbon = DumpPanelsInRibbon(host),
                panels = DumpPanels(host, includeItems: false),
            });

            cases.Add(new
            {
                id = 1,
                kind = "ui_reflection",
                calls = calls.ToArray(),
            });

            cases.Add(new
            {
                id = 2,
                kind = "control_dump",
                form_controls = DumpControlChildren(host.Form),
                ribbon = new
                {
                    name = host.Rc.Name,
                    dock = host.Rc.Dock.ToString(),
                    size = new { width = host.Rc.Width, height = host.Rc.Height },
                    expanded = host.Rc.Expanded,
                    controls_count = host.Rc.Controls.Count,
                },
                panels = DumpPanels(host, includeItems: true),
            });

            cases.Add(ClickOrderCase(host));
        }

        // 케이스 4: 호스트 B (OnLoad 예외 부분 주입 상태)
        using (var host = BuildHost())
        {
            cases.Add(OnLoadPartialCase(host));
        }

        return cases;
    }

    // ------------------------------------------------------------- fixture

    // Rust fixture(plugin_ribbon_input.json)와 같은 3패널/6호출.
    private static readonly (string Tab, (string Text, int X, int Y, int W, int H)[] Bars)[] FixturePanels =
    {
        ("Plugin", new[] { ("Base", 0, 5, 120, 24) }),
        ("Tools", new[] { ("T0", 10, 2, 40, 18) }),
        ("Empty", Array.Empty<(string, int, int, int, int)>()),
    };

    private static readonly (string Tab, string Text)[] FixtureCalls =
    {
        ("Plugin", "A"),
        ("plugin", "B"),
        ("Tools", "C"),
        ("Missing", "D"),
        ("Plugin", "E"),
        ("Empty", "F"),
    };

    // ---------------------------------------------------------------- host

    private sealed class Host : IDisposable
    {
        public Office2007RibbonForm Form;
        public RibbonControl Rc;
        public Dictionary<string, RibbonPanel> Panels = new Dictionary<string, RibbonPanel>(StringComparer.OrdinalIgnoreCase);
        public object Provider;
        public Type ProviderType;
        public PluginContext Ctx;

        public void Dispose()
        {
            try { Ctx = null; }
            catch { }
        }
    }

    private static Host BuildHost()
    {
        var form = new Office2007RibbonForm { Size = new Size(1024, 768) };
        var rc = new RibbonControl
        {
            Name = "ribbonControl1",
            Dock = DockStyle.Top,
            Size = new Size(740, 153),
            Expanded = true,
        };
        form.Controls.Add(rc);

        var host = new Host { Form = form, Rc = rc };
        foreach (var (tab, bars) in FixturePanels)
        {
            var panel = new RibbonPanel
            {
                Name = "ribbonPanel_" + tab,
                Dock = DockStyle.Fill,
                Visible = true,
            };
            rc.Controls.Add(panel);
            var tabItem = new RibbonTabItem { Tag = tab, Text = tab, Panel = panel };
            rc.Items.Add(tabItem);
            foreach (var (text, x, y, w, h) in bars)
            {
                var bar = new RibbonBar
                {
                    Text = text,
                    Name = "bar_" + text,
                    Location = new Point(x, y),
                    Size = new Size(w, h),
                    Dock = DockStyle.Left,
                };
                bar.Items.Add(new ButtonItem { Text = text + "Btn", Name = "btn_" + text });
                panel.Controls.Add(bar);
            }
            host.Panels[tab] = panel;
        }

        // 높이 우선 핸들 생성 + 메시지 펌프 (RibbonControl 레이아웃 트리거)
        form.CreateControl();
        rc.CreateControl();
        Application.DoEvents();

        host.Provider = BuildProvider(form, out host.ProviderType);
        host.Ctx = NewContext(host.ProviderType, host.Provider);
        return host;
    }

    // ------------------------------------------------- PluginContext (reflection)

    private static PluginContext NewContext(Type providerType, object provider)
    {
        var iface = typeof(PluginContext).Assembly.GetType("WzComparerR2.PluginBase.PluginContextProvider", throwOnError: true);
        var ctor = typeof(PluginContext).GetConstructor(
            BindingFlags.NonPublic | BindingFlags.Instance, null, new[] { iface }, null);
        if (ctor == null)
            throw new InvalidOperationException("PluginContext(PluginContextProvider) internal ctor not found");
        return (PluginContext)ctor.Invoke(new object[] { provider });
    }

    /// <summary>
    /// internal interface `PluginContextProvider`를 Reflection.Emit 으로 구현.
    /// `MainForm`만 실제 호스트 폼을 반환하고, 나머지 멤버는 null/빈 리스트,
    /// 이벤트는 실제 델리게이트 저장 + `Raise_*` 메서드로 발화한다.
    /// (PluginContext가 AddRibbonBar/이벤트 전달에서 실제로 닿는 경로는
    ///  MainForm + 5개 이벤트뿐이다.)
    /// 동적 어셈블리는 `WzComparerR2.PluginBase/Properties/AssemblyInfo.cs`의
    /// `[assembly: InternalsVisibleTo("WzComparerR2")]` 와 이름을 맞춰
    /// internal 인터페이스 구현의 접근성 검사를 통과한다.
    /// </summary>
    private static object BuildProvider(Office2007RibbonForm form, out Type providerType)
    {
        var iface = typeof(PluginContext).Assembly.GetType("WzComparerR2.PluginBase.PluginContextProvider", throwOnError: true);
        var asm = AssemblyBuilder.DefineDynamicAssembly(new AssemblyName("WzComparerR2"), AssemblyBuilderAccess.Run);
        var mod = asm.DefineDynamicModule("WzComparerR2");
        var tb = mod.DefineType("PluginRibbonLiveProvider", TypeAttributes.Public | TypeAttributes.Class, typeof(object));
        tb.AddInterfaceImplementation(iface);

        var fields = new Dictionary<string, FieldBuilder>();
        foreach (var prop in iface.GetProperties())
        {
            var fb = tb.DefineField("_" + prop.Name, prop.PropertyType, FieldAttributes.Private);
            fields[prop.Name] = fb;
            var getter = tb.DefineMethod("get_" + prop.Name,
                MethodAttributes.Public | MethodAttributes.Virtual | MethodAttributes.Final |
                MethodAttributes.HideBySig | MethodAttributes.NewSlot,
                prop.PropertyType, Type.EmptyTypes);
            var il = getter.GetILGenerator();
            if (prop.Name == "LoadedWz")
            {
                var listType = typeof(List<>).MakeGenericType(prop.PropertyType.GetGenericArguments()[0]);
                il.Emit(OpCodes.Newobj, listType.GetConstructor(Type.EmptyTypes));
            }
            else
            {
                il.Emit(OpCodes.Ldarg_0);
                il.Emit(OpCodes.Ldfld, fb);
            }
            il.Emit(OpCodes.Ret);
            tb.DefineMethodOverride(getter, prop.GetMethod);
        }

        foreach (var evt in iface.GetEvents())
        {
            var fb = tb.DefineField("_ev_" + evt.Name, evt.EventHandlerType, FieldAttributes.Private);

            var add = tb.DefineMethod("add_" + evt.Name,
                MethodAttributes.Public | MethodAttributes.Virtual | MethodAttributes.Final |
                MethodAttributes.HideBySig | MethodAttributes.NewSlot,
                typeof(void), new[] { evt.EventHandlerType });
            var ilAdd = add.GetILGenerator();
            ilAdd.Emit(OpCodes.Ldarg_0);
            ilAdd.Emit(OpCodes.Ldarg_0);
            ilAdd.Emit(OpCodes.Ldfld, fb);
            ilAdd.Emit(OpCodes.Ldarg_1);
            ilAdd.Emit(OpCodes.Call, typeof(Delegate).GetMethod("Combine", new[] { typeof(Delegate), typeof(Delegate) }));
            ilAdd.Emit(OpCodes.Castclass, evt.EventHandlerType);
            ilAdd.Emit(OpCodes.Stfld, fb);
            ilAdd.Emit(OpCodes.Ret);
            tb.DefineMethodOverride(add, evt.GetAddMethod());

            var remove = tb.DefineMethod("remove_" + evt.Name,
                MethodAttributes.Public | MethodAttributes.Virtual | MethodAttributes.Final |
                MethodAttributes.HideBySig | MethodAttributes.NewSlot,
                typeof(void), new[] { evt.EventHandlerType });
            var ilRem = remove.GetILGenerator();
            ilRem.Emit(OpCodes.Ldarg_0);
            ilRem.Emit(OpCodes.Ldarg_0);
            ilRem.Emit(OpCodes.Ldfld, fb);
            ilRem.Emit(OpCodes.Ldarg_1);
            ilRem.Emit(OpCodes.Call, typeof(Delegate).GetMethod("Remove", new[] { typeof(Delegate), typeof(Delegate) }));
            ilRem.Emit(OpCodes.Castclass, evt.EventHandlerType);
            ilRem.Emit(OpCodes.Stfld, fb);
            ilRem.Emit(OpCodes.Ret);
            tb.DefineMethodOverride(remove, evt.GetRemoveMethod());

            var raise = tb.DefineMethod("Raise_" + evt.Name, MethodAttributes.Public, typeof(void), Type.EmptyTypes);
            var ilR = raise.GetILGenerator();
            var lblEnd = ilR.DefineLabel();
            ilR.Emit(OpCodes.Ldarg_0);
            ilR.Emit(OpCodes.Ldfld, fb);
            ilR.Emit(OpCodes.Brfalse, lblEnd);
            ilR.Emit(OpCodes.Ldarg_0);
            ilR.Emit(OpCodes.Ldfld, fb);
            ilR.Emit(OpCodes.Ldnull);
            var argsType = evt.EventHandlerType.GetGenericArguments()[0];
            ilR.Emit(OpCodes.Ldnull);
            ilR.Emit(OpCodes.Newobj, argsType.GetConstructors()[0]);
            ilR.Emit(OpCodes.Callvirt, evt.EventHandlerType.GetMethod("Invoke"));
            ilR.MarkLabel(lblEnd);
            ilR.Emit(OpCodes.Ret);
        }

        var ctor = tb.DefineConstructor(MethodAttributes.Public, CallingConventions.Standard, new[] { typeof(Office2007RibbonForm) });
        var ilC = ctor.GetILGenerator();
        ilC.Emit(OpCodes.Ldarg_0);
        ilC.Emit(OpCodes.Call, typeof(object).GetConstructor(Type.EmptyTypes));
        ilC.Emit(OpCodes.Ldarg_0);
        ilC.Emit(OpCodes.Ldarg_1);
        ilC.Emit(OpCodes.Stfld, fields["MainForm"]);
        ilC.Emit(OpCodes.Ret);

        providerType = tb.CreateType();
        return Activator.CreateInstance(providerType, form);
    }

    // ------------------------------------------------------------ AddRibbonBar

    private static object AddOne(Host host, string tab, string text)
    {
        try
        {
            var bar = host.Ctx.AddRibbonBar(tab, text);
            var panel = bar.Parent as RibbonPanel;
            var index = -1;
            if (panel != null)
            {
                for (int i = 0; i < panel.Controls.Count; i++)
                    if (ReferenceEquals(panel.Controls[i], bar)) { index = i; break; }
            }
            return new
            {
                tab,
                text,
                ok = true,
                error_type = (string)null,
                error_message = (string)null,
                bar = new
                {
                    parent_type = bar.Parent != null ? bar.Parent.GetType().Name : null,
                    parent_name = bar.Parent != null ? bar.Parent.Name : null,
                    index_in_panel_controls = index,
                    panel_controls_count = panel != null ? panel.Controls.Count : -1,
                    dock = bar.Dock.ToString(),
                    visible = bar.Visible,
                    x = bar.Location.X,
                    y = bar.Location.Y,
                    width = bar.Width,
                    height = bar.Height,
                },
            };
        }
        catch (Exception ex)
        {
            return new
            {
                tab,
                text,
                ok = false,
                error_type = ex.GetType().Name,
                error_message = ex.Message,
                bar = (object)null,
            };
        }
    }

    // --------------------------------------------------------------- dumps

    private static object[] DumpTabs(Host host)
    {
        var list = new List<object>();
        foreach (BaseItem item in host.Rc.Items)
        {
            if (item is RibbonTabItem tabItem)
            {
                list.Add(new
                {
                    tag = tabItem.Tag != null ? tabItem.Tag.ToString() : null,
                    text = tabItem.Text,
                    panel_name = tabItem.Panel != null ? tabItem.Panel.Name : null,
                });
            }
        }
        return list.ToArray();
    }

    private static object[] DumpPanelsInRibbon(Host host)
    {
        var list = new List<object>();
        foreach (Control c in host.Rc.Controls)
            list.Add(new { name = c.Name, type = c.GetType().Name });
        return list.ToArray();
    }

    private static object[] DumpControlChildren(Control parent)
    {
        var list = new List<object>();
        foreach (Control c in parent.Controls)
        {
            list.Add(new
            {
                name = c.Name,
                type = c.GetType().Name,
                parent_name = c.Parent != null ? c.Parent.Name : null,
                dock = c.Dock.ToString(),
                visible = c.Visible,
                controls_count = c.Controls.Count,
            });
        }
        return list.ToArray();
    }

    private static object[] DumpPanels(Host host, bool includeItems)
    {
        // Rc.Controls 순서(패널 순서)대로 덤프 — 사전 순서가 아니라 실제 순서.
        var list = new List<object>();
        foreach (Control c in host.Rc.Controls)
        {
            if (!(c is RibbonPanel panel))
                continue;
            var bars = new List<object>();
            foreach (Control bc in panel.Controls)
            {
                if (!(bc is RibbonBar bar))
                    continue;
                var barObj = new
                {
                    text = bar.Text,
                    name = bar.Name,
                    x = bar.Location.X,
                    y = bar.Location.Y,
                    width = bar.Width,
                    height = bar.Height,
                    parent_type = bar.Parent != null ? bar.Parent.GetType().Name : null,
                    parent_name = bar.Parent != null ? bar.Parent.Name : null,
                    dock = bar.Dock.ToString(),
                    visible = bar.Visible,
                    items = includeItems ? DumpBarItems(bar) : null,
                };
                bars.Add(barObj);
            }
            list.Add(new
            {
                tab = panel.Name.Replace("ribbonPanel_", ""),
                name = panel.Name,
                controls_count = panel.Controls.Count,
                dock = panel.Dock.ToString(),
                visible = panel.Visible,
                bars = bars.ToArray(),
            });
        }
        return list.ToArray();
    }

    private static object[] DumpBarItems(RibbonBar bar)
    {
        var list = new List<object>();
        foreach (BaseItem item in bar.Items)
        {
            list.Add(new
            {
                type = item.GetType().Name,
                text = item.Text,
                name = item.Name,
                visible = item.Visible,
                enabled = item.Enabled,
                container_name = (item.ContainerControl as Control)?.Name,
            });
        }
        return list.ToArray();
    }

    // -------------------------------------------------- click -> event -> invalidate

    private static object ClickOrderCase(Host host)
    {
        var order = new List<string>();
        var bar = host.Ctx.AddRibbonBar("Plugin", "ClickBar");
        var btn = new ButtonItem { Text = "ClickBtn", Name = "clickBtn" };
        bar.Items.Add(btn);
        Application.DoEvents();

        var panel = host.Panels["Plugin"];
        bool paintObserved = false;
        panel.Paint += (s, e) => { paintObserved = true; };

        host.Ctx.SelectedNode1Changed += (s, e) =>
        {
            order.Add("context-event");
            panel.Invalidate(true);
            order.Add("invalidate");
        };
        btn.Click += (s, e) =>
        {
            order.Add("click");
            host.ProviderType.GetMethod("Raise_SelectedNode1Changed").Invoke(host.Provider, null);
        };

        btn.RaiseClick();
        Application.DoEvents();

        return new
        {
            id = 3,
            kind = "click_event_order",
            order = order.ToArray(),
            button = new { text = btn.Text, container_name = (btn.ContainerControl as Control)?.Name },
            paint_observed = paintObserved,
            note = "Invalidate(true) is issued on the panel inside the PluginContext SelectedNode1Changed handler. " +
                   "paint_observed is opportunistic only (headless host without Show(), no assertion on it).",
        };
    }

    // ------------------------------------------------------------ OnLoad 부분 상태

    private static object OnLoadPartialCase(Host host)
    {
        PluginLog.Reset();

        // 실제 PluginManager.LoadPlugin 경로로 발견+등록 (internal — 리플렉션)
        var loadPlugin = typeof(PluginManager).GetMethod("LoadPlugin", BindingFlags.NonPublic | BindingFlags.Static);
        var registered = (IEnumerable)loadPlugin.Invoke(null, new object[] { typeof(PluginRibbonLiveCapture).Assembly, host.Ctx });

        var loadedProp = typeof(PluginManager).GetProperty("LoadedPlugins", BindingFlags.NonPublic | BindingFlags.Static);
        var loaded = (IEnumerable)loadedProp.GetValue(null);

        var discovered = new List<object>();
        var invocations = new List<object>();
        var onLoad = typeof(PluginEntry).GetMethod("OnLoad", BindingFlags.NonPublic | BindingFlags.Instance);
        foreach (var info in loaded)
        {
            var inst = (PluginEntry)info.GetType().GetProperty("Instance").GetValue(info);
            string typeName = inst.GetType().FullName;
            string name = inst.Name;
            discovered.Add(new { type = typeName, name });
            try
            {
                onLoad.Invoke(inst, null);
                invocations.Add(new { type = typeName, name, status = "ok", error_message = (string)null });
            }
            catch (TargetInvocationException tie)
            {
                var inner = tie.InnerException;
                // PluginManager.PluginOnLoad 와 동일한 플러그인별 격리: 기록하고 다음으로.
                invocations.Add(new
                {
                    type = typeName,
                    name,
                    status = "error",
                    error_message = inner != null ? inner.GetType().Name + ": " + inner.Message : "unknown",
                });
            }
        }

        Application.DoEvents();
        var panelsAfter = DumpPanels(host, includeItems: true);

        return new
        {
            id = 4,
            kind = "onload_partial",
            discovered = discovered.ToArray(),
            invocations = invocations.ToArray(),
            log = PluginLog.Snapshot(),
            panels_after = panelsAfter,
            note = "PluginManager.PluginOnLoad(internal static)은 플러그인별 try/catch 후 " +
                   "MessageBoxEx 모달을 띄운다(PluginManager.cs:164-177). 이 하네스는 모달 행을 " +
                   "피하기 위해 등록된 인스턴스의 OnLoad를 리플렉션으로 직접 호출하되, " +
                   "동일한 플러그인별 격리(예외가 다음 플러그인을 막지 않음)를 유지한다. " +
                   "부분 주입 상태(예외 전에 추가된 바의 잔류)는 panels_after 로 기록한다.",
        };
    }

    // ------------------------------------------------------------ test plugins
    // (GoodPluginEntry/BadPluginEntry/AfterPluginEntry 는 파일 끝의 최상위
    //  public 타입 — PluginManager.LoadPlugin 이 GetExportedTypes() 로 발견해야
    //  하므로 internal 클래스에 중첩하면 발견되지 않는다.)
}

internal static class PluginLog
{
    private static readonly List<string> Entries = new List<string>();
    public static void Reset() { lock (Entries) Entries.Clear(); }
    public static void Add(string s) { lock (Entries) Entries.Add(s); }
    public static string[] Snapshot() { lock (Entries) return Entries.ToArray(); }
}

/// <summary>정상 플러그인: 바 1개 + 버튼 추가 후 종료.</summary>
public sealed class GoodPluginEntry : PluginEntry
{
    public GoodPluginEntry(PluginContext context) : base(context) { }
    protected override void OnLoad()
    {
        PluginLog.Add("good:onload:begin");
        var bar = Context.AddRibbonBar("Plugin", "Good1");
        bar.Items.Add(new ButtonItem { Text = "GoodBtn", Name = "goodBtn" });
        PluginLog.Add("good:bar-added");
        var panel = bar.Parent as RibbonPanel;
        if (panel != null) panel.Invalidate(true);
        PluginLog.Add("good:onload:end");
    }
}

/// <summary>바 1개를 추가한 뒤 예외를 던진다 — 부분 주입 상태의 핵심 케이스.</summary>
public sealed class BadPluginEntry : PluginEntry
{
    public BadPluginEntry(PluginContext context) : base(context) { }
    protected override void OnLoad()
    {
        PluginLog.Add("bad:onload:begin");
        var bar = Context.AddRibbonBar("Tools", "Bad1");
        bar.Items.Add(new ButtonItem { Text = "BadBtn", Name = "badBtn" });
        PluginLog.Add("bad:bar-added");
        throw new InvalidOperationException("boom-from-bad-plugin");
    }
}

/// <summary>Bad 다음에 실행돼도 격리 루프가 계속됨을 증명한다.</summary>
public sealed class AfterPluginEntry : PluginEntry
{
    public AfterPluginEntry(PluginContext context) : base(context) { }
    protected override void OnLoad()
    {
        PluginLog.Add("after:onload:begin");
        var bar = Context.AddRibbonBar("Plugin", "After1");
        PluginLog.Add("after:bar-added");
        PluginLog.Add("after:onload:end");
    }
}
#endif
