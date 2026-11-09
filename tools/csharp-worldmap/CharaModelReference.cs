using System.Globalization;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using WzComparerR2.Common;
using WzComparerR2.WzLib;
using CharaSim = WzComparerR2.CharaSim;

// CharaSim `Mob`/`Npc`/`Skill`/`Recipe` 의 `CreateFromNode` 전 필드를 실제
// C# 으로 실행해 덤프한다. macOS 에서는 GDI `Bitmap` 을 만들 수 없으므로
// 프레임/아이콘 노드 값을 잠시 비워 `BitmapOrigin.CreateFromNode` 의 픽셀
// 디코드만 건너뛰고, UOL/`_outlink` 해석 후 PNG 존재/크기/origin 은 따로
// 덤프한다 (Rust `BitmapOriginRef` 와 같은 값).
//
// 모드:
//   mobmodels   <Data>                 전체 Mob 스캔 (파일별 수/SHA-256 + 샘플)
//   mobmodels   <Data> <file> <image>   한 이미지 전 필드
//   npcmodels   ...                    Npc 동일
//   skillmodels ...                    Skill 동일
//   recipemodels <fixture.json>        합성 Recipe fixture (실데이터 0건)
static class CharaModelReference
{
    // ── 직렬화 helpers ────────────────────────────────────────────
    internal static string Esc(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        return text.Replace("\\", "\\\\").Replace("\u001e", "\\e").Replace("\u001f", "\\f");
    }

    internal static void SigField(StringBuilder sb, string text) => sb.Append(Esc(text)).Append('\u001f');

    internal static void SigValue(StringBuilder sb, long value) =>
        sb.Append(value.ToString(CultureInfo.InvariantCulture)).Append('\u001f');

    internal static object OriginJson((int has, int w, int h, int ox, int oy) sig) => new
    {
        has_png = sig.has != 0,
        width = sig.w,
        height = sig.h,
        origin_x = sig.ox,
        origin_y = sig.oy,
    };

    internal static void SigOrigin(StringBuilder sb, (int has, int w, int h, int ox, int oy) sig)
    {
        SigValue(sb, sig.has);
        SigValue(sb, sig.w);
        SigValue(sb, sig.h);
        SigValue(sb, sig.ox);
        SigValue(sb, sig.oy);
    }

    internal static string Sha256Hex(string text)
    {
        using var sha = SHA256.Create();
        return Convert.ToHexString(sha.ComputeHash(Encoding.UTF8.GetBytes(text))).ToLowerInvariant();
    }

    // ── WZ 경로 탐색 (`GlobalFindNodeFunction` 대체) ──────────────
    //
    // 이 클라이언트의 NPC 프레임은 `_outlink` 로 `Npc/_Canvas/<id>.img/...` 를
    // 가리킨다. 그룹 디렉터리별 이미지 이름 → Wz_Image 인덱스를 한 번만 만든다.
    internal sealed class DataRootFinder
    {
        readonly string root;
        readonly Dictionary<string, Dictionary<string, Wz_Image>> indexes = new();

        public DataRootFinder(string root) { this.root = root; }

        public Wz_Node FindNode(string fullPath, Wz_File wzf = null)
        {
            if (string.IsNullOrEmpty(fullPath)) return null;
            var parts = fullPath.Replace('\\', '/').Split('/', StringSplitOptions.RemoveEmptyEntries);
            int imageIndex = Array.FindIndex(parts, p => p.EndsWith(".img"));
            if (imageIndex < 0) return null;
            string group = string.Join("/", parts.Take(imageIndex));
            string imageName = parts[imageIndex];
            var image = GetImage(group, imageName);
            if (image == null) return null;
            if (!image.TryExtract()) return null;
            Wz_Node cur = image.Node;
            for (int i = imageIndex + 1; i < parts.Length && cur != null; i++)
                cur = cur.Nodes[parts[i]];
            return cur;
        }

        Wz_Image GetImage(string group, string imageName)
        {
            if (!indexes.TryGetValue(group, out var index))
            {
                index = new Dictionary<string, Wz_Image>();
                string dir = group.Length == 0 ? root : Path.Combine(root, group);
                if (Directory.Exists(dir))
                {
                    foreach (var file in Directory.EnumerateFiles(dir, "*.wz", SearchOption.AllDirectories)
                                 .OrderBy(p => p, StringComparer.Ordinal))
                    {
                        Wz_Structure st;
                        try { st = new Wz_Structure(); st.Load(file); }
                        catch { continue; }
                        foreach (Wz_Node node in st.WzNode.Nodes)
                        {
                            if (node.Value is Wz_Image img && img.Name != null)
                                index.TryAdd(img.Name, img);
                        }
                    }
                }
                indexes[group] = index;
            }
            index.TryGetValue(imageName, out var found);
            return found;
        }

        // `_outlink`/`source` 는 이미지 노드 자체를 캐시하지 않고 매번 찾는다.
        // (12k NPC 를 캐시하면 메모리가 커진다.)
        public Wz_Node Find(string fullPath, Wz_File wzf = null) => FindNode(fullPath, wzf);
    }

    // ── BitmapOrigin 해석 ─────────────────────────────────────────
    static (Wz_Node resolved, Wz_Node link) ResolveOriginNode(Wz_Node node, DataRootFinder finder)
    {
        if (node == null) return (null, null);
        var resolved = node.HandleFullUol(finder.Find, null);
        if (resolved == null) return (null, null);
        var source = resolved.Nodes["source"].GetValueEx<string>(null);
        Wz_Node linkNode = resolved;
        var inlink = resolved.Nodes["_inlink"].GetValueEx<string>(null);
        var outlink = resolved.Nodes["_outlink"].GetValueEx<string>(null);
        if (!string.IsNullOrEmpty(source))
        {
            linkNode = finder.Find(source);
        }
        else if (!string.IsNullOrEmpty(inlink))
        {
            var img = resolved.GetNodeWzImage();
            linkNode = img?.Node.FindNodeByPath(true, inlink.Split('/')) ?? resolved;
        }
        else if (!string.IsNullOrEmpty(outlink))
        {
            linkNode = finder.Find(outlink);
        }
        return (resolved, linkNode);
    }

    static (int has, int w, int h, int ox, int oy) OriginSig(Wz_Node node, DataRootFinder finder)
    {
        var (resolved, linkNode) = ResolveOriginNode(node, finder);
        if (resolved == null) return (0, 0, 0, 0, 0);
        var png = linkNode?.Value as Wz_Png;
        var vec = resolved.Nodes["origin"]?.GetValue<Wz_Vector>();
        return (png != null ? 1 : 0, png?.Width ?? 0, png?.Height ?? 0, vec?.X ?? 0, vec?.Y ?? 0);
    }

    // 픽셀을 만들지 않도록 UOL 해석 결과 노드의 값을 비운다.
    static (int has, int w, int h, int ox, int oy) Neutralize(Wz_Node node, DataRootFinder finder)
    {
        if (node == null) return (0, 0, 0, 0, 0);
        var sig = OriginSig(node, finder);
        var (resolved, linkNode) = ResolveOriginNode(node, finder);
        if (resolved != null) resolved.Value = null;
        // `_outlink`/`_inlink`/`source` 대상 노드도 실제 Canvas 라서 그대로 두면
        // `BitmapOrigin.CreateFromNode` 가 GDI 디코드를 시도한다.
        if (linkNode != null && !ReferenceEquals(linkNode, resolved)) linkNode.Value = null;
        return sig;
    }

    static bool HasPng((int has, int w, int h, int ox, int oy) sig) => sig.has != 0;
    static bool IsOneByOne((int has, int w, int h, int ox, int oy) sig) =>
        sig.has != 0 && sig.w == 1 && sig.h == 1;

    // ── Mob ───────────────────────────────────────────────────────
    static object MobRow(CharaSim.Mob mob, (int, int, int, int, int) def)
    {
        var attr = mob.ElemAttr;
        object Element(string name, CharaSim.ElemResistance value) => new
        {
            name,
            value = (int)value,
            resist_name = Enum.GetName(typeof(CharaSim.ElemResistance), value),
        };
        return new
        {
            id = mob.ID,
            level = mob.Level,
            default_hp = mob.DefaultHP,
            default_mp = mob.DefaultMP,
            final_max_hp = mob.FinalMaxHP,
            final_max_mp = mob.FinalMaxMP,
            max_hp = mob.MaxHP,
            max_mp = mob.MaxMP,
            hp_recovery = mob.HPRecovery,
            mp_recovery = mob.MPRecovery,
            speed = mob.Speed,
            fly_speed = mob.FlySpeed,
            pa_damage = mob.PADamage,
            ma_damage = mob.MADamage,
            pd_damage = mob.PDDamage,
            md_damage = mob.MDDamage,
            pd_rate = mob.PDRate,
            md_rate = mob.MDRate,
            acc = mob.Acc,
            eva = mob.Eva,
            pushed = mob.Pushed,
            exp = mob.Exp,
            boss = mob.Boss,
            undead = mob.Undead,
            category = mob.Category,
            first_attack = mob.FirstAttack,
            body_attack = mob.BodyAttack,
            remove_after = mob.RemoveAfter,
            damaged_by_mob = mob.DamagedByMob,
            invincible = mob.Invincible,
            not_attack = mob.NotAttack,
            fixed_damage = mob.FixedDamage,
            elem_attr = new
            {
                @string = attr.StringValue,
                i = (int)attr.I,
                l = (int)attr.L,
                f = (int)attr.F,
                s = (int)attr.S,
                h = (int)attr.H,
                d = (int)attr.D,
                p = (int)attr.P,
                names = new[]
                {
                    Element("얼음", attr.I), Element("번개", attr.L), Element("불", attr.F),
                    Element("독", attr.S), Element("성", attr.H), Element("암흑", attr.D),
                    Element("물리", attr.P),
                },
            },
            link = mob.Link,
            skeleton = mob.Skeleton,
            json_load = mob.JsonLoad,
            revive = mob.Revive,
            is_avatar_look = mob.IsAvatarLook,
            @default = OriginJson(def),
        };
    }

    static string MobSignature(CharaSim.Mob mob, (int has, int w, int h, int ox, int oy) def)
    {
        var sb = new StringBuilder();
        SigValue(sb, mob.ID);
        SigValue(sb, mob.Level);
        SigField(sb, ToSig(mob.DefaultHP));
        SigField(sb, ToSig(mob.DefaultMP));
        SigField(sb, ToSig(mob.FinalMaxHP));
        SigField(sb, ToSig(mob.FinalMaxMP));
        SigValue(sb, mob.MaxHP);
        SigValue(sb, mob.MaxMP);
        SigValue(sb, mob.HPRecovery);
        SigValue(sb, mob.MPRecovery);
        SigValue(sb, mob.Speed ?? -1);
        SigValue(sb, mob.FlySpeed ?? -1);
        SigValue(sb, mob.PADamage);
        SigValue(sb, mob.MADamage);
        SigValue(sb, mob.PDDamage);
        SigValue(sb, mob.MDDamage);
        SigValue(sb, mob.PDRate);
        SigValue(sb, mob.MDRate);
        SigValue(sb, mob.Acc);
        SigValue(sb, mob.Eva);
        SigValue(sb, mob.Pushed);
        SigValue(sb, mob.Exp);
        SigValue(sb, mob.Boss ? 1 : 0);
        SigValue(sb, mob.Undead ? 1 : 0);
        SigValue(sb, mob.Category);
        SigValue(sb, mob.FirstAttack ? 1 : 0);
        SigValue(sb, mob.BodyAttack ? 1 : 0);
        SigValue(sb, mob.RemoveAfter);
        SigValue(sb, mob.DamagedByMob ? 1 : 0);
        SigValue(sb, mob.Invincible ? 1 : 0);
        SigValue(sb, mob.NotAttack ? 1 : 0);
        SigValue(sb, mob.FixedDamage);
        SigField(sb, ToSig(mob.ElemAttr.StringValue));
        SigValue(sb, (int)mob.ElemAttr.I);
        SigValue(sb, (int)mob.ElemAttr.L);
        SigValue(sb, (int)mob.ElemAttr.F);
        SigValue(sb, (int)mob.ElemAttr.S);
        SigValue(sb, (int)mob.ElemAttr.H);
        SigValue(sb, (int)mob.ElemAttr.D);
        SigValue(sb, (int)mob.ElemAttr.P);
        SigValue(sb, mob.Link ?? -1);
        SigValue(sb, mob.Skeleton ? 1 : 0);
        SigValue(sb, mob.JsonLoad ? 1 : 0);
        SigValue(sb, mob.Revive.Count);
        foreach (var id in mob.Revive) SigValue(sb, id);
        SigValue(sb, mob.AvatarLook != null ? 1 : 0);
        SigOrigin(sb, def);
        return sb.ToString();
    }

    internal static string ToSig(string text) => text ?? "\u0001null";

    // ── Npc ───────────────────────────────────────────────────────
    internal sealed class NpcCaptured
    {
        public (int, int, int, int, int) Default;
        public bool HasBase;
        public (int, int, int, int, int) Base;
        public int BaseOriginX, BaseOriginY;
        public bool HasContent;
        public List<(int has, int w, int h, int ox, int oy, int dx, int dy, bool combined)> Bitmaps = new();
    }

    internal static NpcCaptured CaptureNpc(Wz_Node image, DataRootFinder finder)
    {
        var captured = new NpcCaptured();
        var info = image.FindNodeByPath("info")?.ResolveUol();
        captured.Default = OriginSig(info?.Nodes["default"], finder);
        var illustration = info?.Nodes["illustration2"];
        if (illustration != null)
        {
            foreach (Wz_Node img in illustration.Nodes)
            {
                if (img.Text == "base")
                {
                    var sig = OriginSig(img, finder);
                    if (HasPng(sig) && !IsOneByOne(sig))
                    {
                        captured.HasContent = true;
                        captured.HasBase = true;
                        captured.Base = sig;
                        captured.BaseOriginX = sig.ox;
                        captured.BaseOriginY = sig.oy;
                    }
                }
                else if (img.Text == "face")
                {
                    foreach (Wz_Node face in img.Nodes)
                    {
                        var sig = OriginSig(face, finder);
                        if (!HasPng(sig) || IsOneByOne(sig)) continue;
                        captured.HasContent = true;
                        if (captured.BaseOriginX != 0 || captured.BaseOriginY != 0)
                        {
                            captured.Bitmaps.Add((
                                sig.has, sig.w, sig.h, sig.ox, sig.oy,
                                captured.BaseOriginX - sig.ox,
                                captured.BaseOriginY - sig.oy,
                                true));
                        }
                        else
                        {
                            captured.Bitmaps.Add((sig.has, sig.w, sig.h, sig.ox, sig.oy, 0, 0, false));
                        }
                    }
                }
            }
        }
        if (illustration != null && captured.Bitmaps.Count == 0)
        {
            var fallback = captured.HasBase ? captured.Base : (0, 0, 0, 0, 0);
            captured.Bitmaps.Add((fallback.Item1, fallback.Item2, fallback.Item3,
                fallback.Item4, fallback.Item5, 0, 0, false));
        }

        // 기본 그림 fallback. 원본은 `Default.Bitmap == null` 이면
        // `info/link` 대상 이미지(없으면 자기 이미지)의 `stand/0`→`move/0`→`fly/0`.
        if (!HasPng(captured.Default))
        {
            var linkNode = info?.Nodes["link"];
            var actionRoot = image;
            if (linkNode != null)
            {
                int link = linkNode.GetValueEx<int>(0);
                actionRoot = finder.Find($"Npc/{link:d7}.img") ?? image;
            }
            captured.Default = (0, 0, 0, 0, 0);
            foreach (var action in new[] { "stand", "move", "fly" })
            {
                var node = actionRoot.FindNodeByPath(action + "\\0");
                if (node == null) continue;
                var sig = OriginSig(node, finder);
                captured.Default = sig;
                if (HasPng(sig)) break;
            }
        }
        return captured;
    }

    internal static void NeutralizeNpc(Wz_Node image, DataRootFinder finder,
        List<(Wz_Node node, object value)> restores)
    {
        var info = image.FindNodeByPath("info")?.ResolveUol();
        NeutralizeRestore(info?.Nodes["default"], finder, restores);
        var illustration = info?.Nodes["illustration2"];
        if (illustration != null)
        {
            foreach (Wz_Node img in illustration.Nodes)
            {
                if (img.Text == "base") NeutralizeRestore(img, finder, restores);
                else if (img.Text == "face")
                    foreach (Wz_Node face in img.Nodes) NeutralizeRestore(face, finder, restores);
            }
        }
        var actionRoot = image;
        var linkNode = info?.Nodes["link"];
        if (linkNode != null)
        {
            int link = linkNode.GetValueEx<int>(0);
            actionRoot = finder.Find($"Npc/{link:d7}.img") ?? image;
        }
        foreach (var action in new[] { "stand", "move", "fly" })
            NeutralizeRestore(actionRoot.FindNodeByPath(action + "\\0"), finder, restores);
    }

    static void NeutralizeRestore(Wz_Node node, DataRootFinder finder,
        List<(Wz_Node node, object value)> restores)
    {
        if (node == null) return;
        var (resolved, linkNode) = ResolveOriginNode(node, finder);
        if (resolved != null)
        {
            restores.Add((resolved, resolved.Value));
            resolved.Value = null;
        }
        if (linkNode != null && !ReferenceEquals(linkNode, resolved))
        {
            restores.Add((linkNode, linkNode.Value));
            linkNode.Value = null;
        }
    }

    internal static object NpcRow(CharaSim.Npc npc, NpcCaptured captured)
    {
        var bitmaps = captured.Bitmaps.Select(item => new
        {
            frame = OriginJson((item.has, item.w, item.h, item.ox, item.oy)),
            draw_x = item.dx,
            draw_y = item.dy,
            combined = item.combined,
        }).ToList();
        return new
        {
            id = npc.ID,
            shop = npc.Shop,
            link = npc.Link,
            is_component_npc = npc.IsComponentNPC,
            @default = OriginJson(captured.Default),
            illustration2_base = captured.HasBase ? OriginJson(captured.Base) : null,
            illustration2_base_origin = new[] { captured.BaseOriginX, captured.BaseOriginY },
            illustration2_bitmaps = bitmaps,
            illustration_index = npc.IllustIndex,
        };
    }

    internal static string NpcSignature(CharaSim.Npc npc, NpcCaptured captured)
    {
        var sb = new StringBuilder();
        SigValue(sb, npc.ID);
        SigValue(sb, npc.Shop ? 1 : 0);
        SigValue(sb, npc.Link ?? -1);
        SigValue(sb, npc.IsComponentNPC ? 1 : 0);
        SigOrigin(sb, captured.Default);
        SigValue(sb, captured.HasBase ? 1 : 0);
        SigOrigin(sb, captured.HasBase ? captured.Base : (0, 0, 0, 0, 0));
        SigValue(sb, captured.BaseOriginX);
        SigValue(sb, captured.BaseOriginY);
        SigValue(sb, captured.Bitmaps.Count);
        foreach (var item in captured.Bitmaps)
        {
            SigOrigin(sb, (item.has, item.w, item.h, item.ox, item.oy));
            SigValue(sb, item.dx);
            SigValue(sb, item.dy);
            SigValue(sb, item.combined ? 1 : 0);
        }
        SigValue(sb, npc.IllustIndex);
        return sb.ToString();
    }

    // ── Skill ─────────────────────────────────────────────────────
    sealed class SkillIcons
    {
        public Wz_Node Icon, IconMouseOver, IconDisabled;
        public (int, int, int, int, int) IconSig, MouseSig, DisabledSig;
    }

    static SkillIcons NeutralizeSkillIcons(Wz_Node skillNode, DataRootFinder finder)
    {
        var icons = new SkillIcons
        {
            Icon = skillNode.Nodes["icon"],
            IconMouseOver = skillNode.Nodes["iconMouseOver"],
            IconDisabled = skillNode.Nodes["iconDisabled"],
        };
        icons.IconSig = OriginSig(icons.Icon, finder);
        icons.MouseSig = OriginSig(icons.IconMouseOver, finder);
        icons.DisabledSig = OriginSig(icons.IconDisabled, finder);
        Neutralize(icons.Icon, finder);
        Neutralize(icons.IconMouseOver, finder);
        Neutralize(icons.IconDisabled, finder);
        return icons;
    }

    static Dictionary<string, string> RawCommon(CharaSim.Skill skill) =>
        (Dictionary<string, string>)typeof(CharaSim.Skill)
            .GetField("common", BindingFlags.NonPublic | BindingFlags.Instance)
            .GetValue(skill);

    static List<Dictionary<string, string>> RawLevelCommon(CharaSim.Skill skill) =>
        (List<Dictionary<string, string>>)typeof(CharaSim.Skill)
            .GetField("levelCommon", BindingFlags.NonPublic | BindingFlags.Instance)
            .GetValue(skill);

    static object SkillRow(CharaSim.Skill skill, SkillIcons icons)
    {
        var rawCommon = RawCommon(skill);
        var levelCommon = RawLevelCommon(skill);
        List<object> Map(Dictionary<string, string> values) =>
            values.OrderBy(kv => kv.Key, StringComparer.Ordinal)
                .Select(kv => (object)new[] { kv.Key, kv.Value }).ToList();
        List<object> Vectors(Dictionary<string, Wz_Vector> values) =>
            values.OrderBy(kv => kv.Key, StringComparer.Ordinal)
                .Select(kv => (object)new object[] { kv.Key, kv.Value.X, kv.Value.Y }).ToList();
        var reqSkill = skill.ReqSkill.OrderBy(kv => kv.Key)
            .Select(kv => (object)new[] { kv.Key, kv.Value }).ToList();
        var perJob = skill.PerJobAttackInfo.OrderBy(kv => kv.Key)
            .Select(kv => (object)new object[] { kv.Key, Map(kv.Value) }).ToList();
        return new
        {
            id = skill.SkillID,
            level = skill.Level,
            comparison_level = skill.ComparisonLevel,
            per_job_index = skill.PerJobIndex,
            hyper = (int)skill.Hyper,
            hyper_name = Enum.GetName(typeof(CharaSim.HyperSkillType), skill.Hyper),
            hyper_stat = skill.HyperStat,
            invisible = skill.Invisible,
            combat_orders = skill.CombatOrders,
            not_removed = skill.NotRemoved,
            v_skill = skill.VSkill,
            v_skill_value = skill.VSkillValue,
            origin = skill.Origin,
            ascent = skill.Ascent,
            time_limited = skill.TimeLimited,
            relation_skill = skill.RelationSkill == null
                ? null
                : new[] { skill.RelationSkill.Item1, skill.RelationSkill.Item2 },
            is_pet_auto_buff = skill.IsPetAutoBuff,
            is_sequence_on = skill.IsSequenceOn,
            disable_next_level_info = skill.DisableNextLevelInfo,
            master_level = skill.MasterLevel,
            req_level = skill.ReqLevel,
            req_amount = skill.ReqAmount,
            add_attack_tooltip_desc_skill = skill.AddAttackToolTipDescSkill,
            assist_skill_link = skill.AssistSkillLink,
            vehicle_id = skill.VehicleID,
            block_in_boss_fieldset = skill.BlockInBossFieldset,
            pre_bb_skill = skill.PreBBSkill,
            max_level = skill.MaxLevel,
            common = Map(rawCommon),
            pvp_common = Map(skill.PVPcommon),
            level_common = levelCommon.Select(Map).ToList(),
            per_job_attack_info = perJob,
            extra_prop_names = skill.ExtraPropNames,
            req_skill = reqSkill,
            action = skill.Action,
            lt = Vectors(skill.Lt),
            rb = Vectors(skill.Rb),
            icon = OriginJson(icons.IconSig),
            icon_mouse_over = OriginJson(icons.MouseSig),
            icon_disabled = OriginJson(icons.DisabledSig),
        };
    }

    static string SkillSignature(CharaSim.Skill skill, SkillIcons icons)
    {
        var rawCommon = RawCommon(skill);
        var levelCommon = RawLevelCommon(skill);
        var sb = new StringBuilder();
        SigValue(sb, skill.SkillID);
        SigValue(sb, skill.Level);
        SigValue(sb, skill.ComparisonLevel);
        SigValue(sb, skill.PerJobIndex);
        SigValue(sb, (int)skill.Hyper);
        SigValue(sb, skill.HyperStat ? 1 : 0);
        SigValue(sb, skill.Invisible ? 1 : 0);
        SigValue(sb, skill.CombatOrders ? 1 : 0);
        SigValue(sb, skill.NotRemoved ? 1 : 0);
        SigValue(sb, skill.VSkill ? 1 : 0);
        SigValue(sb, skill.VSkillValue);
        SigValue(sb, skill.Origin ? 1 : 0);
        SigValue(sb, skill.Ascent ? 1 : 0);
        SigValue(sb, skill.TimeLimited ? 1 : 0);
        SigValue(sb, skill.RelationSkill == null ? -1 : 1);
        if (skill.RelationSkill != null)
        {
            SigValue(sb, skill.RelationSkill.Item1);
            SigValue(sb, skill.RelationSkill.Item2);
        }
        SigValue(sb, skill.IsPetAutoBuff ? 1 : 0);
        SigValue(sb, skill.IsSequenceOn ? 1 : 0);
        SigValue(sb, skill.DisableNextLevelInfo ? 1 : 0);
        SigValue(sb, skill.MasterLevel);
        SigValue(sb, skill.ReqLevel);
        SigValue(sb, skill.ReqAmount);
        SigValue(sb, skill.AddAttackToolTipDescSkill);
        SigValue(sb, skill.AssistSkillLink);
        SigValue(sb, skill.VehicleID);
        SigValue(sb, skill.BlockInBossFieldset ? 1 : 0);
        SigValue(sb, skill.PreBBSkill ? 1 : 0);
        SigValue(sb, skill.MaxLevel);
        foreach (var kv in rawCommon.OrderBy(kv => kv.Key, StringComparer.Ordinal))
        {
            SigField(sb, kv.Key);
            SigField(sb, kv.Value);
        }
        sb.Append('\u001e');
        foreach (var kv in skill.PVPcommon.OrderBy(kv => kv.Key, StringComparer.Ordinal))
        {
            SigField(sb, kv.Key);
            SigField(sb, kv.Value);
        }
        sb.Append('\u001e');
        SigValue(sb, levelCommon.Count);
        foreach (var level in levelCommon)
        {
            foreach (var kv in level.OrderBy(kv => kv.Key, StringComparer.Ordinal))
            {
                SigField(sb, kv.Key);
                SigField(sb, kv.Value);
            }
            sb.Append('\u001e');
        }
        foreach (var job in skill.PerJobAttackInfo.OrderBy(kv => kv.Key))
        {
            SigValue(sb, job.Key);
            foreach (var kv in job.Value.OrderBy(kv => kv.Key, StringComparer.Ordinal))
            {
                SigField(sb, kv.Key);
                SigField(sb, kv.Value);
            }
            sb.Append('\u001e');
        }
        foreach (var kv in skill.Lt.OrderBy(kv => kv.Key, StringComparer.Ordinal))
        {
            SigField(sb, kv.Key);
            SigValue(sb, kv.Value.X);
            SigValue(sb, kv.Value.Y);
        }
        sb.Append('\u001e');
        foreach (var kv in skill.Rb.OrderBy(kv => kv.Key, StringComparer.Ordinal))
        {
            SigField(sb, kv.Key);
            SigValue(sb, kv.Value.X);
            SigValue(sb, kv.Value.Y);
        }
        sb.Append('\u001e');
        foreach (var kv in skill.ReqSkill.OrderBy(kv => kv.Key))
        {
            SigValue(sb, kv.Key);
            SigValue(sb, kv.Value);
        }
        sb.Append('\u001e');
        foreach (var action in skill.Action) SigField(sb, ToSig(action));
        sb.Append('\u001e');
        SigOrigin(sb, icons.IconSig);
        SigOrigin(sb, icons.MouseSig);
        SigOrigin(sb, icons.DisabledSig);
        return sb.ToString();
    }

    // ── Recipe ────────────────────────────────────────────────────
    static object RecipeRow(CharaSim.Recipe recipe)
    {
        return new
        {
            id = recipe.RecipeID,
            main_target_item_id = recipe.MainTargetItemID,
            target_items = recipe.TargetItems.Select(item => new
            {
                item = item.ItemID,
                count = item.Count,
                prob_weight = item.ProbWeight,
            }).ToList(),
            recipe_items = recipe.RecipeItems.Select(item => new
            {
                item = item.ItemID,
                count = item.Count,
            }).ToList(),
            props = recipe.Props.OrderBy(kv => (int)kv.Key).Select(kv => new
            {
                value = (int)kv.Key,
                name = Enum.GetName(typeof(CharaSim.RecipePropType), kv.Key),
                v = kv.Value,
            }).ToList(),
        };
    }

    static string RecipeSignature(CharaSim.Recipe recipe)
    {
        var sb = new StringBuilder();
        SigValue(sb, recipe.RecipeID);
        SigValue(sb, recipe.MainTargetItemID);
        SigValue(sb, recipe.TargetItems.Count);
        foreach (var item in recipe.TargetItems)
        {
            SigValue(sb, item.ItemID);
            SigValue(sb, item.Count);
            SigValue(sb, item.ProbWeight);
        }
        SigValue(sb, recipe.RecipeItems.Count);
        foreach (var item in recipe.RecipeItems)
        {
            SigValue(sb, item.ItemID);
            SigValue(sb, item.Count);
        }
        foreach (var kv in recipe.Props.OrderBy(kv => (int)kv.Key))
        {
            SigValue(sb, (int)kv.Key);
            SigValue(sb, kv.Value);
        }
        return sb.ToString();
    }

    // ── 파일/이미지 순회 ─────────────────────────────────────────
    static IEnumerable<string> CanvasFiles(string dir)
    {
        if (!Directory.Exists(dir)) yield break;
        foreach (var file in Directory.EnumerateFiles(dir, "*.wz")
                     .Where(p => Regex.IsMatch(Path.GetFileName(p), @"_\d{3}\.wz$"))
                     .OrderBy(p => p, StringComparer.Ordinal))
            yield return file;
    }

    // `Mob/**/*_NNN.wz` / `Skill/**/*_NNN.wz` — BossPattern/MobSkill/Dragon 포함.
    internal static IEnumerable<string> AllSplitFiles(string dir)
    {
        if (!Directory.Exists(dir)) yield break;
        foreach (var file in Directory.EnumerateFiles(dir, "*.wz", SearchOption.AllDirectories)
                     .Where(p => Regex.IsMatch(Path.GetFileName(p), @"_\d{3}\.wz$"))
                     .OrderBy(p => p, StringComparer.Ordinal))
            yield return file;
    }

    internal static IEnumerable<(string name, Wz_Node image)> Images(string wzPath)
    {
        var st = new Wz_Structure();
        st.Load(wzPath);
        var root = st.wz_files[0].Node;
        foreach (Wz_Node node in root.Nodes)
        {
            if (node.Value is not Wz_Image img) continue;
            if (!img.TryExtract()) continue;
            yield return (img.Name, img.Node);
        }
    }

    static (int, int, int, int, int) MobDefault(Wz_Node image, DataRootFinder finder)
    {
        foreach (var action in new[] { "stand\\0", "move\\0", "fly\\0", "info\\thumbnail", "info\\default\\0" })
        {
            var node = image.FindNodeByPath(action);
            var sig = node == null ? (0, 0, 0, 0, 0) : OriginSig(node, finder);
            if (HasPng(sig) && !IsOneByOne(sig)) return sig;
        }
        return (0, 0, 0, 0, 0);
    }

    static void NeutralizeMob(Wz_Node image, DataRootFinder finder)
    {
        foreach (var action in new[] { "stand\\0", "move\\0", "fly\\0", "info\\thumbnail", "info\\default\\0" })
            Neutralize(image.FindNodeByPath(action), finder);
    }

    // ── 단일 이미지 전 필드 ──────────────────────────────────────
    static void SingleMob(string dataRoot, string file, string imageName) =>
        Single<object>(dataRoot, file, imageName, "Mob", (image, finder) =>
        {
            var def = MobDefault(image, finder);
            NeutralizeMob(image, finder);
            var mob = CharaSim.Mob.CreateFromNode(image, finder.Find, null);
            return mob == null ? null : new
            {
                row = MobRow(mob, def),
                signature = MobSignature(mob, def),
            };
        });

    static void SingleNpc(string dataRoot, string file, string imageName) =>
        Single<object>(dataRoot, file, imageName, "Npc", (image, finder) =>
        {
            var captured = CaptureNpc(image, finder);
            var restores = new List<(Wz_Node node, object value)>();
            NeutralizeNpc(image, finder, restores);
            CharaSim.Npc npc;
            try { npc = CharaSim.Npc.CreateFromNode(image, finder.Find, null, null); }
            finally
            {
                for (int i = restores.Count - 1; i >= 0; i--)
                    restores[i].node.Value = restores[i].value;
            }
            return npc == null ? null : new
            {
                row = NpcRow(npc, captured),
                signature = NpcSignature(npc, captured),
            };
        });

    static void SingleSkill(string dataRoot, string file, string imageName) =>
        Single<object>(dataRoot, file, imageName, "Skill", (image, finder) =>
        {
            // 이름이 `.img` 여도 이미지 자체는 `skill/<id>` 들을 담는다.
            var skillRoot = image.FindNodeByPath("skill") ?? image;
            var rows = new List<object>();
            var sb = new StringBuilder();
            foreach (Wz_Node node in skillRoot.Nodes)
            {
                var icons = NeutralizeSkillIcons(node, finder);
                CharaSim.Skill skill;
                try { skill = CharaSim.Skill.CreateFromNode(node, finder.Find, null); }
                catch { continue; }
                if (skill == null) continue;
                rows.Add(SkillRow(skill, icons));
                sb.Append(SkillSignature(skill, icons)).Append('\u001e');
            }
            return new { rows, signature = sb.ToString() };
        });

    static void Single<T>(string dataRoot, string file, string imageName, string group,
        Func<Wz_Node, DataRootFinder, object> parse)
    {
        var finder = new DataRootFinder(dataRoot);
        var path = Path.IsPathRooted(file) ? file : Path.Combine(dataRoot, file);
        var node = Images(path).FirstOrDefault(x => x.name == imageName || x.name + ".img" == imageName);
        if (node.image == null)
        {
            Console.WriteLine("{\"error\":\"image not found\"}");
            return;
        }
        var parsed = parse(node.image, finder);
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            file = Path.GetRelativePath(dataRoot, path).Replace('\\', '/'),
            image = node.name,
            count = 1,
            rows = new[] { parsed },
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    // ── 전체 스캔 ─────────────────────────────────────────────────
    static void ScanMob(string dataRoot)
    {
        var finder = new DataRootFinder(dataRoot);
        var rows = new List<object>();
        var imagesOut = new List<object>();
        var features = new List<object>();
        var featureCount = new Dictionary<string, int>();
        bool sampledImage = false;
        int total = 0;

        void Feature(string name, string file, string image, object row)
        {
            featureCount.TryGetValue(name, out var n);
            if (n >= 2) return;
            featureCount[name] = n + 1;
            features.Add(new { feature = name, file, image, row });
        }

        foreach (var wz in AllSplitFiles(Path.Combine(dataRoot, "Mob")))
        {
            var relative = Path.GetRelativePath(dataRoot, wz).Replace('\\', '/');
            var sb = new StringBuilder();
            int count = 0, errors = 0, withLevel = 0, withElem = 0, withRevive = 0,
                withLink = 0, withAvatar = 0, withSpeed = 0, withFlySpeed = 0,
                withBoss = 0, withUndead = 0, withDefault = 0,
                imagesTotal = 0, rejectedName = 0;
            var rejectedSamples = new List<string>();
            var errorSamples = new List<string>();
            foreach (var (imageName, image) in Images(wz))
            {
                imagesTotal++;
                object row;
                string signature;
                (int, int, int, int, int) def;
                CharaSim.Mob mob;
                try
                {
                    def = MobDefault(image, finder);
                    NeutralizeMob(image, finder);
                    mob = CharaSim.Mob.CreateFromNode(image, finder.Find, null);
                    if (mob == null)
                    {
                        rejectedName++;
                        if (rejectedSamples.Count < 5) rejectedSamples.Add(imageName);
                        continue;
                    }
                    row = MobRow(mob, def);
                    signature = MobSignature(mob, def);
                }
                catch (Exception ex)
                {
                    errors++;
                    if (errorSamples.Count < 5)
                        errorSamples.Add(imageName + ": " + ex.GetType().Name + " " + ex.Message);
                    continue;
                }
                sb.Append(signature).Append('\u001e');
                count++;
                total++;
                if (!sampledImage && count == 1)
                {
                    imagesOut.Add(new { category = "Mob", file = relative, image = imageName, count = 1, rows = new[] { row } });
                    sampledImage = true;
                }
                if (mob.Level != 0) { withLevel++; Feature("level", relative, imageName, row); }
                if (mob.ElemAttr.StringValue != null) { withElem++; Feature("elem_attr", relative, imageName, row); }
                if (mob.Revive.Count > 0) { withRevive++; Feature("revive", relative, imageName, row); }
                if (mob.Link != null) { withLink++; Feature("link", relative, imageName, row); }
                if (mob.IsAvatarLook) { withAvatar++; Feature("avatar_look", relative, imageName, row); }
                if (mob.Speed != null) { withSpeed++; Feature("speed", relative, imageName, row); }
                if (mob.FlySpeed != null) { withFlySpeed++; Feature("fly_speed", relative, imageName, row); }
                if (mob.Boss) { withBoss++; Feature("boss", relative, imageName, row); }
                if (mob.Undead) { withUndead++; Feature("undead", relative, imageName, row); }
                if (HasPng(def)) { withDefault++; Feature("default_png", relative, imageName, row); }
            }
            rows.Add(new
            {
                file = relative,
                count,
                errors,
                sha256 = Sha256Hex(sb.ToString()),
                with_level = withLevel,
                with_elem_attr = withElem,
                with_revive = withRevive,
                with_link = withLink,
                with_avatar_look = withAvatar,
                with_speed = withSpeed,
                with_fly_speed = withFlySpeed,
                with_boss = withBoss,
                with_undead = withUndead,
                with_default = withDefault,
                images_total = imagesTotal,
                rejected_name = rejectedName,
                rejected_samples = rejectedSamples,
                error_samples = errorSamples,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            count = rows.Count, total, rows, images = imagesOut, features,
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    static void NpcAll(string dataRoot)
    {
        var finder = new DataRootFinder(dataRoot);
        var rows = new List<object>();
        var files = Directory.EnumerateFiles(Path.Combine(dataRoot, "Npc"), "Npc_*.wz")
            .Where(p => Regex.IsMatch(Path.GetFileName(p), @"_\d{3}\.wz$"))
            .OrderBy(p => p, StringComparer.Ordinal);
        foreach (var wz in files)
        {
            foreach (var (imageName, image) in Images(wz))
            {
                var captured = CaptureNpc(image, finder);
                var restores = new List<(Wz_Node node, object value)>();
                NeutralizeNpc(image, finder, restores);
                CharaSim.Npc npc;
                try { npc = CharaSim.Npc.CreateFromNode(image, finder.Find, null, null); }
                finally
                {
                    for (int i = restores.Count - 1; i >= 0; i--)
                        restores[i].node.Value = restores[i].value;
                }
                if (npc == null) continue;
                rows.Add(new { image = imageName, signature = NpcSignature(npc, captured) });
            }
        }
        Console.WriteLine(JsonSerializer.Serialize(new { rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }

    static void ScanNpc(string dataRoot)
    {
        var finder = new DataRootFinder(dataRoot);
        var rows = new List<object>();
        var imagesOut = new List<object>();
        var features = new List<object>();
        var featureCount = new Dictionary<string, int>();
        bool sampledImage = false;
        int total = 0;

        void Feature(string name, string file, string image, object row)
        {
            featureCount.TryGetValue(name, out var n);
            if (n >= 2) return;
            featureCount[name] = n + 1;
            features.Add(new { feature = name, file, image, row });
        }

        var files = Directory.Exists(Path.Combine(dataRoot, "Npc"))
            ? Directory.EnumerateFiles(Path.Combine(dataRoot, "Npc"), "Npc_*.wz")
                .Where(p => Regex.IsMatch(Path.GetFileName(p), @"_\d{3}\.wz$"))
                .OrderBy(p => p, StringComparer.Ordinal)
            : Enumerable.Empty<string>();

        foreach (var wz in files)
        {
            var relative = Path.GetRelativePath(dataRoot, wz).Replace('\\', '/');
            var sb = new StringBuilder();
            int count = 0, errors = 0, withShop = 0, withLink = 0, withComponent = 0,
                withDefault = 0, withIllust = 0, withCombined = 0, withMulti = 0,
                imagesTotal = 0, rejectedName = 0;
            var rejectedSamples = new List<string>();
            var errorSamples = new List<string>();
            foreach (var (imageName, image) in Images(wz))
            {
                imagesTotal++;
                object row;
                string signature;
                NpcCaptured captured;
                CharaSim.Npc npc;
                try
                {
                    captured = CaptureNpc(image, finder);
                    var restores = new List<(Wz_Node node, object value)>();
                    NeutralizeNpc(image, finder, restores);
                    try { npc = CharaSim.Npc.CreateFromNode(image, finder.Find, null, null); }
                    finally
                    {
                        for (int i = restores.Count - 1; i >= 0; i--)
                            restores[i].node.Value = restores[i].value;
                    }
                    if (npc == null)
                    {
                        rejectedName++;
                        if (rejectedSamples.Count < 5) rejectedSamples.Add(imageName);
                        continue;
                    }
                    row = NpcRow(npc, captured);
                    signature = NpcSignature(npc, captured);
                }
                catch (Exception ex)
                {
                    errors++;
                    if (errorSamples.Count < 5)
                        errorSamples.Add(imageName + ": " + ex.GetType().Name + " " + ex.Message);
                    continue;
                }
                sb.Append(signature).Append('\u001e');
                count++;
                total++;
                if (!sampledImage && count == 1)
                {
                    imagesOut.Add(new { category = "Npc", file = relative, image = imageName, count = 1, rows = new[] { row } });
                    sampledImage = true;
                }
                if (npc.Shop) { withShop++; Feature("shop", relative, imageName, row); }
                if (npc.Link != null) { withLink++; Feature("link", relative, imageName, row); }
                if (npc.IsComponentNPC) { withComponent++; Feature("component", relative, imageName, row); }
                if (HasPng(captured.Default)) { withDefault++; Feature("default_png", relative, imageName, row); }
                if (captured.HasContent) { withIllust++; Feature("illustration2", relative, imageName, row); }
                if (captured.Bitmaps.Any(item => item.combined)) { withCombined++; Feature("illustration2_combined", relative, imageName, row); }
                if (captured.Bitmaps.Count > 1) { withMulti++; Feature("illustration2_multi", relative, imageName, row); }
            }
            rows.Add(new
            {
                file = relative,
                count,
                errors,
                sha256 = Sha256Hex(sb.ToString()),
                with_shop = withShop,
                with_link = withLink,
                with_component = withComponent,
                with_default = withDefault,
                with_illustration2 = withIllust,
                with_combined = withCombined,
                with_multi = withMulti,
                images_total = imagesTotal,
                rejected_name = rejectedName,
                rejected_samples = rejectedSamples,
                error_samples = errorSamples,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            count = rows.Count, total, rows, images = imagesOut, features,
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    static void ScanSkill(string dataRoot)
    {
        var finder = new DataRootFinder(dataRoot);
        var rows = new List<object>();
        var imagesOut = new List<object>();
        var features = new List<object>();
        var featureCount = new Dictionary<string, int>();
        bool sampledImage = false;
        int total = 0;

        void Feature(string name, string file, string image, object row)
        {
            featureCount.TryGetValue(name, out var n);
            if (n >= 2) return;
            featureCount[name] = n + 1;
            features.Add(new { feature = name, file, image, row });
        }

        foreach (var wz in AllSplitFiles(Path.Combine(dataRoot, "Skill")))
        {
            var relative = Path.GetRelativePath(dataRoot, wz).Replace('\\', '/');
            var sb = new StringBuilder();
            int count = 0, errors = 0, withCommon = 0, withPvp = 0, withLevel = 0,
                withAttackInfo = 0, withLt = 0, withRb = 0, withReq = 0, withAction = 0,
                withRelation = 0, withHyper = 0, withVSkill = 0, withMaster = 0,
                withIcon = 0, withPreBb = 0, imagesTotal = 0, withoutSkillRoot = 0;
            var errorSamples = new List<string>();
            foreach (var (imageName, image) in Images(wz))
            {
                imagesTotal++;
                var skillRoot = image.FindNodeByPath("skill");
                if (skillRoot == null) { withoutSkillRoot++; continue; }
                var imageRows = new List<object>();
                foreach (Wz_Node skillNode in skillRoot.Nodes)
                {
                    object row;
                    string signature;
                    SkillIcons icons;
                    CharaSim.Skill skill;
                    try
                    {
                        icons = NeutralizeSkillIcons(skillNode, finder);
                        skill = CharaSim.Skill.CreateFromNode(skillNode, finder.Find, null);
                        if (skill == null) continue;
                        row = SkillRow(skill, icons);
                        signature = SkillSignature(skill, icons);
                    }
                    catch (Exception ex)
                    {
                        errors++;
                        if (errorSamples.Count < 5)
                            errorSamples.Add(imageName + "/" + skillNode.Text + ": " + ex.GetType().Name + " " + ex.Message);
                        continue;
                    }
                    sb.Append(signature).Append('\u001e');
                    count++;
                    total++;
                    imageRows.Add(row);
                    if (RawCommon(skill).Count > 0) { withCommon++; Feature("common", relative, imageName, row); }
                    if (skill.PVPcommon.Count > 0) { withPvp++; Feature("pvp_common", relative, imageName, row); }
                    if (RawLevelCommon(skill).Count > 0) { withLevel++; Feature("level", relative, imageName, row); }
                    if (skill.PerJobAttackInfo.Count > 0) { withAttackInfo++; Feature("attack_info", relative, imageName, row); }
                    if (skill.Lt.Count > 0) { withLt++; Feature("lt", relative, imageName, row); }
                    if (skill.Rb.Count > 0) { withRb++; Feature("rb", relative, imageName, row); }
                    if (skill.ReqSkill.Count > 0) { withReq++; Feature("req_skill", relative, imageName, row); }
                    if (skill.Action.Count > 0) { withAction++; Feature("action", relative, imageName, row); }
                    if (skill.RelationSkill != null) { withRelation++; Feature("relation_skill", relative, imageName, row); }
                    if ((int)skill.Hyper != 0) { withHyper++; Feature("hyper", relative, imageName, row); }
                    if (skill.VSkill) { withVSkill++; Feature("v_skill", relative, imageName, row); }
                    if (skill.MasterLevel != 0) { withMaster++; Feature("master_level", relative, imageName, row); }
                    if (HasPng(icons.IconSig)) { withIcon++; Feature("icon", relative, imageName, row); }
                    if (skill.PreBBSkill) { withPreBb++; Feature("pre_bb", relative, imageName, row); }
                }
                if (!sampledImage && imageRows.Count > 0)
                {
                    imagesOut.Add(new
                    {
                        category = "Skill", file = relative, image = imageName,
                        count = imageRows.Count, rows = imageRows,
                    });
                    sampledImage = true;
                }
            }
            rows.Add(new
            {
                file = relative,
                count,
                errors,
                sha256 = Sha256Hex(sb.ToString()),
                with_common = withCommon,
                with_pvp_common = withPvp,
                with_level = withLevel,
                with_attack_info = withAttackInfo,
                with_lt = withLt,
                with_rb = withRb,
                with_req_skill = withReq,
                with_action = withAction,
                with_relation_skill = withRelation,
                with_hyper = withHyper,
                with_v_skill = withVSkill,
                with_master_level = withMaster,
                with_icon = withIcon,
                with_pre_bb = withPreBb,
                images_total = imagesTotal,
                without_skill_root = withoutSkillRoot,
                error_samples = errorSamples,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            count = rows.Count, total, rows, images = imagesOut, features,
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    static void ScanRecipe(string dataRoot)
    {
        // `Recipe.img` 는 이 클라이언트에 0건이다. 존재하면 스캔하고, 없으면
        // 0건 근거만 JSON 으로 낸다.
        var files = Directory.Exists(dataRoot)
            ? Directory.EnumerateFiles(dataRoot, "*.wz", SearchOption.AllDirectories)
                .Where(p => Path.GetFileName(p).StartsWith("Recipe_", StringComparison.OrdinalIgnoreCase))
                .OrderBy(p => p, StringComparer.Ordinal).ToList()
            : new List<string>();
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            count = 0,
            total = 0,
            rows = new List<object>(),
            images = new List<object>(),
            features = new List<object>(),
            recipe_files = files.Count,
            note = "이 클라이언트에는 Skill/Recipe_*.img 가 0건이다. 합성 fixture 로 검증한다.",
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    // ── 합성 Recipe fixture ──────────────────────────────────────
    static Wz_Node BuildNode(JsonElement element)
    {
        var node = new Wz_Node(element.GetProperty("name").GetString());
        if (element.TryGetProperty("value", out var value))
        {
            if (value.TryGetProperty("Str", out var s)) node.Value = s.GetString();
            else if (value.TryGetProperty("Int", out var i)) node.Value = i.GetInt32();
            else if (value.TryGetProperty("Long", out var l)) node.Value = l.GetInt64();
            else if (value.TryGetProperty("Bool", out var b)) node.Value = b.GetBoolean();
            else if (value.TryGetProperty("Vector", out var vec))
                node.Value = new Wz_Vector(vec[0].GetInt32(), vec[1].GetInt32());
            else if (value.TryGetProperty("Png", out var pngSpec))
            {
                int w = pngSpec[0].GetInt32(), h = pngSpec[1].GetInt32();
                node.Value = new Wz_Png(w, h, 0, (Wz_TextureFormat)1, 0, 0, 0, 0, null);
            }
        }
        if (element.TryGetProperty("children", out var children))
            foreach (var child in children.EnumerateArray())
                node.Nodes.Add(BuildNode(child));
        return node;
    }

    static void RecipeFixture(string path)
    {
        var doc = JsonDocument.Parse(File.ReadAllText(path));
        var rows = new List<object>();
        var sb = new StringBuilder();
        foreach (var element in doc.RootElement.GetProperty("nodes").EnumerateArray())
        {
            var node = BuildNode(element);
            var recipe = CharaSim.Recipe.CreateFromNode(node);
            if (recipe == null) continue;
            rows.Add(new { node = node.Text, row = RecipeRow(recipe) });
            sb.Append(RecipeSignature(recipe)).Append('\u001e');
        }
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            count = rows.Count,
            sha256 = Sha256Hex(sb.ToString()),
            rows,
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    static void MobFixture(string path)
    {
        var finder = new DataRootFinder(Path.GetDirectoryName(path));
        var doc = JsonDocument.Parse(File.ReadAllText(path));
        var rows = new List<object>();
        var sb = new StringBuilder();
        foreach (var element in doc.RootElement.GetProperty("nodes").EnumerateArray())
        {
            var node = BuildNode(element);
            var mob = CharaSim.Mob.CreateFromNode(node, finder.Find, null);
            if (mob == null) continue;
            var def = MobDefault(node, finder);
            rows.Add(new { node = node.Text, row = MobRow(mob, def), signature = MobSignature(mob, def) });
            sb.Append(MobSignature(mob, def)).Append('\u001e');
        }
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            count = rows.Count, sha256 = Sha256Hex(sb.ToString()), rows,
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    static void SkillFixture(string path)
    {
        var finder = new DataRootFinder(Path.GetDirectoryName(path));
        var doc = JsonDocument.Parse(File.ReadAllText(path));
        var rows = new List<object>();
        var sb = new StringBuilder();
        foreach (var element in doc.RootElement.GetProperty("nodes").EnumerateArray())
        {
            var node = BuildNode(element);
            var icons = NeutralizeSkillIcons(node, finder);
            var skill = CharaSim.Skill.CreateFromNode(node, finder.Find, null);
            if (skill == null) continue;
            rows.Add(new
            {
                node = node.Text, row = SkillRow(skill, icons), signature = SkillSignature(skill, icons),
            });
            sb.Append(SkillSignature(skill, icons)).Append('\u001e');
        }
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            count = rows.Count, sha256 = Sha256Hex(sb.ToString()), rows,
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    public static void Run(string[] args)
    {
        if (args[0] == "mobfixture") MobFixture(args[1]);
        else if (args[0] == "skillfixture") SkillFixture(args[1]);
        if (args[0] == "mobmodels" && args.Length >= 4) SingleMob(args[1], args[2], args[3]);
        else if (args[0] == "mobmodels") ScanMob(args[1]);
        else if (args[0] == "npcmodels" && args.Length >= 4) SingleNpc(args[1], args[2], args[3]);
        else if (args[0] == "npcmodels") ScanNpc(args[1]);
        else if (args[0] == "npcall") NpcAll(args[1]);
        else if (args[0] == "skillmodels" && args.Length >= 4) SingleSkill(args[1], args[2], args[3]);
        else if (args[0] == "skillmodels") ScanSkill(args[1]);
        else if (args[0] == "recipemodels" && args.Length >= 2 && args[1].EndsWith(".json"))
            RecipeFixture(args[1]);
        else if (args[0] == "recipemodels") ScanRecipe(args[1]);
    }
}
