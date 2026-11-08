using System.Globalization;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using WzComparerR2.Common;
using WzComparerR2.WzLib;
using CharaSim = WzComparerR2.CharaSim;

// `Gear.CreateFromNode` 전 필드와 순수 helper 를 실제 C# 실행으로 덤프한다.
//
// macOS 에서는 GDI `BitmapOrigin` 픽셀을 만들 수 없으므로 아이콘 노드 값을
// 잠시 비워 `CreateFromNode` 의 BitmapOrigin 분기만 건너뛰고, UOL 해석 후
// PNG 존재/크기/origin 은 따로 덤프한다 (Rust `BitmapOriginRef` 와 같은 값).
static class GearModelReference
{
    static string Esc(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        return text.Replace("\\", "\\\\").Replace("\u001e", "\\e").Replace("\u001f", "\\f");
    }

    static void SigField(StringBuilder sb, string text) => sb.Append(Esc(text)).Append('\u001f');

    static void SigValue(StringBuilder sb, long value) =>
        sb.Append(value.ToString(CultureInfo.InvariantCulture)).Append('\u001f');

    // ── findNode 대체 ──────────────────────────────────────────────
    //
    // 원본 `GlobalFindNodeFunction` 은 임의 WZ 경로를 찾는다. 여기서는
    // `Gear.CreateFromNode` 가 실제로 찾는 세 이미지만 허용한다. `source`/
    // `_outlink` 아이콘 링크는 Rust 구현과 같이 해석하지 않는다.
    internal sealed class Deps
    {
        readonly string dataRoot;        readonly Dictionary<string, Wz_Node> images = new();
        readonly Dictionary<string, (int has, int w, int h, int ox, int oy)> installSigs = new();

        public Deps(string dataRoot)
        {
            this.dataRoot = dataRoot;
            // face/hair/head 아이콘 교체용 0380.img 를 미리 중립화하고 시그니처를
            // 캡처한다 (CreateFromNode 가 언제 호출해도 픽셀을 만들지 않도록).
            foreach (var image in new[] { "03801284", "03801283", "03801577" })
            {
                foreach (var name in new[] { "icon", "iconRaw" })
                {
                    var node = Find($"Item\\Install\\0380.img\\{image}\\info\\{name}", null);
                    installSigs[$"{image}/{name}"] = Neutralize(node);
                }
            }
        }

        public (int has, int w, int h, int ox, int oy) InstallSig(string image, string name) =>
            installSigs.TryGetValue($"{image}/{name}", out var sig) ? sig : (0, 0, 0, 0, 0);

        public Wz_Node FindNode(string fullPath, Wz_File wzf)
        {
            return Find(fullPath, wzf);
        }

        Wz_Node Find(string fullPath, Wz_File wzf)
        {
            var parts = fullPath.Replace('\\', '/').Split('/', StringSplitOptions.RemoveEmptyEntries);
            int imageIdx = Array.FindIndex(parts, p => p.EndsWith(".img"));
            if (imageIdx < 0) return null;
            string groupDir = string.Join("/", parts.Take(imageIdx));
            string imageName = parts[imageIdx];
            bool allowed =
                (groupDir == "Item" && imageName == "ItemOption.img")
                || (groupDir == "Etc" && imageName == "KarmaScissor_WZ2.img")
                || (groupDir == "Item/Install" && imageName == "0380.img");
            if (!allowed) return null;
            var image = LoadImage(groupDir, imageName);
            Wz_Node cur = image;
            for (int i = imageIdx + 1; i < parts.Length && cur != null; i++)
            {
                cur = cur.Nodes[parts[i]];
            }
            return cur;
        }

        Wz_Node LoadImage(string groupDir, string imageName)
        {
            string key = groupDir + "|" + imageName;
            if (images.TryGetValue(key, out var cached)) return cached;
            IEnumerable<string> files;
            if (groupDir == "Item")
                files = new[] { Path.Combine(dataRoot, "Item", "Item_000.wz") };
            else if (groupDir == "Item/Install")
                files = new[] { Path.Combine(dataRoot, "Item", "Install", "Install_000.wz") };
            else if (groupDir == "Etc")
                files = Directory.EnumerateFiles(Path.Combine(dataRoot, "Etc"), "Etc_*.wz")
                    .Where(p => Path.GetFileName(p) != "Etc.wz")
                    .OrderBy(p => p, StringComparer.Ordinal);
            else
                files = Array.Empty<string>();

            foreach (var file in files)
            {
                if (!File.Exists(file)) continue;
                var st = new Wz_Structure();
                st.Load(file);
                var found = FindImage(st, imageName);
                if (found != null)
                {
                    images[key] = found;
                    return found;
                }
            }
            images[key] = null;
            return null;
        }
    }

    static Wz_Node FindImage(Wz_Structure st, string name)
    {
        var stack = new Stack<Wz_Node>();
        stack.Push(st.WzNode);
        while (stack.Count > 0)
        {
            var n = stack.Pop();
            if (n.Value is Wz_Image img && img.Name == name && img.TryExtract()) return img.Node;
            foreach (Wz_Node c in n.Nodes) stack.Push(c);
        }
        return null;
    }

    // ── 아이콘 시그니처/중립화 ─────────────────────────────────────
    static (int has, int w, int h, int ox, int oy) OriginSig(Wz_Node node)
    {
        if (node == null) return (0, 0, 0, 0, 0);
        var resolved = node.ResolveUol();
        if (resolved == null) return (0, 0, 0, 0, 0);
        var inlink = resolved.Nodes["_inlink"]?.GetValueEx<string>(null);
        Wz_Node pngNode = resolved;
        if (!string.IsNullOrEmpty(inlink))
        {
            var img = resolved.GetNodeWzImage();
            pngNode = img?.Node.FindNodeByPath(true, inlink.Split('/')) ?? resolved;
        }
        else if (!string.IsNullOrEmpty(resolved.Nodes["source"]?.GetValueEx<string>(null)))
        {
            pngNode = null;
        }
        var png = pngNode?.Value as Wz_Png;
        var vec = resolved.Nodes["origin"]?.GetValue<Wz_Vector>();
        return (png != null ? 1 : 0, png?.Width ?? 0, png?.Height ?? 0, vec?.X ?? 0, vec?.Y ?? 0);
    }

    // 픽셀을 만들지 않도록 UOL 해석 결과 노드의 값을 비우고 시그니처를 돌려준다.
    static (int has, int w, int h, int ox, int oy) Neutralize(Wz_Node node)
    {
        if (node == null) return (0, 0, 0, 0, 0);
        var sig = OriginSig(node);
        var resolved = node.ResolveUol();
        if (resolved != null) resolved.Value = null;
        return sig;
    }

    sealed class IconSlots
    {
        public (int, int, int, int, int) IconSig, IconRawSig, SampleSig;
        public bool HasToolTipPreview;
        public (int, int, int, int, int) ToolTipPreviewSig;
        public bool HasIllusion;
        public (int, int, int, int, int) IllusionSig;
        public List<(bool hasIcon, (int, int, int, int, int) icon, bool hasIconRaw, (int, int, int, int, int) iconRaw)> SealedSigs = new();
    }

    static IconSlots CaptureAndNeutralize(Wz_Node imageNode)
    {
        var slots = new IconSlots();
        var info = imageNode.FindNodeByPath("info")?.ResolveUol();
        Wz_Node icon = info?.Nodes["icon"];
        Wz_Node iconRaw = info?.Nodes["iconRaw"];
        Wz_Node sample = info?.Nodes["sample"];
        Wz_Node preview = info?.Nodes["toolTipPreview"];
        slots.IconSig = Neutralize(icon);
        slots.IconRawSig = Neutralize(iconRaw);
        slots.SampleSig = Neutralize(sample);
        slots.HasToolTipPreview = preview != null && (preview.Value is Wz_Uol || preview.Value is Wz_Png);
        slots.ToolTipPreviewSig = slots.HasToolTipPreview ? Neutralize(preview) : (0, 0, 0, 0, 0);

        // 환영 반지 미리보기 (`stand1/0`)
        var illusion = imageNode.FindNodeByPath("stand1")?.FindNodeByPath("0");
        slots.HasIllusion = illusion != null;
        slots.IllusionSig = Neutralize(illusion);

        // `sealed/info/<lv>/icon|iconRaw` (실데이터 0건이지만 규칙은 보존)
        var sealedRoot = info?.Nodes["sealed"]?.Nodes["info"];
        if (sealedRoot != null)
        {
            foreach (Wz_Node lv in sealedRoot.Nodes)
            {
                var iconNode = lv.Nodes["icon"];
                var iconRawNode = lv.Nodes["iconRaw"];
                slots.SealedSigs.Add((
                    iconNode != null, Neutralize(iconNode),
                    iconRawNode != null, Neutralize(iconRawNode)));
            }
        }
        return slots;
    }

    // ── destiny/astra 테이블 ───────────────────────────────────────
    sealed class Helpers
    {
        public Dictionary<int, List<int>> Destiny = new()
        {
            [1] = new List<int>(),
            [2] = new List<int>(),
        };
        public Dictionary<int, CharaSim.AstraSubWeaponInfo> Astra = new();

        public Helpers(string dataRoot)
        {
            LoadDestiny(dataRoot);
            LoadAstra(dataRoot);
        }

        void LoadDestiny(string dataRoot)
        {
            var path = Path.Combine(dataRoot, "UI", "UI_000.wz");
            if (!File.Exists(path)) return;
            var st = new Wz_Structure();
            st.Load(path);
            var root = FindImage(st, "UIWeaponQuest.img");
            var phases = new[]
            {
                (phase: 1, name: "DestinyWeaponQuest"),
                (phase: 2, name: "DestinySecondWeaponQuest"),
            };
            foreach (var (phase, name) in phases)
            {
                var reward = root?.FindNodeByPath($"{name}\\rewardList\\3");
                if (reward == null) continue;
                foreach (Wz_Node job in reward.Nodes)
                {
                    foreach (Wz_Node n in job.Nodes)
                    {
                        Destiny[phase].Add(n.GetValueEx<int>(0));
                    }
                }
            }
            Destiny[1].AddRange(new[] { 1562011, 1572011 });
            Destiny[2].AddRange(new[] { 1562012, 1572012 });
        }

        void LoadAstra(string dataRoot)
        {
            var dir = Path.Combine(dataRoot, "Etc");
            if (!Directory.Exists(dir)) return;
            Wz_Node root = null;
            foreach (var file in Directory.EnumerateFiles(dir, "Etc_*.wz").OrderBy(p => p, StringComparer.Ordinal))
            {
                var st = new Wz_Structure();
                st.Load(file);
                root = FindImage(st, "SubWeaponTransferData.img");
                if (root != null) break;
            }
            var jobRoot = root?.Nodes["Job"];
            if (jobRoot == null) return;

            var idSet = new List<int>();
            void Insert(int jobId)
            {
                idSet.Sort();
                for (int i = 0; i < idSet.Count; i++)
                {
                    Astra[idSet[i]] = new CharaSim.AstraSubWeaponInfo(idSet[i], i, jobId);
                }
                idSet.Clear();
            }
            foreach (Wz_Node job in jobRoot.Nodes)
            {
                if (!int.TryParse(job.Text, out var jobId)) continue;
                var targets = job.FindNodeByPath("target");
                foreach (Wz_Node target in targets?.Nodes ?? new Wz_Node.WzNodeCollection(null))
                {
                    if (int.TryParse(target.Text, out var id))
                    {
                        idSet.Add(id);
                    }
                    else
                    {
                        Insert(jobId);
                        foreach (Wz_Node inner in target?.Nodes ?? new Wz_Node.WzNodeCollection(null))
                        {
                            if (int.TryParse(inner.Text, out var innerId)) idSet.Add(innerId);
                        }
                        Insert(jobId);
                    }
                }
                Insert(jobId);
            }
        }
    }

    // ── 행 덤프 ───────────────────────────────────────────────────
    static object DumpLevels(List<CharaSim.GearLevelInfo> levels)
    {
        return levels.Select(info => new
        {
            level = info.Level,
            exp = info.Exp,
            point = info.Point,
            dec_point = info.DecPoint,
            bonus_props = info.BonusProps
                .OrderBy(kv => (int)kv.Key)
                .Select(kv => new
                {
                    value = (int)kv.Key,
                    name = Enum.GetName(typeof(CharaSim.GearPropType), kv.Key),
                    min = kv.Value.Min,
                    max = kv.Value.Max,
                })
                .ToList(),
            hs = info.HS,
            prob = info.Prob,
            prob_total = info.ProbTotal,
            skills = info.Skills.OrderBy(kv => kv.Key).Select(kv => new[] { kv.Key, kv.Value }).ToList(),
            equipment_skills = info.EquipmentSkills.OrderBy(kv => kv.Key)
                .Select(kv => new[] { kv.Key, kv.Value }).ToList(),
        }).ToList();
    }

    static object OriginJson((int has, int w, int h, int ox, int oy) sig) => new
    {
        has_png = sig.has != 0,
        width = sig.w,
        height = sig.h,
        origin_x = sig.ox,
        origin_y = sig.oy,
    };

    static object PotentialJson(CharaSim.Potential potential)
    {
        if (potential == null) return null;
        return new
        {
            code = potential.code,
            option_type = potential.optionType,
            req_level = potential.reqLevel,
            weight = potential.weight,
            summary = potential.ConvertSummary(),
        };
    }

    static ((int, int, int, int, int) icon, (int, int, int, int, int) iconRaw) FinalIcons(
        CharaSim.Gear gear, IconSlots slots, Deps deps)
    {
        var icon = slots.IconSig;
        var iconRaw = slots.IconRawSig;
        if (CharaSim.Gear.IsFace(gear.type))
        {
            icon = deps.InstallSig("03801284", "icon");
            iconRaw = deps.InstallSig("03801284", "iconRaw");
        }
        else if (CharaSim.Gear.IsHair(gear.type))
        {
            icon = deps.InstallSig("03801283", "icon");
            iconRaw = deps.InstallSig("03801283", "iconRaw");
        }
        else if (gear.type == CharaSim.GearType.head)
        {
            icon = deps.InstallSig("03801577", "icon");
            iconRaw = deps.InstallSig("03801577", "iconRaw");
        }
        if (icon.Item1 == 0) icon = iconRaw;
        else if (iconRaw.Item1 == 0) iconRaw = icon;
        return (icon, iconRaw);
    }

    static object ModelRow(CharaSim.Gear gear, IconSlots slots, Deps deps, Helpers helpers)
    {
        var final = FinalIcons(gear, slots, deps);
        var finalIcon = final.icon;
        var finalIconRaw = final.iconRaw;
        bool showIllusion = slots.HasIllusion
            && gear.Props.TryGetValue(CharaSim.GearPropType.illusionGrade, out var illusionGrade)
            && illusionGrade >= 0;
        return new
        {
            id = gear.ItemID,
            type_code = (int)gear.type,
            grade = (int)gear.Grade,
            grade_name = Enum.GetName(typeof(CharaSim.GearGrade), gear.Grade),
            addition_grade = (int)gear.AdditionGrade,
            state = (int)gear.State,
            state_name = gear.State.ToString(),
            options = gear.Options.Select(PotentialJson).ToList(),
            additional_options = gear.AdditionalOptions.Select(PotentialJson).ToList(),
            alien_stone_slot = gear.AlienStoneSlot == null ? (object)null : new
            {
                grade = (int)gear.AlienStoneSlot.Grade,
                grade_name = gear.AlienStoneSlot.Grade.ToString(),
            },
            limited_label = new
            {
                tooltip_name = gear.LimitedLabel.TooltipName,
                tooltip_name_color = gear.LimitedLabel.TooltipNameColor,
                icon_label_num = gear.LimitedLabel.IconLabelNum,
                grade_tooltip = gear.LimitedLabel.GradeTooltip,
            },
            star = gear.Star,
            scroll_up = gear.ScrollUp,
            hammer = gear.Hammer,
            has_tuc = gear.HasTuc,
            platinum_hammer = gear.PlatinumHammer,
            can_potential = gear.CanPotential,
            epic_hs = gear.EpicHs,
            specific_target_desc = gear.SpecificTargetDesc,
            fix_level = gear.FixLevel,
            levels = gear.Levels == null ? (object)null : DumpLevels(gear.Levels),
            seals = gear.Seals == null ? (object)null : gear.Seals.Select((seal, i) =>
            {
                var sigs = i < slots.SealedSigs.Count
                    ? slots.SealedSigs[i]
                    : (false, (0, 0, 0, 0, 0), false, (0, 0, 0, 0, 0));
                return new
                {
                    level = seal.Level,
                    exp = seal.Exp,
                    has_icon = seal.HasIcon,
                    bonus_props = seal.BonusProps.OrderBy(kv => (int)kv.Key).Select(kv => new
                    {
                        value = (int)kv.Key,
                        name = Enum.GetName(typeof(CharaSim.GearPropType), kv.Key),
                        v = kv.Value,
                    }).ToList(),
                    icon = sigs.Item1 ? OriginJson(sigs.Item2) : null,
                    icon_raw = sigs.Item3 ? OriginJson(sigs.Item4) : null,
                };
            }).ToList(),
            additions = gear.Additions.Select(addition => new
            {
                type = addition.Type.ToString(),
                con_type = (int)addition.ConType,
                con_value = addition.ConValue,
                props = addition.Props.OrderBy(kv => kv.Key, StringComparer.Ordinal)
                    .Select(kv => new[] { kv.Key, kv.Value }).ToList(),
            }).ToList(),
            addition_hide_desc = gear.AdditionHideDesc,
            props = gear.Props.OrderBy(kv => (int)kv.Key).Select(kv => new
            {
                value = (int)kv.Key,
                name = Enum.GetName(typeof(CharaSim.GearPropType), kv.Key),
                v = kv.Value,
            }).ToList(),
            variable_stat = gear.VariableStat.OrderBy(kv => (int)kv.Key).Select(kv => new
            {
                value = (int)kv.Key,
                name = Enum.GetName(typeof(CharaSim.GearPropType), kv.Key),
                v = kv.Value.ToString(CultureInfo.InvariantCulture),
            }).ToList(),
            ability_time_limited = gear.AbilityTimeLimited.OrderBy(kv => (int)kv.Key).Select(kv => new
            {
                value = (int)kv.Key,
                name = Enum.GetName(typeof(CharaSim.GearPropType), kv.Key),
                v = kv.Value,
            }).ToList(),
            req_spec_jobs = gear.ReqSpecJobs,
            standard_props = gear.StandardProps?.OrderBy(kv => (int)kv.Key).Select(kv => new
            {
                value = (int)kv.Key,
                name = Enum.GetName(typeof(CharaSim.GearPropType), kv.Key),
                v = kv.Value,
            }).ToList(),
            diff = gear.diff,
            cash = gear.Cash,
            time_limited = gear.TimeLimited,
            epic = gear.Epic,
            is_genesis_weapon = gear.IsGenesisWeapon,
            gender = CharaSim.Gear.GetGender(gear.ItemID),
            cosmetic_gender = CharaSim.Gear.GetCosmeticGender(gear.ItemID),
            icon = OriginJson(finalIcon),
            icon_raw = OriginJson(finalIconRaw),
            sample = OriginJson(slots.SampleSig),
            tool_tip_preview = slots.HasToolTipPreview ? OriginJson(slots.ToolTipPreviewSig) : null,
            illusion_ring_preview = showIllusion ? OriginJson(slots.IllusionSig) : null,
            max_star = gear.GetMaxStar(helpers.Destiny, helpers.Astra),
            genesis_skills = gear.GetGenesisSkillList(helpers.Destiny),
        };
    }

    // ── 서명 (파일별 SHA-256) ─────────────────────────────────────
    static string Signature(CharaSim.Gear gear, IconSlots slots, Deps deps, Helpers helpers)
    {
        var sb = new StringBuilder();
        SigValue(sb, gear.ItemID);
        SigValue(sb, (int)gear.type);
        SigValue(sb, CharaSim.Gear.GetGender(gear.ItemID));
        SigValue(sb, CharaSim.Gear.GetCosmeticGender(gear.ItemID));
        SigValue(sb, (int)gear.Grade);
        SigValue(sb, (int)gear.AdditionGrade);
        SigValue(sb, (int)gear.State);
        foreach (var potential in gear.Options)
        {
            SigValue(sb, potential == null ? 0 : 1);
            if (potential != null)
            {
                SigValue(sb, potential.code);
                SigValue(sb, potential.optionType);
                SigValue(sb, potential.reqLevel);
                SigValue(sb, potential.weight);
                SigField(sb, potential.ConvertSummary() ?? "\u0001null");
            }
        }
        foreach (var potential in gear.AdditionalOptions)
        {
            SigValue(sb, potential == null ? 0 : 1);
        }
        SigValue(sb, gear.AlienStoneSlot?.Grade.GetHashCode() ?? -1);
        SigField(sb, gear.LimitedLabel.TooltipName ?? "\u0001null");
        SigValue(sb, gear.LimitedLabel.TooltipNameColor);
        SigValue(sb, gear.LimitedLabel.IconLabelNum);
        SigField(sb, gear.LimitedLabel.GradeTooltip ?? "\u0001null");
        SigValue(sb, gear.Star);
        SigValue(sb, gear.ScrollUp);
        SigValue(sb, gear.Hammer);
        SigValue(sb, gear.HasTuc ? 1 : 0);
        SigValue(sb, gear.PlatinumHammer);
        SigValue(sb, gear.CanPotential ? 1 : 0);
        SigField(sb, gear.EpicHs ?? "\u0001null");
        SigField(sb, gear.SpecificTargetDesc ?? "\u0001null");
        SigValue(sb, gear.FixLevel ? 1 : 0);
        if (gear.Levels == null)
        {
            sb.Append("null");
        }
        else
        {
            SigValue(sb, gear.Levels.Count);
            foreach (var level in gear.Levels)
            {
                SigValue(sb, level.Level);
                SigValue(sb, level.Exp);
                SigValue(sb, level.Point);
                SigValue(sb, level.DecPoint);
                foreach (var kv in level.BonusProps.OrderBy(kv => (int)kv.Key))
                {
                    SigValue(sb, (int)kv.Key);
                    SigValue(sb, kv.Value.Min);
                    SigValue(sb, kv.Value.Max);
                }
                sb.Append('\u001e');
                SigField(sb, level.HS ?? "\u0001null");
                SigValue(sb, level.Prob);
                SigValue(sb, level.ProbTotal);
                foreach (var kv in level.Skills.OrderBy(kv => kv.Key))
                {
                    SigValue(sb, kv.Key);
                    SigValue(sb, kv.Value);
                }
                sb.Append('\u001e');
                foreach (var kv in level.EquipmentSkills.OrderBy(kv => kv.Key))
                {
                    SigValue(sb, kv.Key);
                    SigValue(sb, kv.Value);
                }
                sb.Append('\u001e');
            }
        }
        sb.Append('\u001e');
        if (gear.Seals == null)
        {
            sb.Append("null");
        }
        else
        {
            SigValue(sb, gear.Seals.Count);
            foreach (var seal in gear.Seals)
            {
                SigValue(sb, seal.Level);
                SigValue(sb, seal.Exp);
                SigValue(sb, seal.HasIcon ? 1 : 0);
                foreach (var kv in seal.BonusProps.OrderBy(kv => (int)kv.Key))
                {
                    SigValue(sb, (int)kv.Key);
                    SigValue(sb, kv.Value);
                }
                sb.Append('\u001e');
            }
        }
        sb.Append('\u001e');
        SigValue(sb, gear.Additions.Count);
        foreach (var addition in gear.Additions)
        {
            SigField(sb, addition.Type.ToString());
            SigValue(sb, (int)addition.ConType);
            SigValue(sb, addition.ConValue.Count);
            foreach (var value in addition.ConValue) SigValue(sb, value);
            sb.Append('\u001e');
            foreach (var kv in addition.Props.OrderBy(kv => kv.Key, StringComparer.Ordinal))
            {
                SigField(sb, kv.Key);
                SigField(sb, kv.Value ?? "\u0001null");
            }
            sb.Append('\u001e');
        }
        SigValue(sb, gear.AdditionHideDesc ? 1 : 0);
        foreach (var kv in gear.Props.OrderBy(kv => (int)kv.Key))
        {
            SigValue(sb, (int)kv.Key);
            SigValue(sb, kv.Value);
        }
        sb.Append('\u001e');
        foreach (var kv in gear.VariableStat.OrderBy(kv => (int)kv.Key))
        {
            SigValue(sb, (int)kv.Key);
            SigField(sb, kv.Value.ToString(CultureInfo.InvariantCulture));
        }
        sb.Append('\u001e');
        foreach (var kv in gear.AbilityTimeLimited.OrderBy(kv => (int)kv.Key))
        {
            SigValue(sb, (int)kv.Key);
            SigValue(sb, kv.Value);
        }
        sb.Append('\u001e');
        foreach (var job in gear.ReqSpecJobs) SigValue(sb, job);
        sb.Append('\u001e');
        if (gear.StandardProps == null)
        {
            sb.Append("null");
        }
        else
        {
            foreach (var kv in gear.StandardProps.OrderBy(kv => (int)kv.Key))
            {
                SigValue(sb, (int)kv.Key);
                SigValue(sb, kv.Value);
            }
        }
        sb.Append('\u001e');
        SigValue(sb, gear.diff);
        SigValue(sb, gear.Cash ? 1 : 0);
        SigValue(sb, gear.TimeLimited ? 1 : 0);
        SigValue(sb, gear.Epic ? 1 : 0);
        SigValue(sb, gear.IsGenesisWeapon ? 1 : 0);
        SigValue(sb, gear.GetMaxStar(helpers.Destiny, helpers.Astra));
        foreach (var skill in gear.GetGenesisSkillList(helpers.Destiny)) SigValue(sb, skill);
        sb.Append('\u001e');
        var final = FinalIcons(gear, slots, deps);
        var finalIcon = final.icon;
        var finalIconRaw = final.iconRaw;
        foreach (var sig in new[]
                 {
                     finalIcon, finalIconRaw, slots.SampleSig,
                     slots.HasToolTipPreview ? slots.ToolTipPreviewSig : (0, 0, 0, 0, 0),
                     slots.HasIllusion
                         && gear.Props.TryGetValue(CharaSim.GearPropType.illusionGrade, out var ig)
                         && ig >= 0
                         ? slots.IllusionSig : (0, 0, 0, 0, 0),
                 })
        {
            SigValue(sb, sig.Item1);
            SigValue(sb, sig.Item2);
            SigValue(sb, sig.Item3);
            SigValue(sb, sig.Item4);
            SigValue(sb, sig.Item5);
        }
        return sb.ToString();
    }

    // ── 이미지/파일 순회 ──────────────────────────────────────────
    internal static IEnumerable<string> GearFiles(string dataRoot)
    {
        var root = Path.Combine(dataRoot, "Character");
        return Directory.EnumerateDirectories(root)
            .Where(d => Path.GetFileName(d) != "_Canvas")
            .SelectMany(d => Directory.EnumerateFiles(d, "*.wz"))
            .Where(p => System.Text.RegularExpressions.Regex.IsMatch(
                Path.GetFileName(p), @"_\d{3}\.wz$"))
            .OrderBy(p => p, StringComparer.Ordinal);
    }

    /// 다른 하네스 모드에서도 같은 이미지/장비 로딩을 쓰도록 노출한다.
    internal static IEnumerable<(string file, Wz_Node image)> EnumerateImages(string wzPath) =>
        Images(wzPath);

    /// 아이콘 픽셀을 만들지 않고 `Gear.CreateFromNode` 를 실행한다.
    internal static CharaSim.Gear ParseWithoutIcons(Wz_Node image, Deps deps)
    {
        CaptureAndNeutralize(image);
        return CharaSim.Gear.CreateFromNode(image, deps.FindNode, null);
    }

    internal static IEnumerable<(string file, Wz_Node image)> Images(string wzPath)
    {        var st = new Wz_Structure();
        st.Load(wzPath);
        var root = st.wz_files[0].Node;
        foreach (Wz_Node node in root.Nodes)
        {
            if (node.Value is not Wz_Image img) continue;
            if (!img.TryExtract()) continue;
            yield return (img.Name, img.Node);
        }
    }

    // 한 이미지를 파싱해 행/서명을 낸다.
    static (CharaSim.Gear gear, IconSlots slots, object row, string signature) Parse(
        Wz_Node image, Deps deps, Helpers helpers)
    {
        var slots = CaptureAndNeutralize(image);
        var gear = CharaSim.Gear.CreateFromNode(image, deps.FindNode, null);
        if (gear == null) return (null, slots, null, null);
        var row = ModelRow(gear, slots, deps, helpers);
        var signature = Signature(gear, slots, deps, helpers);
        return (gear, slots, row, signature);
    }

    static void Single(string dataRoot, string file, string image)
    {
        var deps = new Deps(dataRoot);
        var helpers = new Helpers(dataRoot);
        var path = Path.IsPathRooted(file) ? file : Path.Combine(dataRoot, file);
        var node = Images(path).FirstOrDefault(x => x.file == image || x.file + ".img" == image);
        if (node.image == null)
        {
            Console.WriteLine("{\"error\":\"image not found\"}");
            return;
        }
        var parsed = Parse(node.image, deps, helpers);
        var rows = parsed.row == null ? new List<object>() : new List<object> { parsed.row };
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            file = Path.GetRelativePath(dataRoot, path).Replace('\\', '/'),
            image = node.file,
            count = rows.Count,
            rows,
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    // 전체 스캔: 파일별 수/해시 + 카테고리별 1개 + 기능 커버리지 샘플.
    static void Scan(string dataRoot)
    {
        var deps = new Deps(dataRoot);
        var helpers = new Helpers(dataRoot);
        var rows = new List<object>();
        var imageRows = new List<object>();
        var featureRows = new List<object>();
        var seenCategory = new HashSet<string>();
        var featureCount = new Dictionary<string, int>();
        int total = 0;

        void Feature(string name, string file, string image, object row)
        {
            int count = featureCount.TryGetValue(name, out var n) ? n : 0;
            if (count >= 2) return;
            featureCount[name] = count + 1;
            featureRows.Add(new { feature = name, file, image, row });
        }

        foreach (var wz in GearFiles(dataRoot))
        {
            var relative = Path.GetRelativePath(dataRoot, wz).Replace('\\', '/');
            var sb = new StringBuilder();
            int count = 0;
            int withLevels = 0, withSeals = 0, withAdditions = 0, withOptions = 0,
                withVariableStat = 0, withAbilityTimeLimited = 0, withOnlyUpgrade = 0,
                withEpic = 0, withGatherTool = 0, withReqSpecJobs = 0, withLimitedLabel = 0,
                withSpecificTarget = 0, withTooltipPreview = 0, withIllusion = 0,
                withFixLevel = 0, withGrade = 0, withCash = 0, withTimeLimited = 0,
                withGenesis = 0, errors = 0;
            foreach (var (imageName, image) in Images(wz))
            {
                (CharaSim.Gear gear, IconSlots slots, object row, string signature) parsed;
                try
                {
                    parsed = Parse(image, deps, helpers);
                }
                catch
                {
                    errors++;
                    continue;
                }
                if (parsed.gear == null) continue;
                var gear = parsed.gear;
                sb.Append(parsed.signature).Append('\u001e');
                count++;
                total++;

                var category = Path.GetFileName(Path.GetDirectoryName(wz));
                if (seenCategory.Add(category))
                {
                    imageRows.Add(new { category, file = relative, image = imageName, count = 1, rows = new[] { parsed.row } });
                }

                if (gear.Levels != null) { withLevels++; Feature("levels", relative, imageName, parsed.row); }
                if (gear.Seals != null) { withSeals++; Feature("seals", relative, imageName, parsed.row); }
                if (gear.Additions.Count > 0)
                {
                    withAdditions++;
                    Feature(gear.AdditionHideDesc ? "addition_hide_desc" : "additions", relative, imageName, parsed.row);
                }
                if (gear.Options.Any(o => o != null))
                {
                    withOptions++;
                    Feature(gear.Options.All(o => o != null) ? "three_options" : "option", relative, imageName, parsed.row);
                }
                if (gear.VariableStat.Count > 0) { withVariableStat++; Feature("variable_stat", relative, imageName, parsed.row); }
                if (gear.AbilityTimeLimited.Count > 0) { withAbilityTimeLimited++; Feature("ability_time_limited", relative, imageName, parsed.row); }
                if (gear.Props.ContainsKey(CharaSim.GearPropType.onlyUpgrade)) { withOnlyUpgrade++; Feature("only_upgrade", relative, imageName, parsed.row); }
                if (gear.EpicHs != null) { withEpic++; Feature("epic", relative, imageName, parsed.row); }
                if (gear.Props.Any(kv => (int)kv.Key >= 2000 && (int)kv.Key <= 2003))
                {
                    withGatherTool++;
                    Feature("gather_tool", relative, imageName, parsed.row);
                }
                if (gear.ReqSpecJobs.Count > 0) { withReqSpecJobs++; Feature("req_spec_jobs", relative, imageName, parsed.row); }
                if (gear.LimitedLabel.TooltipName != "LIMITED 라벨" || gear.LimitedLabel.GradeTooltip != null
                    || gear.LimitedLabel.IconLabelNum != 15 || gear.LimitedLabel.TooltipNameColor != unchecked((int)0xFFF8C481))
                {
                    withLimitedLabel++;
                    Feature("limited_label", relative, imageName, parsed.row);
                }
                if (gear.SpecificTargetDesc != null) { withSpecificTarget++; Feature("specific_target", relative, imageName, parsed.row); }
                if (parsed.slots.HasToolTipPreview) { withTooltipPreview++; Feature("tool_tip_preview", relative, imageName, parsed.row); }
                if (parsed.slots.HasIllusion
                    && gear.Props.TryGetValue(CharaSim.GearPropType.illusionGrade, out var ig)
                    && ig >= 0)
                {
                    withIllusion++;
                    Feature("illusion_ring", relative, imageName, parsed.row);
                }
                if (gear.FixLevel) { withFixLevel++; Feature("fix_level", relative, imageName, parsed.row); }
                if (gear.Grade != CharaSim.GearGrade.C)
                {
                    withGrade++;
                    Feature("grade_" + gear.Grade, relative, imageName, parsed.row);
                }
                if (gear.Cash) { withCash++; Feature("cash", relative, imageName, parsed.row); }
                if (gear.TimeLimited) { withTimeLimited++; Feature("time_limited", relative, imageName, parsed.row); }
                if (gear.IsGenesisWeapon) { withGenesis++; Feature("genesis", relative, imageName, parsed.row); }
            }
            using var sha = SHA256.Create();
            var hash = sha.ComputeHash(Encoding.UTF8.GetBytes(sb.ToString()));
            rows.Add(new
            {
                file = relative,
                count,
                errors,
                sha256 = Convert.ToHexString(hash).ToLowerInvariant(),
                with_levels = withLevels,
                with_seals = withSeals,
                with_additions = withAdditions,
                with_options = withOptions,
                with_variable_stat = withVariableStat,
                with_ability_time_limited = withAbilityTimeLimited,
                with_only_upgrade = withOnlyUpgrade,
                with_epic = withEpic,
                with_gather_tool = withGatherTool,
                with_req_spec_jobs = withReqSpecJobs,
                with_limited_label = withLimitedLabel,
                with_specific_target = withSpecificTarget,
                with_tooltip_preview = withTooltipPreview,
                with_illusion = withIllusion,
                with_fix_level = withFixLevel,
                with_grade = withGrade,
                with_cash = withCash,
                with_time_limited = withTimeLimited,
                with_genesis = withGenesis,
            });
        }

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            count = rows.Count,
            total,
            rows,
            images = imageRows,
            features = featureRows,
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    // `Gear.GetGearType`/`GetGender`/`GetCosmeticGender` 전 범위 해시.
    static void HelpersHash(int max)
    {
        var sb = new StringBuilder();
        for (int code = 0; code < max; code++)
        {
            sb.Append(code).Append(':')
                .Append((int)CharaSim.Gear.GetGearType(code)).Append(':')
                .Append(CharaSim.Gear.GetGender(code)).Append(':')
                .Append(CharaSim.Gear.GetCosmeticGender(code)).Append('\n');
        }
        using var sha = SHA256.Create();
        var hash = sha.ComputeHash(Encoding.UTF8.GetBytes(sb.ToString()));
        var samples = new[] { 0, 20000, 1050000, 1302000, 1562011, 1572012, 1720000, 1722600, 1729900, 1790000, 1098000, 1190200 }
            .Select(code => new
            {
                code,
                gear_type = (int)CharaSim.Gear.GetGearType(code),
                gender = CharaSim.Gear.GetGender(code),
                cosmetic_gender = CharaSim.Gear.GetCosmeticGender(code),
            })
            .ToList();
        var starField = typeof(CharaSim.Gear).GetField(
            "starData", BindingFlags.NonPublic | BindingFlags.Static);
        var starData = (int[][])starField?.GetValue(null)
            ?? Array.Empty<int[]>();
        var astraField = typeof(CharaSim.Gear).GetField(
            "AstraSubweaponTable", BindingFlags.NonPublic | BindingFlags.Static);
        var astraTable = (Dictionary<int, CharaSim.GearType>)astraField?.GetValue(null);
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            max,
            sha256 = Convert.ToHexString(hash).ToLowerInvariant(),
            samples,
            grades = Enum.GetValues(typeof(CharaSim.GearGrade)).Cast<CharaSim.GearGrade>()
                .Select(g => new { name = g.ToString(), value = (int)g }).ToList(),
            states = Enum.GetValues(typeof(CharaSim.GearState)).Cast<CharaSim.GearState>()
                .Select(g => new { name = g.ToString(), value = (int)g }).ToList(),
            alien_grades = Enum.GetValues(typeof(CharaSim.AlienStoneGrade)).Cast<CharaSim.AlienStoneGrade>()
                .Select(g => new { name = g.ToString(), value = (int)g }).ToList(),
            star_data = starData,
            astra_table = astraTable.OrderBy(kv => (int)kv.Key)
                .Select(kv => new[] { (int)kv.Key, (int)kv.Value }).ToList(),
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    public static void Run(string[] args)
    {
        if (args[0] == "gearfx") Scan(args[1]);
        else if (args[0] == "gearmodels") Single(args[1], args[2], args[3]);
        else if (args[0] == "gearhelpers") HelpersHash(int.Parse(args[1]));
    }
}
