using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows.Forms;
using System.Xml;
using ICSharpCode.TextEditor;
using ICSharpCode.TextEditor.Document;

/// <summary>
/// `LuaConsole` 에디터 캡처 (#17 검증 항목 06).
///
/// 원본 경로(`WzComparerR2.LuaConsole`):
///   - `FrmLuaEditor` : `TextEditorControl` + `SetHighlighting("Lua")`.
///     `HighlightingManager` 에 `ISyntaxModeFileProvider`(`Lua.xshd` 리소스)로 등록.
///   - `Resources/Lua.xshd` : 문법 강조 규칙 (Span/MarkPrevious/KeyWords/Digits).
///   - `LuaSandbox` : NLua 1.7.3 + `RegisterLuaDelegateType` +
///     (`GlobalFindNodeFunction` → `LuaDelegate` 핸들러) + `each()` 프렐류드.
///   - `FrmConsole` / `FrmLuaEditor` Designer : 콘솔 폼 레이아웃/폰트/색 원본값.
///
/// 여기서는 원본 예제 lua 5종 + `Lua/CLRPackage.lua` 를 실제
/// `TextEditorControl` (STA 스레드)에 로드해 단어 단위(HighlightingStrategy.
/// MarkTokens → LineSegment.Words) 세그먼트 (start, length, color, style) 를
/// 덤프한다. 스크립트 원문은 fixture 에 넣지 않고 파일명 + raw bytes 의
/// SHA-256 으로만 식별한다 (TextWord 의 `.Word` 텍스트는 덤프하지 않는다).
///
/// TextEditor 의 공백 단어(Space/Tab)는 오프셋 값(`Offset == 0`)이 라인 상단
/// 으로 고정된 더미 토큰이라 세그먼트에서 제외한다 (실제로 렌더된 구간이 아니며
/// 원본 `TextView` 도 이러한 단어를 그리지 않는다).
///
/// 의존성 메모:
///   - `ICSharpCode.TextEditor` 와 `NLua` 는 원본 csproj 와 동일하게
///     NuGet `PackageReference` 로 참조한다 (원본 `References\` 폴더에는 없다).
///   - 네이티브 `lua54.dll` 은 KeraLua 1.4.1(NLua 전이)의 win-x64 런타임
///     에셋이다. NLua 가 더 이상 KeraLua 의 수동 복사(xcopy 를 통한
///     PostBuildNet6)를 하지 않아도, `<RuntimeIdentifier>win-x64</RuntimeIdentifier>`
///     로 출력 루트에 복사된다. 네이티브가 없으면 케이스 `error` 로 남긴다.
///   - 자동완성은 원본 구조상 캡처 불가다: `ICSharpCode.TextEditor` 의
///     `Gui.CompletionWindow.CodeCompletionWindow` 는 존재하지만 원본 버튼
///     `CodeCompletionWindow` 를 실제로 보여주는 코드가 luaConsole 쪽에는 없다
///     (IDE 레벨 데이터 프로바이더를 주입하지 않음).
/// </summary>
internal static class LuaEditorCapture
{
    private const string DefaultConsoleDir = @"C:\Users\jwseo\puhaha\WzComparerR2\WzComparerR2.LuaConsole";

    // 원본 예제(Examples 5종) + Lua/CLRPackage.lua. 고정 목록이라 순서가 결정적이다.
    private static readonly (string FileName, string RelativePath)[] Corpus =
    {
        ("DumpAnimations.lua", @"Examples\DumpAnimations.lua"),
        ("DumpImages.lua", @"Examples\DumpImages.lua"),
        ("DumpSounds.lua", @"Examples\DumpSounds.lua"),
        ("DumpXml.lua", @"Examples\DumpXml.lua"),
        ("Helper.lua", @"Examples\Helper.lua"),
        ("CLRPackage.lua", @"Lua\CLRPackage.lua"),
    };

    // 원본 LuaSandbox.InitLuaEnv 의 each() 프렐류드와 같다.
    // WzLib 타입 의존 부분을 제외하면 CLR 브리지 부분은 그대로 실행 가능하다.
    private const string EachPrelude = @"
local t_IEnumerable = {}
t_IEnumerable.typeRef = luanet.import_type('System.Collections.IEnumerable')
t_IEnumerable.GetEnumerator = luanet.get_method_bysig(t_IEnumerable.typeRef, 'GetEnumerator')
local t_IEnumerator = {}
t_IEnumerator.typeRef = luanet.import_type('System.Collections.IEnumerator')
t_IEnumerator.MoveNext = luanet.get_method_bysig(t_IEnumerator.typeRef, 'MoveNext')
t_IEnumerator.get_Current = luanet.get_method_bysig(t_IEnumerator.typeRef, 'get_Current')
function each(userData)
  if type(userData) == 'userdata' then
    local i = 0
    local ienum = t_IEnumerable.GetEnumerator(userData)
    return function()
      if ienum and t_IEnumerator.MoveNext(ienum) then
        i = i + 1
        return i, t_IEnumerator.get_Current(ienum)
      end
      return nil, nil
    end
  end
end
";

    public static object Run()
    {
        string consoleDir = Environment.GetEnvironmentVariable("WZ_LUA_CONSOLE_DIR") ?? DefaultConsoleDir;
        string examplesDir = Environment.GetEnvironmentVariable("WZ_LUA_EXAMPLES_DIR");
        byte[] xshdBytes = LoadXshdBytes();
        object layout = ParseDesignerLayout(consoleDir);

        return RunOnSta(() =>
        {
            Application.EnableVisualStyles();
            HighlightingManager.Manager.AddSyntaxModeFileProvider(new LuaXshdProvider(xshdBytes));
            var strategy = HighlightingManager.Manager.FindHighlighter("Lua") as DefaultHighlightingStrategy;

            var cases = new List<object>();
            cases.Add(XshdRulesCase(0, xshdBytes, strategy));

            int id = 1;
            foreach (var (fileName, rel) in Corpus)
            {
                string dir = consoleDir;
                if (examplesDir != null && rel.StartsWith("Examples\\", StringComparison.Ordinal))
                    dir = examplesDir;
                cases.Add(CaptureScript(id++, fileName, Path.Combine(dir, rel), layout));
            }

            cases.Add(CaptureDelegateProbe(id, layout));
            return cases.ToArray();
        });
    }

    private static byte[] LoadXshdBytes()
    {
        using var stream = typeof(Program).Assembly
            .GetManifestResourceStream("WindowsCapture.Resources.Lua.xshd");
        if (stream == null)
            throw new InvalidOperationException("embedded Lua.xshd not found");
        using var ms = new MemoryStream();
        stream.CopyTo(ms);
        return ms.ToArray();
    }

    private static object XshdRulesCase(int id, byte[] xshdBytes, DefaultHighlightingStrategy strategy)
    {
        var doc = new XmlDocument();
        doc.Load(new MemoryStream(xshdBytes, false));
        var root = doc.DocumentElement;

        var xshd = new Dictionary<string, object>
        {
            ["name"] = root.GetAttribute("name"),
            ["extensions"] = root.GetAttribute("extensions"),
            ["sha256"] = Sha256Hex(xshdBytes),
        };

        var digitsEl = root.SelectSingleNode("Digits") as XmlElement;
        xshd["digits"] = digitsEl == null
            ? null
            : new Dictionary<string, object>
            {
                ["color_name"] = digitsEl.GetAttribute("color"),
                ["bold"] = ToBool(digitsEl.GetAttribute("bold")),
                ["italic"] = ToBool(digitsEl.GetAttribute("italic")),
            };

        var delimitersEl = root.SelectSingleNode("RuleSets/RuleSet/Delimiters") as XmlElement;
        xshd["delimiters"] = delimitersEl == null || string.IsNullOrEmpty(delimitersEl.InnerText)
            ? null
            : delimitersEl.InnerText;

        var spans = new List<object>();
        foreach (XmlElement el in root.SelectNodes("RuleSets/RuleSet/Span"))
        {
            spans.Add(new Dictionary<string, object>
            {
                ["name"] = el.GetAttribute("name"),
                ["begin"] = ChildText(el, "Begin"),
                ["end"] = ChildText(el, "End"),
                ["stop_at_eol"] = ToBoolOrNull(el.GetAttribute("stopateol")),
                ["escape_character"] = AttrOrNull(el, "escapecharacter"),
                ["color_name"] = AttrOrNull(el, "color"),
                ["bold"] = ToBool(el.GetAttribute("bold")),
                ["italic"] = ToBool(el.GetAttribute("italic")),
            });
        }
        xshd["spans"] = spans.ToArray();

        var markPrevEl = root.SelectSingleNode("RuleSets/RuleSet/MarkPrevious") as XmlElement;
        xshd["mark_previous"] = markPrevEl == null
            ? null
            : new Dictionary<string, object>
            {
                ["char"] = markPrevEl.InnerText.Trim(),
                ["color_name"] = markPrevEl.GetAttribute("color"),
                ["bold"] = ToBool(markPrevEl.GetAttribute("bold")),
                ["italic"] = ToBool(markPrevEl.GetAttribute("italic")),
            };

        var keywords = new List<object>();
        foreach (XmlElement el in root.SelectNodes("RuleSets/RuleSet/KeyWords"))
        {
            var dict = new Dictionary<string, object>
            {
                ["name"] = el.GetAttribute("name"),
                ["color_name"] = AttrOrNull(el, "color"),
                ["bold"] = ToBool(el.GetAttribute("bold")),
                ["italic"] = ToBool(el.GetAttribute("italic")),
                ["words"] = el.SelectNodes("Key").OfType<XmlElement>()
                    .Select(k => k.GetAttribute("word")).ToArray(),
            };
            keywords.Add(dict);
        }
        xshd["keywords"] = keywords.ToArray();

        return new
        {
            id,
            kind = "xshd_rules",
            file = "Lua.xshd",
            status = "ok",
            xshd,
            strategy = strategy == null
                ? null
                : (object)new
                {
                    name = strategy.Name,
                    extensions = strategy.Extensions,
                    digit_color_argb = ArgBOrNull(strategy.DigitColor),
                    default_text_color_argb = ArgB(strategy.DefaultTextColor.Color),
                    environment_colors = strategy.EnvironmentColors
                        .Select(kv => kv.Key + "=" + ArgB(kv.Value.Color)).ToArray(),
                },
        };
    }

    private static object CaptureScript(int id, string fileName, string fullPath, object layout)
    {
        var emptySegments = Array.Empty<object>();
        var autocomplete = new
        {
            status = "unavailable",
            reason = "ICSharpCode.TextEditor has Gui.CompletionWindow.CodeCompletionWindow, but LuaConsole never sets a completion data provider and never shows it; no completion coordinates exist to capture.",
        };
        try
        {
            if (!File.Exists(fullPath))
            {
                return ErrorScriptCase(id, fileName, "file_not_found",
                    "not found: " + fullPath, layout, emptySegments);
            }

            byte[] bytes = File.ReadAllBytes(fullPath);
            bool bom = bytes.Length >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF;
            string source = Encoding.UTF8.GetString(bytes);
            if (source.Length > 0 && source[0] == '\uFEFF')
                source = source.Substring(1);

            using var editor = new TextEditorControl();
            editor.SetHighlighting("Lua");
            editor.Text = source;

            var doc = editor.Document;
            var strategy = doc.HighlightingStrategy as DefaultHighlightingStrategy;
            if (strategy != null)
                strategy.MarkTokens(doc);

            var segments = new List<object>();
            foreach (var line in doc.LineSegmentCollection)
            {
                foreach (var w in line.Words)
                {
                    // 공백(Space/Tab) 단어는 Offset==0 더미라 제외한다.
                    if (w.Type != TextWordType.Word || w.Length <= 0)
                        continue;
                    int start = line.Offset + w.Offset;
                    bool isDefault = w.Color == SystemColors.WindowText && !w.Bold && !w.Italic;
                    string color = isDefault ? null : ArgB(w.Color);
                    segments.Add(new
                    {
                        start,
                        length = w.Length,
                        color,
                        style = StyleOf(w.Bold, w.Italic),
                        default_color = isDefault,
                    });
                }
            }

            var tac = editor.ActiveTextAreaControl;
            var caret = tac.Caret;
            Point screen = new Point(-1, -1);
            bool screenOk = true;
            try { screen = caret.ScreenPosition; }
            catch { screenOk = false; }

            var selectionEntries = new List<object>();
            foreach (var sel in tac.SelectionManager.SelectionCollection)
            {
                selectionEntries.Add(new
                {
                    start_line = sel.StartPosition.Line,
                    start_column = sel.StartPosition.Column,
                    end_line = sel.EndPosition.Line,
                    end_column = sel.EndPosition.Column,
                    start_offset = doc.PositionToOffset(sel.StartPosition),
                    end_offset = doc.PositionToOffset(sel.EndPosition),
                });
            }

            int vVal = -1, vMax = -1, hVal = -1, hMax = -1;
            Point vTop = new Point(-1, -1);
            int firstVisible = -1, visibleCount = -1, fontHeight = -1;
            try { vVal = tac.VScrollBar.Value; } catch { /* unavailable */ }
            try { vMax = tac.VScrollBar.Maximum; } catch { /* unavailable */ }
            try { hVal = tac.HScrollBar.Value; } catch { /* unavailable */ }
            try { hMax = tac.HScrollBar.Maximum; } catch { /* unavailable */ }
            try { vTop = tac.TextArea.VirtualTop; } catch { /* unavailable */ }
            try
            {
                var tv = tac.TextArea.TextView;
                firstVisible = tv.FirstVisibleLine;
                visibleCount = tv.VisibleLineCount;
                fontHeight = tv.FontHeight;
            }
            catch { /* unavailable */ }

            return new
            {
                id,
                kind = "script",
                file = fileName,
                status = "ok",
                sha256 = Sha256Hex(bytes),
                utf8_bytes = bytes.Length,
                bom = bom,
                char_count = doc.TextLength,
                line_count = doc.TotalNumberOfLines,
                editor_font = new
                {
                    name = editor.Font.Name,
                    size_pt = editor.Font.Size,
                    style = editor.Font.Style.ToString(),
                },
                segments = segments.ToArray(),
                segment_count = segments.Count,
                caret = new
                {
                    line = caret.Line,
                    column = caret.Column,
                    offset = caret.Offset,
                    desired_column = caret.DesiredColumn,
                    pos_line = caret.Position.Line,
                    pos_column = caret.Position.Column,
                    screen_x = screenOk ? screen.X : -1,
                    screen_y = screenOk ? screen.Y : -1,
                    screen_available = screenOk,
                },
                selection = new
                {
                    has_selection = tac.SelectionManager.HasSomethingSelected,
                    count = selectionEntries.Count,
                    entries = selectionEntries.ToArray(),
                },
                scroll = new
                {
                    v_value = vVal,
                    v_max = vMax,
                    h_value = hVal,
                    h_max = hMax,
                    virtual_top_x = vTop.X,
                    virtual_top_y = vTop.Y,
                    first_visible_line = firstVisible,
                    visible_line_count = visibleCount,
                    font_height = fontHeight,
                },
                autocomplete,
                layout,
                delegate_result = (object)null,
            };
        }
        catch (Exception ex)
        {
            return ErrorScriptCase(id, fileName, ex.GetType().FullName, ex.Message, layout, emptySegments);
        }
    }

    private static object ErrorScriptCase(int id, string fileName, string errorType, string message,
        object layout, object[] emptySegments) => new
        {
            id,
            kind = "script",
            file = fileName,
            status = "error",
            error_type = errorType,
            error_message = message,
            segments = emptySegments,
            segment_count = 0,
            caret = (object)null,
            selection = (object)null,
            scroll = (object)null,
            autocomplete = new
            {
                status = "unavailable",
                reason = "script case failed before editor capture",
            },
            layout,
            delegate_result = (object)null,
        };

    // 원본 `WzComparerR2.GlobalFindNodeFunction(string) -> Wz_Node` 의 대응:
    // WzLib 을 참조하지 않으므로 동일한 형태의 프로브 델리게이트로
    // RegisterLuaDelegateType 경로를 실제로 실행 검증한다.
    // 핸들러는 원본 `LuaGlobalFindNodeFunctionHandler` 와 같은 패턴이다.
    internal delegate string LuaFindProbe(string path);

    internal sealed class LuaFindProbeHandler : NLua.Method.LuaDelegate
    {
        public string CallFunction(string path)
        {
            return (string)CallFunction(new object[] { path }, new object[] { path }, Array.Empty<int>());
        }
    }

    private sealed class LuaProbeEnvironment
    {
        private readonly StringBuilder _buffer = new StringBuilder();

        public void Write(object value)
        {
            if (value != null)
                _buffer.Append(value.ToString());
        }

        public void WriteLine(object value)
        {
            if (value != null)
                _buffer.Append(value.ToString());
            _buffer.Append(Environment.NewLine);
        }

        public string Buffer => _buffer.ToString();
    }

    private static object CaptureDelegateProbe(int id, object layout)
    {
        var result = new Dictionary<string, object>
        {
            ["lua54_dll_present"] = File.Exists(Path.Combine(AppContext.BaseDirectory, "lua54.dll")),
            ["nLua_version"] = typeof(NLua.Lua).Assembly.GetName().Version.ToString(),
            ["keraLua_version"] = typeof(KeraLua.Lua).Assembly.GetName().Version.ToString(),
        };
        try
        {
            using (var lua = new NLua.Lua())
            {
                lua.State.Encoding = Encoding.UTF8;
                lua.LoadCLRPackage();
                var env = new LuaProbeEnvironment();
                lua["env"] = env;
                lua.DoString(EachPrelude);
                lua.RegisterLuaDelegateType(typeof(LuaFindProbe), typeof(LuaFindProbeHandler));
                lua.DoString("probeFn = function(s) return 'probe:' .. s end");

                var del = (LuaFindProbe)lua.GetFunction(typeof(LuaFindProbe), "probeFn");
                string probeResult = del("zones/000010000");

                lua["__list"] = new List<string> { "a", "b" };
                lua.DoString("acc = '' for i, v in each(__list) do acc = acc .. i .. '=' .. tostring(v) .. ';' end");
                var eachList = lua["acc"] as string;

                var rejected = lua.DoString("return select('#', each({1,2,3}))");

                lua.DoString("env:WriteLine('probe-ok')");

                result["load_clr_package"] = true;
                result["each_prelude_ok"] = true;
                result["register_delegate_type_ok"] = true;
                result["delegate_input"] = "zones/000010000";
                result["delegate_result_value"] = probeResult;
                result["delegate_ok"] = probeResult == "probe:zones/000010000";
                result["each_list_result"] = eachList;
                result["each_rejects_non_userdata"] = Convert.ToInt32(rejected[0]) == 0;
                result["env_write_ok"] = env.Buffer.Contains("probe-ok");
            }

            return new Dictionary<string, object>
            {
                ["id"] = id,
                ["kind"] = "delegate_probe",
                ["file"] = null,
                ["status"] = "ok",
                ["delegate_result"] = result,
                ["layout"] = layout,
            };
        }
        catch (Exception ex)
        {
            result["error_type"] = ex.GetType().FullName;
            result["error_message"] = ex.Message;
            return new Dictionary<string, object>
            {
                ["id"] = id,
                ["kind"] = "delegate_probe",
                ["file"] = null,
                ["status"] = "error",
                ["delegate_result"] = result,
                ["layout"] = layout,
            };
        }
    }

    private static object ParseDesignerLayout(string consoleDir)
    {
        string consoleDesigner = Path.Combine(consoleDir, "FrmConsole.Designer.cs");
        string editorDesigner = Path.Combine(consoleDir, "FrmLuaEditor.Designer.cs");
        if (!File.Exists(consoleDesigner) || !File.Exists(editorDesigner))
        {
            return new
            {
                status = "unavailable",
                reason = "designer files not found under " + consoleDir,
            };
        }

        return new
        {
            status = "ok",
            forms = new[]
            {
                ParseDesignerFile("FrmConsole", File.ReadAllText(consoleDesigner)),
                ParseDesignerFile("FrmLuaEditor", File.ReadAllText(editorDesigner)),
            },
        };
    }

    private static object ParseDesignerFile(string formName, string text)
    {
        var rx = new Regex(
            @"this\.(?:(?<name>[A-Za-z_][A-Za-z0-9_]*)\.)?(?<prop>Location|Size|Font|Text|Name|ClientSize|SelectedTabFont|Dock|Multiline|ScrollBars|SymbolColor|AutoScaleDimensions|AutoScaleMode|TabIndex)\s*=\s*(?<val>[^;]+);");
        var order = new List<string>();
        var map = new Dictionary<string, Dictionary<string, string>>();
        foreach (Match m in rx.Matches(text))
        {
            string name = m.Groups["name"].Success ? m.Groups["name"].Value : "(form)";
            string prop = m.Groups["prop"].Value;
            string val = m.Groups["val"].Value.Trim();
            if (!map.TryGetValue(name, out var props))
            {
                props = new Dictionary<string, string>();
                map[name] = props;
                order.Add(name);
            }
            props[prop] = val;
        }

        var controls = new List<object>();
        foreach (var name in order)
            controls.Add(new { name, properties = map[name] });

        return new { form = formName, controls = controls.ToArray() };
    }

    /// <summary>
    /// 원본 `AppSyntaxModeProvider` (LuaConsole) 와 동일한 공급자:
    /// `Lua.xshd` 는 리소스로 갖고, `SyntaxMode("Lua.xshd", "Lua", "*.lua")` 로
    /// `HighlightingManager` 에 등록한다.
    /// </summary>
    private sealed class LuaXshdProvider : ISyntaxModeFileProvider
    {
        private readonly byte[] _xshd;
        private readonly List<SyntaxMode> _modes;

        public LuaXshdProvider(byte[] xshd)
        {
            _xshd = xshd;
            _modes = new List<SyntaxMode> { new SyntaxMode("Lua.xshd", "Lua", "*.lua") };
        }

        public ICollection<SyntaxMode> SyntaxModes => _modes;

        public void UpdateSyntaxModeList()
        {
        }

        public XmlTextReader GetSyntaxModeFile(SyntaxMode syntaxMode)
        {
            if (Path.GetFileNameWithoutExtension(syntaxMode.FileName) != "Lua")
                return null;
            return new XmlTextReader(new MemoryStream(_xshd, false));
        }
    }

    private static T RunOnSta<T>(Func<T> func)
    {
        Exception captured = null;
        T result = default;
        var thread = new Thread(() =>
        {
            try { result = func(); }
            catch (Exception ex) { captured = ex; }
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        thread.Join();
        if (captured != null)
            throw new InvalidOperationException("luaeditor STA capture failed: " + captured.Message, captured);
        return result;
    }

    private static string ChildText(XmlElement parent, string name)
    {
        var el = parent.SelectSingleNode(name) as XmlElement;
        return el == null ? null : el.InnerText;
    }

    private static string AttrOrNull(XmlElement el, string name)
    {
        string v = el.GetAttribute(name);
        return string.IsNullOrEmpty(v) ? null : v;
    }

    private static bool ToBool(string v) => bool.TryParse(v, out bool b) && b;

    private static bool? ToBoolOrNull(string v) => string.IsNullOrEmpty(v) ? null : ToBool(v);

    private static string ArgB(Color c) => "#" + c.A.ToString("X2") + c.R.ToString("X2") +
        c.G.ToString("X2") + c.B.ToString("X2");

    private static string ArgBOrNull(HighlightColor hc) =>
        hc == null || !hc.HasForeground ? null : ArgB(hc.Color);

    private static string StyleOf(bool bold, bool italic) =>
        bold && italic ? "BoldItalic" : bold ? "Bold" : italic ? "Italic" : "Regular";

    private static string Sha256Hex(byte[] bytes)
    {
        using var sha = SHA256.Create();
        byte[] hash = sha.ComputeHash(bytes);
        var sb = new StringBuilder(hash.Length * 2);
        foreach (byte b in hash)
            sb.Append(b.ToString("x2", System.Globalization.CultureInfo.InvariantCulture));
        return sb.ToString();
    }
}
