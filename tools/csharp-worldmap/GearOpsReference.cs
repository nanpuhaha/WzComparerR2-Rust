using System.Globalization;
using System.Text;
using System.Text.Json;
using WzComparerR2.WzLib;
using CharaSim = WzComparerR2.CharaSim;

// `Gear.Upgrade` / `Gear.CombineProperties` / `Gear.Clone` 오라클.
//
// Rust `crates/wz-avatar/src/gear.rs` 의 `upgrade` / `combine_properties*` /
// `clone_memberwise` 와 같은 입력을 넣고 결과를 덤프한다.
//
// - `gearupgrade <Data>`: 실제 장비 41,120개에 실제 스크롤을 count 1/2/5 로
//   적용하고 파일별 SHA-256 + 샘플 행을 낸다.
// - `gearcombine <Data>`: 실제 `Props`/`PropsV5` 결합 해시 + 합성 조합 케이스
//   (모든 조합 키, object 값 타입, 중복 키, int 언박싱 실패).
// - `gearclone <Data>`: Clone 뒤 원본/복제 수정이 서로 미치는 영향 프로브.
// - `gearcombinev2`: `Gear.CombinePropertiesV2`(a718a32, 세트 툴팁용) 합성 케이스.
//   데이터가 필요 없다. Rust `crates/wz-avatar/tests/gear_combine_v2.rs` 가 읽는다.
static class GearOpsReference
{
    const char FS = '\u001f';
    const char RS = '\u001e';

    public static void Run(string[] args)
    {
        if (args[0] == "gearupgrade") Upgrade(args[1]);
        else if (args[0] == "gearcombine") Combine(args[1]);
        else if (args[0] == "gearclone") CloneProbe(args[1]);
        else if (args[0] == "gearcombinev2") CombineV2();
    }

    static void SigValue(StringBuilder sb, long value) =>
        sb.Append(value.ToString(CultureInfo.InvariantCulture)).Append(FS);

    static string Hex(byte[] bytes) => Convert.ToHexString(bytes).ToLowerInvariant();

    static string Sha256(StringBuilder sb) =>
        Hex(System.Security.Cryptography.SHA256.HashData(Encoding.UTF8.GetBytes(sb.ToString())));

    // ── 롤/스크롤 ──────────────────────────────────────────────────
    sealed class ScrollCase
    {
        public string File;
        public string Image;
        public int Id;
        public Wz_Node Info;
        public List<(int prop, string name, int value)> Props = new();

        public string NameSignature =>
            string.Join(",", Props.Select(p => p.name).OrderBy(n => n, StringComparer.Ordinal));
    }

    // `Item/Consume/Consume_*.wz` 에서 실제 스크롤(=`info` 에 속성 이름이 있는
    // 아이템)을 모은다. 파일/이미지/ID 순으로 정렬하고, 속성 이름 조합이
    // 겹치지 않는 것만 최대 12개 고른다 (장비×스크롤×count 조합을 과하게
    // 늘리지 않기 위해서).
    static List<ScrollCase> FindScrolls(string dataRoot)
    {
        var candidates = new List<ScrollCase>();
        var dir = Path.Combine(dataRoot, "Item", "Consume");
        foreach (var path in Directory.EnumerateFiles(dir, "Consume_*.wz")
                     .OrderBy(p => p, StringComparer.Ordinal))
        {
            var relative = Path.GetRelativePath(dataRoot, path).Replace('\\', '/');
            foreach (var (imageName, image) in GearModelReference.EnumerateImages(path))
            {
                foreach (Wz_Node itemNode in image.Nodes)
                {
                    if (!int.TryParse(itemNode.Text, out int id)) continue;
                    var info = itemNode.FindNodeByPath("info")?.ResolveUol();
                    if (info == null) continue;
                    var scroll = new ScrollCase { File = relative, Image = imageName, Id = id, Info = info };
                    foreach (Wz_Node sub in info.Nodes)
                    {
                        if (int.TryParse(sub.Text, out _)) continue;
                        if (!Enum.TryParse(sub.Text, true, out CharaSim.GearPropType prop)) continue;
                        if ((int)prop >= 100) continue;
                        int value;
                        try { value = Convert.ToInt32(sub.Value); }
                        catch { continue; }
                        scroll.Props.Add(((int)prop, prop.ToString(), value));
                    }
                    if (scroll.Props.Count > 0) candidates.Add(scroll);
                }
            }
        }
        candidates.Sort((a, b) =>
        {
            int cmp = string.CompareOrdinal(a.File, b.File);
            if (cmp != 0) return cmp;
            cmp = string.CompareOrdinal(a.Image, b.Image);
            return cmp != 0 ? cmp : a.Id.CompareTo(b.Id);
        });
        var seen = new HashSet<string>(StringComparer.Ordinal);
        var picked = new List<ScrollCase>();
        foreach (var scroll in candidates)
        {
            if (!seen.Add(scroll.NameSignature)) continue;
            picked.Add(scroll);
            if (picked.Count >= 12) break;
        }
        return picked;
    }

    static string UpgradeSignature(CharaSim.Gear gear)
    {
        var sb = new StringBuilder();
        SigValue(sb, gear.ScrollUp);
        bool hasTuc = gear.Props.TryGetValue(CharaSim.GearPropType.tuc, out int tuc);
        SigValue(sb, hasTuc ? 1 : 0);
        SigValue(sb, hasTuc ? tuc : 0);
        foreach (var kv in gear.Props.OrderBy(kv => (int)kv.Key))
        {
            SigValue(sb, (int)kv.Key);
            SigValue(sb, kv.Value);
        }
        return sb.ToString();
    }

    static object PropRows(IEnumerable<KeyValuePair<CharaSim.GearPropType, int>> props) =>
        props.OrderBy(kv => (int)kv.Key)
            .Select(kv => new object[] { (int)kv.Key, kv.Value })
            .ToList();

    // ── gearupgrade ───────────────────────────────────────────────
    static void Upgrade(string dataRoot)
    {
        var deps = new GearModelReference.Deps(dataRoot);
        var scrolls = FindScrolls(dataRoot);
        int[] counts = { 1, 2, 5 };
        var rows = new List<object>();
        var samples = new List<object>();
        long globalCases = 0;
        long totalGears = 0;

        foreach (var wz in GearModelReference.GearFiles(dataRoot))
        {
            var relative = Path.GetRelativePath(dataRoot, wz).Replace('\\', '/');
            var sb = new StringBuilder();
            int gears = 0;
            long cases = 0;
            foreach (var (imageName, image) in GearModelReference.EnumerateImages(wz))
            {
                var gear = GearModelReference.ParseWithoutIcons(image, deps);
                if (gear == null) continue;
                gears++;
                totalGears++;
                foreach (var scroll in scrolls)
                {
                    foreach (int count in counts)
                    {
                        var clone = (CharaSim.Gear)gear.Clone();
                        clone.Upgrade(scroll.Info, count);
                        sb.Append(UpgradeSignature(clone)).Append(RS);
                        if (globalCases % 997 == 0 && samples.Count < 40)
                        {
                            bool hasTuc = clone.Props.TryGetValue(CharaSim.GearPropType.tuc, out int tuc);
                            samples.Add(new
                            {
                                file = relative,
                                image = imageName,
                                scroll = scroll.Id,
                                count,
                                scroll_up = clone.ScrollUp,
                                has_tuc = hasTuc,
                                tuc = hasTuc ? tuc : 0,
                                props = PropRows(clone.Props),
                            });
                        }
                        cases++;
                        globalCases++;
                    }
                }
            }
            rows.Add(new
            {
                file = relative,
                gears,
                cases,
                sha256 = Sha256(sb),
            });
        }

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            counts,
            scrolls = scrolls.Select(s => new
            {
                file = s.File,
                image = s.Image,
                id = s.Id,
                info = s.Props.Select(p => new object[] { p.prop, p.name, p.value }).ToList(),
            }).ToList(),
            total_gears = totalGears,
            total_cases = globalCases,
            rows,
            samples,
        }));
    }

    // ── gearcombine ───────────────────────────────────────────────
    static void Combine(string dataRoot)
    {
        var deps = new GearModelReference.Deps(dataRoot);

        // 실제 `Props` / `PropsV5` 결합. 파일별 해시 + 샘플.
        var rows = new List<object>();
        var samples = new List<object>();
        long gears = 0;
        foreach (var wz in GearModelReference.GearFiles(dataRoot))
        {
            var relative = Path.GetRelativePath(dataRoot, wz).Replace('\\', '/');
            var sb = new StringBuilder();
            int count = 0;
            foreach (var (imageName, image) in GearModelReference.EnumerateImages(wz))
            {
                var gear = GearModelReference.ParseWithoutIcons(image, deps);
                if (gear == null) continue;
                count++;
                gears++;
                var combined = CharaSim.Gear.CombineProperties(gear.Props);
                foreach (var kv in combined)
                {
                    SigValue(sb, (int)kv.Key);
                    SigValue(sb, kv.Value);
                }
                sb.Append(RS);
                var v5 = CharaSim.Gear.CombineProperties(gear.PropsV5);
                foreach (var kv in v5)
                {
                    SigValue(sb, (int)kv.Key);
                    SigValue(sb, kv.Value);
                }
                sb.Append(RS);

                if (gears % 2000 == 0 && samples.Count < 30)
                {
                    samples.Add(new
                    {
                        file = relative,
                        image = imageName,
                        props = PropRows(gear.Props),
                        combined = PropRows(combined),
                        props_v5 = PropRows(gear.PropsV5),
                        combined_v5 = PropRows(v5),
                    });
                }
            }
            rows.Add(new { file = relative, count, sha256 = Sha256(sb) });
        }

        // 합성 케이스 — 모든 조합 키와 object 값 타입.
        // 번호는 원본 표의 선언 순서라 원본에 항목이 들어가면 밀린다(#222). 이름으로 적는다.
        static int P(string name) => (int)Enum.Parse(typeof(CharaSim.GearPropType), name);
        var intCases = new List<object>();
        void IntCase(string id, params (int prop, int value)[] pairs)
        {
            var input = pairs
                .Select(p => new KeyValuePair<CharaSim.GearPropType, int>((CharaSim.GearPropType)p.prop, p.value))
                .ToList();
            object output = null;
            string error = null;
            try
            {
                output = PropRows(CharaSim.Gear.CombineProperties(input));
            }
            catch (Exception e)
            {
                error = e.GetType().Name;
            }
            intCases.Add(new
            {
                id,
                kind = "int",
                input = pairs.Select(p => new object[] { p.prop, p.value }).ToList(),
                output,
                error,
            });
        }

        IntCase("only_all_stat", (P("incAllStat"), 2));
        IntCase("all_stat_mhp25", (P("incAllStat"), 2), (P("incMHP"), 50));
        IntCase("all_stat_mhp25_zero", (P("incAllStat"), 0), (P("incMHP"), 0));
        IntCase("all_stat_mhp50_mmp50", (P("incAllStat"), 2), (P("incMHP"), 100), (P("incMMP"), 100));
        IntCase("all_stat_mhp_wrong", (P("incAllStat"), 2), (P("incMHP"), 100), (P("incMMP"), 50));
        IntCase("all_stat_mmp_extra", (P("incAllStat"), 2), (P("incMHP"), 50), (P("incMMP"), 51));
        IntCase("mhp_mmp_equal", (P("incMHP"), 50), (P("incMMP"), 50));
        IntCase("mhp_mmp_diff", (P("incMHP"), 50), (P("incMMP"), 51));
        IntCase("mhpr_mmpr_equal", (P("incMHPr"), 5), (P("incMMPr"), 5));
        IntCase("mhpr_mmpr_diff", (P("incMHPr"), 5), (P("incMMPr"), 6));
        IntCase("pad_mad_equal", (P("incPAD"), 7), (P("incMAD"), 7));
        IntCase("pad_mad_diff", (P("incPAD"), 7), (P("incMAD"), 8));
        IntCase("pdd_mdd_equal", (P("incPDD"), 9), (P("incMDD"), 9));
        IntCase("pdd_mdd_diff", (P("incPDD"), 9), (P("incMDD"), 10));
        IntCase("acc_eva_equal", (P("incACC"), 4), (P("incEVA"), 4));
        IntCase("acc_eva_diff", (P("incACC"), 4), (P("incEVA"), 5));
        IntCase("pre_all_stat_mhp25", (P("incAllStat_incMHP25"), 2), (P("incAllStat"), 2), (P("incMHP"), 50));
        IntCase("pre_all_stat_mhp25_mhp", (P("incAllStat_incMHP25"), 2), (P("incMHP"), 50));
        IntCase("pre_all_stat_mhp50", (P("incAllStat_incMHP50_incMMP50"), 2), (P("incAllStat"), 2), (P("incMHP"), 100), (P("incMMP"), 100));
        IntCase("pre_mhp_mmp", (P("incMHP_incMMP"), 5), (P("incMHP"), 5), (P("incMMP"), 5));
        IntCase("pre_pad_mad", (P("incPAD_incMAD"), 7), (P("incPAD"), 7), (P("incMAD"), 7));
        IntCase("all_pre_merged", (P("incAllStat_incMHP25"), 2), (P("incAllStat_incMHP50_incMMP50"), 2), (P("incAllStat"), 2), (P("incMHP_incMMP"), 5), (P("incMHP"), 5), (P("incMMP"), 5));
        IntCase("all_pre_acc", (P("incACC_incEVA"), 4), (P("incACC"), 4), (P("incEVA"), 4));
        IntCase("unrelated", (P("incSTR"), 10), (P("incDEX"), 20), (P("cash"), 1), (P("reqLevel"), 120));
        IntCase("overflow_all_stat", (P("incAllStat"), int.MaxValue), (P("incMHP"), -25));

        var objectCases = new List<object>();
        void ObjCase(string id, params (int prop, string type, double value)[] pairs)
        {
            var input = pairs.Select(p => new KeyValuePair<CharaSim.GearPropType, object>(
                    (CharaSim.GearPropType)p.prop,
                    p.type == "int" ? (object)(int)p.value : (object)(float)p.value))
                .ToList();
            object output = null;
            string error = null;
            try
            {
                var combined = CharaSim.Gear.CombineProperties(input);
                output = combined.OrderBy(kv => (int)kv.Key).Select(kv =>
                {
                    object value = kv.Value;
                    string type = value is int ? "int" : value is float ? "float" : value.GetType().Name;
                    return new object[] { (int)kv.Key, type, Convert.ToDouble(value, CultureInfo.InvariantCulture) };
                }).ToList();
            }
            catch (Exception e)
            {
                error = e.GetType().Name;
            }
            objectCases.Add(new
            {
                id,
                kind = "object",
                input = pairs.Select(p => new object[] { p.prop, p.type, p.value }).ToList(),
                output,
                error,
            });
        }

        ObjCase("float_mhpr", (P("incMHPr"), "float", 1.5), (P("incMMPr"), "float", 1.5));
        ObjCase("float_mhpr_diff", (P("incMHPr"), "float", 1.5), (P("incMMPr"), "float", 1.6));
        ObjCase("float_all_stat_alone", (P("incAllStat"), "float", 2.0));
        ObjCase("float_all_stat_not_int", (P("incAllStat"), "float", 2.0), (P("incMHP"), "int", 50));
        ObjCase("int_all_stat_float_mhp", (P("incAllStat"), "int", 2), (P("incMHP"), "float", 50));
        ObjCase("float_mhp_mmp", (P("incMHP"), "float", 50), (P("incMMP"), "float", 50));
        ObjCase("mixed_mhp_mmp", (P("incMHP"), "int", 50), (P("incMMP"), "float", 50));
        ObjCase("float_pad_mad", (P("incPAD"), "float", 1.5), (P("incMAD"), "float", 1.5));
        ObjCase("duplicate", (P("incSTR"), "int", 1), (P("incSTR"), "int", 2));

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            gears,
            rows,
            samples,
            cases = intCases.Concat(objectCases).ToList(),
        }));
    }

    // ── gearcombinev2 ─────────────────────────────────────────────
    static void CombineV2()
    {
        // 번호는 원본 표의 선언 순서라 이름으로 적는다(#222).
        static int P(string name) => (int)Enum.Parse(typeof(CharaSim.GearPropType), name);
        var cases = new List<object>();
        void Case(string id, params (int prop, string type, double value)[] pairs)
        {
            var input = pairs.Select(p => new KeyValuePair<CharaSim.GearPropType, object>(
                    (CharaSim.GearPropType)p.prop,
                    p.type == "int" ? (object)(int)p.value : (object)(float)p.value))
                .ToList();
            object output = null;
            string error = null;
            try
            {
                output = CharaSim.Gear.CombinePropertiesV2(input).OrderBy(kv => (int)kv.Key).Select(kv =>
                {
                    object value = kv.Value;
                    if (value is List<int> list)
                        return new object[] { (int)kv.Key, "list", list };
                    string type = value is int ? "int" : value is float ? "float" : value.GetType().Name;
                    return new object[] { (int)kv.Key, type, Convert.ToDouble(value, CultureInfo.InvariantCulture) };
                }).ToList();
            }
            catch (Exception e)
            {
                error = e.GetType().Name;
            }
            cases.Add(new
            {
                id,
                input = pairs.Select(p => new object[] { p.prop, p.type, p.value }).ToList(),
                output,
                error,
            });
        }
        (int, string, double) I(string name, double v) => (P(name), "int", v);
        (int, string, double) F(string name, double v) => (P(name), "float", v);

        Case("only_all_stat", I("incAllStat", 2));
        Case("all_stat_mhp", I("incAllStat", 20), I("incMHP", 1000));
        Case("all_stat_mhp25", I("incAllStat", 2), I("incMHP", 50));
        Case("all_stat_mhp_mmp_equal", I("incAllStat", 10), I("incMHP", 500), I("incMMP", 500));
        Case("all_stat_mhp_mmp_diff", I("incAllStat", 10), I("incMHP", 500), I("incMMP", 400));
        Case("all_stat_mmp_only", I("incAllStat", 10), I("incMMP", 500));
        Case("mhp_mmp_equal", I("incMHP", 300), I("incMMP", 300));
        Case("mhp_mmp_diff", I("incMHP", 300), I("incMMP", 301));
        Case("mhpr_mmpr", I("incMHPr", 5), I("incMMPr", 5));
        Case("pad_mad", I("incPAD", 30), I("incMAD", 30));
        Case("pad_mad_diff", I("incPAD", 30), I("incMAD", 31));
        Case("pdd_mdd", I("incPDD", 100), I("incMDD", 100));
        Case("acc_eva", I("incACC", 4), I("incEVA", 4));
        Case("pre_all_stat_mhp", I("incAllStat_incMHP", 7), I("incAllStat", 2), I("incMHP", 50));
        Case("pre_all_stat_mhp_mmp", I("incAllStat_incMHP_incMMP", 7), I("incAllStat", 2), I("incMHP", 5), I("incMMP", 5));
        Case("pre_mhp_mmp", I("incMHP_incMMP", 5), I("incAllStat", 2), I("incMHP", 5), I("incMMP", 5));
        Case("pre_pad_mad", I("incPAD_incMAD", 7), I("incPAD", 7), I("incMAD", 7));
        Case("unrelated", I("incSTR", 10), I("incDEX", 20), I("cash", 1), I("reqLevel", 120));
        Case("float_all_stat_mhp", F("incAllStat", 2), I("incMHP", 50));
        Case("int_all_stat_float_mhp", I("incAllStat", 2), F("incMHP", 50));
        Case("float_all_stat_mixed_hp_mp", F("incAllStat", 2), I("incMHP", 50), F("incMMP", 50));
        Case("float_all_stat_float_hp_mp", F("incAllStat", 2), F("incMHP", 50), F("incMMP", 50));
        Case("float_pad_mad", F("incPAD", 1.5), F("incMAD", 1.5));
        Case("duplicate", I("incSTR", 1), I("incSTR", 2));

        Console.WriteLine(JsonSerializer.Serialize(new { cases }));
    }

    // ── gearclone ─────────────────────────────────────────────────
    static int OptionalCount<T>(List<T> list) => list == null ? -1 : list.Count;

    static string Snapshot(CharaSim.Gear gear)
    {
        var sb = new StringBuilder();
        SigValue(sb, gear.ItemID);
        SigValue(sb, gear.Star);
        SigValue(sb, gear.ScrollUp);
        SigValue(sb, gear.Hammer);
        SigValue(sb, gear.HasTuc ? 1 : 0);
        SigValue(sb, (int)gear.Grade);
        SigValue(sb, (int)gear.State);
        foreach (var kv in gear.Props.OrderBy(kv => (int)kv.Key))
        {
            SigValue(sb, (int)kv.Key);
            SigValue(sb, kv.Value);
        }
        sb.Append(RS);
        foreach (var kv in gear.VariableStat.OrderBy(kv => (int)kv.Key))
        {
            SigValue(sb, (int)kv.Key);
            sb.Append(kv.Value.ToString(CultureInfo.InvariantCulture)).Append(FS);
        }
        sb.Append(RS);
        foreach (var kv in gear.AbilityTimeLimited.OrderBy(kv => (int)kv.Key))
        {
            SigValue(sb, (int)kv.Key);
            SigValue(sb, kv.Value);
        }
        sb.Append(RS);
        foreach (var kv in gear.StandardProps.OrderBy(kv => (int)kv.Key))
        {
            SigValue(sb, (int)kv.Key);
            SigValue(sb, kv.Value);
        }
        sb.Append(RS);
        foreach (int job in gear.ReqSpecJobs) SigValue(sb, job);
        sb.Append(RS);
        foreach (var option in gear.Options) SigValue(sb, option == null ? 0 : 1);
        sb.Append(RS);
        foreach (var addi in gear.Additions) SigValue(sb, (int)addi.Type);
        sb.Append(RS);
        SigValue(sb, OptionalCount(gear.Levels));
        SigValue(sb, OptionalCount(gear.Seals));
        SigValue(sb, gear.Additions.Count);
        return sb.ToString();
    }

    static void CloneProbe(string dataRoot)
    {
        var deps = new GearModelReference.Deps(dataRoot);
        var cases = new List<object>();
        // 서로 다른 기능을 가진 장비를 고른다 (없으면 다음 후보).
        var wanted = new (string name, Func<CharaSim.Gear, bool> predicate)[]
        {
            ("plain", _ => true),
            ("levels", g => g.Levels != null && g.Levels.Count > 0),
            ("additions", g => g.Additions.Count > 0),
            ("options", g => g.Options.Any(o => o != null)),
            ("variable_stat", g => g.VariableStat.Count > 0),
        };
        var found = new Dictionary<string, bool>();
        foreach (var wz in GearModelReference.GearFiles(dataRoot))
        {
            var relative = Path.GetRelativePath(dataRoot, wz).Replace('\\', '/');
            foreach (var (imageName, image) in GearModelReference.EnumerateImages(wz))
            {
                var gear = GearModelReference.ParseWithoutIcons(image, deps);
                if (gear == null) continue;
                foreach (var (name, predicate) in wanted)
                {
                    if (found.ContainsKey(name) || !predicate(gear)) continue;
                    found[name] = true;
                    cases.Add(ProbeCase(relative, imageName, gear));
                    break;
                }
                if (found.Count == wanted.Length) break;
            }
            if (found.Count == wanted.Length) break;
        }

        Console.WriteLine(JsonSerializer.Serialize(new { cases }));
    }

    static object ProbeCase(string file, string image, CharaSim.Gear original)
    {
        var probes = new List<object>();
        var clone = (CharaSim.Gear)original.Clone();

        void Add(string name, string kind, object originalValue, object cloneValue) =>
            probes.Add(new { name, kind, original = originalValue, clone = cloneValue });

        bool cloneEqual = Snapshot(original) == Snapshot(clone);
        Add("snapshot_equal", "copy", cloneEqual, cloneEqual);

        // Props — 원본도 새 딕셔너리라 서로 독립.
        int baseStr = original.Props.TryGetValue(CharaSim.GearPropType.incSTR, out int incStr) ? incStr : 0;
        clone.Props[CharaSim.GearPropType.incSTR] = baseStr + 5;
        Add("clone_props_write", "copy", baseStr, clone.Props[CharaSim.GearPropType.incSTR]);
        original.Props[CharaSim.GearPropType.incSTR] = baseStr + 7;
        Add("original_props_write", "copy",
            original.Props[CharaSim.GearPropType.incSTR],
            clone.Props[CharaSim.GearPropType.incSTR]);

        // 추가 속성 리스트 — 새 리스트.
        int addiCount = original.Additions.Count;
        clone.Additions.Add(new CharaSim.Addition { Type = CharaSim.AdditionType.boss });
        Add("clone_additions_add", "copy", original.Additions.Count, clone.Additions.Count);

        // Options 배열 — 새 배열.
        clone.Options[0] = new CharaSim.Potential();
        Add("clone_options_slot", "copy",
            original.Options[0] == null ? 0 : 1,
            clone.Options[0] == null ? 0 : 1);

        // Levels/Seals 리스트 — C# 은 같은 리스트를 공유한다 (`alias`).
        if (original.Levels != null)
        {
            int before = original.Levels.Count;
            clone.Levels.Add(new CharaSim.GearLevelInfo());
            Add("clone_levels_add", "alias", original.Levels.Count, clone.Levels.Count);
            _ = before;
        }

        // 스칼라.
        int star = original.Star;
        clone.Star = star + 1;
        Add("clone_star", "copy", original.Star, clone.Star);

        // VariableStat — C# 은 같은 딕셔너리를 공유한다 (`alias`).
        int varBase = original.VariableStat.TryGetValue(CharaSim.GearPropType.incSTR, out float varValue)
            ? (int)varValue : 0;
        clone.VariableStat[CharaSim.GearPropType.incSTR] =
            (original.VariableStat.TryGetValue(CharaSim.GearPropType.incSTR, out float cur) ? cur : 0f) + 1f;
        Add("clone_variable_stat", "alias",
            original.VariableStat.TryGetValue(CharaSim.GearPropType.incSTR, out float varOrig) ? (int)varOrig : 0,
            (int)(clone.VariableStat.TryGetValue(CharaSim.GearPropType.incSTR, out float varClone) ? varClone : 0f));
        _ = varBase;

        // StandardProps — C# 은 같은 딕셔너리를 공유한다 (`alias`).
        if (original.StandardProps != null)
        {
            int stdBase = original.StandardProps.TryGetValue(CharaSim.GearPropType.incSTR, out int std) ? std : 0;
            clone.StandardProps[CharaSim.GearPropType.incSTR] = stdBase + 1;
            Add("clone_standard_props", "alias",
                original.StandardProps.TryGetValue(CharaSim.GearPropType.incSTR, out int stdOrig) ? stdOrig : 0,
                clone.StandardProps[CharaSim.GearPropType.incSTR]);
        }

        return new
        {
            file,
            image,
            additions = addiCount,
            probes,
        };
    }
}
