using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using WzComparerR2.WzLib;
using CharaSim = WzComparerR2.CharaSim;
using Common = WzComparerR2.Common;

// CharaSim 툴팁 렌더러의 **문자열/정수 배치** 구간 참조 구현.
//
// 원본 `FamiliarTooltipRender`/`MobTooltipRenderer`/`RecipeTooltipRender` 는
// `System.Drawing.Bitmap`/`Graphics` 를 요구해서 macOS 에서 직접 호출할 수
// 없다. 그래서 각 `Render` 본문에서 **문자열을 만드는 구간과 `Crop` 의 정수
// 블록**만 원본 소스 그대로 옮겼다. GDI 호출(`PrepareText`/`DrawText`/
// `Graphics.DrawImage`)은 실행하지 않는다 — 이 파일 머리말과
// `docs/parity-inventory.md` 에 명시한다.
//
// `Skill.forceCon` 은 예외다. 이 블록은 `Skill.CreateFromNode` **안에** 있어서
// 실제 원본 메서드를 그대로 호출할 수 있다. `FindNode` 를 감싸 Force 경로만
// 가로채고(존재 여부는 실제 데이터로 확인), 나머지는 원본에 넘긴다.
//
// 모드:
//   skillforce     <Data> <fixture.json>
//   familiartooltip<Data> <fixture.json>
//   mobtooltip     <Data> <fixture.json>
//   recipetooltip  <Data> <fixture.json>
static class TooltipTextReference
{
    // ── 공통 ─────────────────────────────────────────────────────
    sealed class RecordingFinder
    {
        public string ForcePath;
        public bool ForceExists;
        readonly CharaModelReference.DataRootFinder inner;

        public RecordingFinder(string dataRoot) { inner = new CharaModelReference.DataRootFinder(dataRoot); }

        public Wz_Node Find(string path, Wz_File wzf = null)
        {
            if (path != null && (path.Contains("UIWindow2.img\\Skill\\main\\Force")
                || path.Contains("UIWindow2.img\\SkillZero\\main\\Alpha")))
            {
                ForcePath = path;
                // 실제 데이터에 그 노드가 있는지. (없으면 null 을 돌려줘 GDI 를 피한다.)
                ForceExists = inner.Find(path, wzf) != null;
                return null;
            }
            return inner.Find(path, wzf);
        }
    }

    static Common.StringLinker LoadLinker(string dataRoot)
    {
        var linker = new Common.StringLinker();
        var stringPath = Path.Combine(dataRoot, "String", "String_000.wz");
        if (File.Exists(stringPath))
        {
            var st = new Wz_Structure();
            st.Load(stringPath);
            LinkerCompat.Load(linker, st.wz_files[0], null, null);
        }
        // Etc 는 FamiliarSkill/MonsterBook/WorldArchive 를 담는다.
        var etcPath = Path.Combine(dataRoot, "Etc", "Etc_000.wz");
        if (File.Exists(etcPath))
        {
            var st = new Wz_Structure();
            st.Load(etcPath);
            linker.Update(null, null, st.wz_files[0].Node, null, null);
        }
        return linker;
    }

    static object JsonValue(JsonElement element, string name)
    {
        return element.TryGetProperty(name, out var value) ? (object)value : null;
    }

    // ── Skill forceCon ───────────────────────────────────────────
    static void SkillForce(string dataRoot, string fixturePath)
    {
        var doc = JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var element in doc.RootElement.GetProperty("nodes").EnumerateArray())
        {
            var node = Program.Build(element);
            foreach (var icon in new[] { "icon", "iconMouseOver", "iconDisabled" })
            {
                var iconNode = node.Nodes[icon];
                if (iconNode != null) iconNode.Value = null; // GDI 픽셀 회피
            }

            var finder = new RecordingFinder(dataRoot);
            CharaSim.Skill skill = null;
            string exception = null;
            try { skill = CharaSim.Skill.CreateFromNode(node, finder.Find, null); }
            catch (Exception ex) { exception = ex.GetType().Name; }

            // 원본 블록의 조건을 노드에서 직접 재구성한다 (예외 시 skill 이 null).
            int id = 0;
            int.TryParse(node.Text, out id);
            var commonNode = node.Nodes["common"]?.Nodes["forceCon"];
            var levelFirst = node.Nodes["level"]?.Nodes["1"]?.Nodes["forceCon"];
            var hyperNode = node.Nodes["hyper"];
            int hyper = hyperNode?.Value == null ? 0 : Convert.ToInt32(hyperNode.Value);
            bool hasCommon = commonNode?.Value != null;
            bool hasLevel = levelFirst?.Value != null;
            bool condition = (hasCommon || hasLevel) && hyper == 0;

            string outcome;
            if (exception == "KeyNotFoundException") outcome = "LevelCommonOnly";
            else if (exception == "FormatException" || exception == "OverflowException") outcome = "InvalidNumber";
            else if (finder.ForcePath != null) outcome = finder.ForceExists ? "Overlay" : "MissingIcon";
            else if (condition) outcome = "NoPath";
            else outcome = "NotApplicable";

            rows.Add(new
            {
                node = node.Text,
                id,
                hyper,
                common_force_con = hasCommon ? commonNode.Value.ToString() : null,
                level0_force_con = hasLevel ? levelFirst.Value.ToString() : null,
                condition,
                path = finder.ForcePath,
                exists = finder.ForceExists,
                outcome,
                exception,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(new { rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }

    // ── Familiar ─────────────────────────────────────────────────
    static void FamiliarTooltip(string dataRoot, string fixturePath)
    {
        var linker = LoadLinker(dataRoot);
        var doc = JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var element in doc.RootElement.GetProperty("cases").EnumerateArray())
        {
            var root = Program.Build(element.GetProperty("node"));
            var pngs = new Dictionary<Wz_Node, (int w, int h)>();
            Program.NeutralizePng(root, pngs);
            var familiar = CharaSim.Familiar.CreateFromNode(root, null, null);
            if (familiar == null) { rows.Add(new { name = element.GetProperty("name").GetString(), familiar = (object)null }); continue; }

            // GetMobName / GetFamiliarSkillName. fixture 의 override 가 우선한다.
            string mobName = null;
            var mobId = familiar.MobID;
            if (element.TryGetProperty("mob_name", out var mobNameEl)) mobName = mobNameEl.ValueKind == JsonValueKind.Null ? null : mobNameEl.GetString();
            else if (linker.StringMob.TryGetValue(mobId, out var mobSr)) mobName = mobSr.Name;

            string skillName = null;
            if (element.TryGetProperty("familiar_skill_name", out var skillNameEl))
                skillName = skillNameEl.ValueKind == JsonValueKind.Null ? null : skillNameEl.GetString();
            else if (linker.StringFamiliarSkill.TryGetValue(familiar.SkillID, out var skillSr))
                skillName = skillSr.Name;

            bool useAssemble = element.TryGetProperty("use_assemble_ui", out var ua) && ua.GetBoolean();
            bool allowOob = element.TryGetProperty("allow_out_of_bounds", out var ao) && ao.GetBoolean();
            int tier = element.TryGetProperty("tier", out var t) ? t.GetInt32() : 0;
            var nameBox = element.GetProperty("name_box");
            int nameW = nameBox[0].GetInt32(), nameH = nameBox[1].GetInt32();

            var measures = new Dictionary<string, (int w, int h)>();
            if (element.TryGetProperty("measurements", out var measurements))
                foreach (var m in measurements.EnumerateArray())
                    measures[m.GetProperty("text").GetString()] = (m.GetProperty("width").GetInt32(), m.GetProperty("height").GetInt32());
            (int w, int h) Measure(string text) => measures.TryGetValue(text ?? "", out var size) ? size : (0, 0);

            var cover = Program.FamiliarCoverNode(root);
            (int w, int h) coverSize = default;
            if (cover != null) pngs.TryGetValue(cover, out coverSize);
            var coverOrigin = familiar.FamiliarCover.Origin;
            bool hasCover = cover != null && pngs.ContainsKey(cover);

            (int w, int h, int ox, int oy) fallback = default;
            if (element.TryGetProperty("mob_default", out var md))
            {
                fallback = (md.GetProperty("width").GetInt32(), md.GetProperty("height").GetInt32(),
                    md.GetProperty("origin_x").GetInt32(), md.GetProperty("origin_y").GetInt32());
            }

            int srcW = hasCover ? coverSize.w : fallback.w;
            int srcH = hasCover ? coverSize.h : fallback.h;
            int mobOriginX = hasCover ? coverOrigin.X : fallback.ox;
            int mobOriginY = hasCover ? coverOrigin.Y : fallback.oy;
            int alignX = useAssemble ? 165 : 161;
            int alignY = useAssemble ? 131 : 200;
            if (useAssemble) mobOriginY = srcH / 2;
            int nameX = useAssemble ? 17 : 31;
            int nameY = useAssemble ? 252 : 222;

            // ── Crop 본문 (원본 그대로) ─────────────────────────────
            int xOffset = alignX - mobOriginX;
            int yOffset = alignY - mobOriginY;
            int tDelta = 0, bDelta = 0, lDelta = 0, rDelta = 0;
            int rectX = 0, rectY = 0, rectW = 0, rectH = 0;
            bool hasRect = !allowOob;
            if (allowOob)
            {
                if (useAssemble)
                {
                    lDelta = mobOriginX > alignX ? mobOriginX - alignX : 0;
                    rDelta = srcW - mobOriginX > 165 ? srcW - mobOriginX - 165 : 0;
                    tDelta = mobOriginY > alignY ? mobOriginY - alignY : 0;
                    bDelta = srcH - mobOriginY > 74 ? srcH - mobOriginY - 74 : 0;
                }
                else
                {
                    lDelta = mobOriginX > alignX ? mobOriginX - alignX : 0;
                    rDelta = srcW - mobOriginX > 154 ? srcW - mobOriginX - 154 : 0;
                    tDelta = mobOriginY > alignY ? mobOriginY - alignY : 0;
                    bDelta = srcH - mobOriginY > 228 ? srcH - mobOriginY - 228 : 0;
                }
            }
            else if (useAssemble)
            {
                if (mobOriginX > 146) { rectX = mobOriginX - 146; rectW += 146; }
                else rectW += mobOriginX;
                if (srcW - mobOriginX > 151) rectW += 151;
                else rectW += srcW - mobOriginX;
                if (mobOriginY > 115) { rectY = mobOriginY - 115; rectH += 115; }
                else rectH += mobOriginY;
                if (srcH - mobOriginY > 112) rectH += 112;
                else rectH += srcH - mobOriginY;
                xOffset = rectX == 0 ? xOffset : 16;
                yOffset = rectY == 0 ? yOffset : 18;
            }
            else
            {
                if (mobOriginX > 108) { rectX = mobOriginX - 108; rectW += 108; }
                else rectW += mobOriginX;
                if (srcW - mobOriginX > 104) rectW += 104;
                else rectW += srcW - mobOriginX;
                if (mobOriginY > 154) { rectY = mobOriginY - 154; rectH += 154; }
                else rectH += mobOriginY;
                if (srcH - mobOriginY > 18) rectH += 18;
                else rectH += srcH - mobOriginY;
                xOffset = rectX == 0 ? xOffset : 53;
                yOffset = rectY == 0 ? yOffset : 46;
            }
            int cropW = hasRect ? rectW : srcW;
            int cropH = hasRect ? rectH : srcH;

            string displayName = mobName ?? "(null)";
            var titleSize = Measure(displayName);
            int titleX = nameX + lDelta + (nameW - titleSize.w) / 2;
            int titleY = nameY + tDelta + (nameH - titleSize.h) / 2;

            object skillBlock = null;
            if (!string.IsNullOrEmpty(skillName))
            {
                var skillSize = Measure(skillName);
                skillBlock = new
                {
                    text = skillName,
                    x = nameX + lDelta + (nameW - skillSize.w) / 2,
                    y = nameY + tDelta + nameH + 1,
                };
            }

            rows.Add(new
            {
                name = element.GetProperty("name").GetString(),
                model = new
                {
                    familiar_id = familiar.FamiliarID,
                    mob_id = familiar.MobID,
                    monster_card_id = familiar.MonsterCardID,
                    familiar_category = familiar.FamiliarCategory,
                    familiar_skill_id = familiar.SkillID,
                    skill_effect_after = familiar.SkillEffectAfter,
                    range = familiar.Range,
                    familiar_attribute = familiar.FamiliarAttribute,
                },
                display_name = displayName,
                skill_name = skillName,
                object_id = familiar.FamiliarID.ToString(CultureInfo.InvariantCulture),
                use_assemble_ui = useAssemble,
                tier,
                crop = new
                {
                    x_offset = xOffset,
                    y_offset = yOffset,
                    t_delta = tDelta,
                    b_delta = bDelta,
                    l_delta = lDelta,
                    r_delta = rDelta,
                    rect = hasRect ? new[] { rectX, rectY, rectW, rectH } : null,
                    width = cropW,
                    height = cropH,
                },
                title = new { text = displayName, x = titleX, y = titleY },
                skill = skillBlock,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(new { rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }

    // ── Mob ──────────────────────────────────────────────────────
    static void MobTooltip(string dataRoot, string fixturePath)
    {
        var linker = LoadLinker(dataRoot);
        var finder = new CharaModelReference.DataRootFinder(dataRoot);
        var doc = JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var element in doc.RootElement.GetProperty("nodes").EnumerateArray())
        {
            var node = Program.Build(element);
            var mob = CharaSim.Mob.CreateFromNode(node, null, null);
            if (mob == null) { rows.Add(new { node = node.Text, mob = (object)null }); continue; }

            string mobName = null;
            if (linker.StringMob.TryGetValue(mob.ID, out var sr)) mobName = sr.Name;
            string NameOf(int id) => linker.StringMob.TryGetValue(id, out var n) ? n.Name : null;
            string MapName(int id) => linker.StringMap.TryGetValue(id, out var m) ? m.Name : null;

            // Etc/MobLocation.img/<id>
            var locations = new List<(string raw, int? mapId)>();
            var locNode = finder.FindNode($"Etc/MobLocation.img/{mob.ID}");
            if (locNode != null)
                foreach (Wz_Node child in locNode.Nodes)
                    locations.Add((child.Text, child.GetValueEx<int>(-1)));

            var blocks = new List<string>();
            var ext = new StringBuilder();
            if (mob.Boss) ext.Append("[보스] ");
            if (mob.Undead) ext.Append("[언데드] ");
            if (mob.FirstAttack) ext.Append("[선제공격] ");
            if (!mob.BodyAttack) ext.Append("[바디어택] ");
            if (mob.DamagedByMob) ext.Append("[몬스터의 데미지를 받음] ");
            if (mob.Invincible) ext.Append("[무적] ");
            if (mob.NotAttack) ext.Append("[공격하지 않음] ");
            if (mob.FixedDamage > 0) ext.Append("[" + mob.FixedDamage + "의 고정 데미지를 받음] ");
            if (ext.Length > 1) { ext.Remove(ext.Length - 1, 1); blocks.Add(ext.ToString()); }

            if (mob.RemoveAfter > 0) blocks.Add("생성 " + mob.RemoveAfter + "초 후 자동으로 사라짐");
            blocks.Add("레벨: " + mob.Level);
            string hpNum = !string.IsNullOrEmpty(mob.FinalMaxHP) ? AddCommaSeparators(mob.FinalMaxHP) : mob.MaxHP.ToString("N0", CultureInfo.InvariantCulture);
            blocks.Add("HP: " + hpNum);
            string mpNum = !string.IsNullOrEmpty(mob.FinalMaxMP) ? AddCommaSeparators(mob.FinalMaxMP) : mob.MaxMP.ToString("N0", CultureInfo.InvariantCulture);
            blocks.Add("MP: " + mpNum);
            blocks.Add("물리공격력: " + mob.PADamage);
            blocks.Add("마법공격력: " + mob.MADamage);
            if (mob.PDDamage >= 0) blocks.Add("물리방어력: " + mob.PDDamage);
            if (mob.MDDamage >= 0) blocks.Add("마법방어력: " + mob.MDDamage);
            if (mob.PDRate >= 0) blocks.Add("물리방어율: " + mob.PDRate + "%");
            if (mob.MDRate >= 0) blocks.Add("마법방어율: " + mob.MDRate + "%");
            blocks.Add("명중치: " + mob.Acc);
            blocks.Add("회피치: " + mob.Eva);
            blocks.Add("넉백: " + mob.Pushed.ToString("N0", CultureInfo.InvariantCulture));
            blocks.Add("경험치: " + mob.Exp.ToString("N0", CultureInfo.InvariantCulture));
            blocks.Add(GetElemAttrString(mob.ElemAttr));

            if (mob.Revive.Count > 0)
            {
                var counts = new Dictionary<int, int>();
                var order = new List<int>();
                foreach (var id in mob.Revive)
                {
                    if (!counts.ContainsKey(id)) order.Add(id);
                    counts.TryGetValue(id, out var count);
                    counts[id] = count + 1;
                }
                var sb = new StringBuilder();
                sb.Append("죽을 시 소환: ");
                int rowCount = 0;
                foreach (var id in order)
                {
                    if (rowCount++ > 0) sb.AppendLine().Append("       ");
                    sb.AppendFormat("{0}({1:D7})", NameOf(id), id);
                    if (counts[id] > 1) sb.Append("*" + counts[id]);
                }
                blocks.Add(sb.ToString());
            }

            var locationLines = new List<string>();
            foreach (var (raw, mapId) in locations)
            {
                string resolved = mapId >= 0 ? (MapName(mapId.Value) ?? "null") : "null";
                locationLines.Add($" - {resolved}({raw})");
            }

            rows.Add(new
            {
                node = node.Text,
                id = mob.ID,
                name = mobName ?? "(null)",
                id_text = mob.ID > -1 ? mob.ID.ToString(CultureInfo.InvariantCulture) : null,
                blocks,
                locations = locationLines,
                location_entries = locations.Select(loc => new
                {
                    raw = loc.raw,
                    map_id = loc.mapId,
                    map_name = loc.mapId >= 0 ? MapName(loc.mapId.Value) : null,
                }).ToList(),
                revive_names = mob.Revive.Distinct()
                    .Select(id => new { id, name = NameOf(id) }).ToList(),
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(new { rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }

    static string GetElemAttrString(CharaSim.MobElemAttr attr)
    {
        var sb1 = new StringBuilder();
        var sb2 = new StringBuilder();
        sb1.Append("얼번불독성암물");
        sb2.Append(GetElemAttrResistString(attr.I));
        sb2.Append(GetElemAttrResistString(attr.L));
        sb2.Append(GetElemAttrResistString(attr.F));
        sb2.Append(GetElemAttrResistString(attr.S));
        sb2.Append(GetElemAttrResistString(attr.H));
        sb2.Append(GetElemAttrResistString(attr.D));
        sb2.Append(GetElemAttrResistString(attr.P));
        sb1.Append('\n').Append(sb2.ToString());
        return sb1.ToString();
    }

    static string GetElemAttrResistString(CharaSim.ElemResistance resist)
    {
        switch (resist)
        {
            case CharaSim.ElemResistance.Immune: return "×";
            case CharaSim.ElemResistance.Resist: return "△";
            case CharaSim.ElemResistance.Normal: return "○";
            case CharaSim.ElemResistance.Weak: return "◎";
            default: return "  ";
        }
    }

    static string AddCommaSeparators(string number)
    {
        return Regex.Replace(number, @"^(\d+?)(\d{3})+$", m =>
        {
            var sb = new StringBuilder();
            sb.Append(m.Result("$1"));
            foreach (Capture cap in m.Groups[2].Captures)
            {
                sb.Append(",");
                sb.Append(cap.ToString());
            }
            return sb.ToString();
        });
    }

    // ── Recipe ───────────────────────────────────────────────────
    static void RecipeTooltip(string dataRoot, string fixturePath)
    {
        var linker = LoadLinker(dataRoot);
        string ItemName(int itemId)
        {
            int itemClass = itemId / 1000000;
            Common.StringResult sr = null;
            if (itemClass == 1) linker.StringEqp.TryGetValue(itemId, out sr);
            else if (itemClass >= 2 && itemClass <= 5) linker.StringItem.TryGetValue(itemId, out sr);
            return sr?.Name;
        }

        var doc = JsonDocument.Parse(File.ReadAllText(fixturePath));
        var rows = new List<object>();
        foreach (var element in doc.RootElement.GetProperty("nodes").EnumerateArray())
        {
            var node = Program.Build(element);
            var recipe = CharaSim.Recipe.CreateFromNode(node);
            if (recipe == null) { rows.Add(new { node = node.Text, recipe = (object)null }); continue; }

            string title = "제작아이템";
            if (recipe.MainTargetItemID != 0)
            {
                string name = ItemName(recipe.MainTargetItemID);
                title += " - " + (name ?? recipe.MainTargetItemID.ToString(CultureInfo.InvariantCulture));
            }
            var targetLines = recipe.TargetItems.Select(item => new
            {
                text = (ItemName(item.ItemID) ?? item.ItemID.ToString(CultureInfo.InvariantCulture)) + " x " + item.Count,
                prob = item.ProbWeight + "%",
            }).ToList();
            var materialLines = recipe.RecipeItems.Select(item =>
                (ItemName(item.ItemID) ?? item.ItemID.ToString(CultureInfo.InvariantCulture)) + " x " + item.Count).ToList();

            rows.Add(new
            {
                node = node.Text,
                recipe_id = recipe.RecipeID,
                object_id = recipe.RecipeID.ToString("d8", CultureInfo.InvariantCulture),
                title,
                target_label = "제작결과",
                target_lines = targetLines,
                material_label = "제작재료",
                material_lines = materialLines,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(new { rows },
            new JsonSerializerOptions { WriteIndented = false }));
    }

    public static void Run(string[] args)
    {
        if (args[0] == "skillforce") SkillForce(args[1], args[2]);
        else if (args[0] == "familiartooltip") FamiliarTooltip(args[1], args[2]);
        else if (args[0] == "mobtooltip") MobTooltip(args[1], args[2]);
        else if (args[0] == "recipetooltip") RecipeTooltip(args[1], args[2]);
    }
}
