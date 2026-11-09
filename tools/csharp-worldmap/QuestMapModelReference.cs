using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using WzComparerR2.WzLib;
using CharaSim = WzComparerR2.CharaSim;

// CharaSim `Quest`(`Quest.cs` + `QuestReward.cs`) 와 `Map`(`Map.cs`) 의
// `CreateFromNode` 를 실제 C# 으로 실행해 덤프한다.
//
// 모드:
//   questmodels <Data>                   전체 QuestData 스캔 (파일별 수/SHA-256 + 샘플)
//   questmodels <Data> <file> <image>     한 이미지 전 필드
//   mapmodels   <Data>                   전체 Map 이미지 스캔
//   mapmodels   <Data> <file> <image>     한 이미지 전 필드
//
// `Quest.CreateFromNode` 는 `Check/0/npc` 의 `Npc.CreateFromNode` 를 호출하고
// 그 안에서 GDI `BitmapOrigin` 을 만든다. macOS 에서는 픽셀 디코드가 불가능
// 하므로 NPC 이미지의 캔버스 값을 잠시 비우고, UOL/`_outlink` 해석 후의
// PNG 존재/크기/origin 은 미리 캡처해 둔다 (`CharaModelReference` 와 같은 방식).
static class QuestMapModelReference
{
    const string Null = "\u0001null";
    static string ToSig(string text) => text ?? Null;

    // ── Quest ─────────────────────────────────────────────────────
    static object QuestRow(CharaSim.Quest quest, CharaModelReference.NpcCaptured npc)
    {
        object RewardJson(CharaSim.QuestReward reward) => new
        {
            exp = reward.Exp,
            meso = reward.Meso,
            pop = reward.Pop,
            pet_tameness = reward.PetTameness,
            count = reward.Count,
            has_values = reward.HasValues,
            total_prob = reward.TotalProb,
            exp_string = reward.ExpString,
            meso_string = reward.MesoString,
            attr_exps = reward.AttrExps.Select(kv => new object[] { kv.Key, kv.Value }).ToList(),
            items = reward.Items.Select(i => new
            {
                id = i.ID,
                count = i.Count,
                prob = i.Prob,
                job = i.Job,
                gender = i.Gender,
            }).ToList(),
            sps = reward.Sps.Select(s => new { sp = s.SP, jobs = s.Jobs }).ToList(),
        };
        return new
        {
            id = quest.ID,
            lvmin = quest.Lvmin,
            lvmax = quest.Lvmax,
            blocked = quest.Blocked,
            lv_limit = quest.LvLimit,
            recommend_except = quest.RecommendExcept,
            name = quest.Name,
            demand_base = quest.DemandBase,
            demand_summary = quest.DemandSummary,
            place_summary = quest.PlaceSummary,
            reward_summary = quest.RewardSummary,
            summary = quest.Summary,
            desc = quest.Desc,
            check0_npc = quest.Check0Npc == null
                ? null
                : CharaModelReference.NpcRow(quest.Check0Npc, npc),
            check1_npc = quest.Check1NpcID,
            reward = RewardJson(quest.Reward),
            act1_reward = RewardJson(quest.Act1Reward),
            medal_category = quest.MedalCategory,
            category = quest.Category,
            check1_items = quest.Check1Items
                .Select(kv => new { key = kv.Key, id = kv.Value.ID, count = kv.Value.Count })
                .ToList(),
            check1_infoex = quest.Check1Infoex
                .Select(kv => new object[] { kv.Key, kv.Value }).ToList(),
            state = quest.State,
        };
    }

    // `Quest` 전 필드 서명. Rust `quest_signature` 와 같은 순서/구분자.
    static string QuestSignature(CharaSim.Quest quest, CharaModelReference.NpcCaptured npc)
    {
        var sb = new StringBuilder();
        void Val(long v) => CharaModelReference.SigValue(sb, v);
        void Field(string v) => CharaModelReference.SigField(sb, v);
        void Reward(CharaSim.QuestReward reward)
        {
            Val(reward.Exp);
            Val(reward.Meso);
            Val(reward.Pop);
            Val(reward.PetTameness);
            Val(reward.AttrExps.Count);
            foreach (var kv in reward.AttrExps)
            {
                Field(kv.Key);
                Val(kv.Value);
            }
            Val(reward.Items.Count);
            foreach (var item in reward.Items)
            {
                Val(item.ID);
                Val(item.Count);
                Val(item.Prob ?? -1);
                Val(item.Job);
                Val(item.Gender);
            }
            Val(reward.Sps.Count);
            foreach (var sp in reward.Sps)
            {
                Val(sp.SP);
                Val(sp.Jobs.Count);
                foreach (var job in sp.Jobs) Val(job);
            }
        }

        Val(quest.ID);
        Val(quest.Lvmin);
        Val(quest.Lvmax);
        Val(quest.Blocked ? 1 : 0);
        Val(quest.LvLimit ? 1 : 0);
        Val(quest.RecommendExcept ? 1 : 0);
        Field(ToSig(quest.Name));
        Field(ToSig(quest.DemandBase));
        Field(ToSig(quest.DemandSummary));
        Field(ToSig(quest.PlaceSummary));
        Field(ToSig(quest.RewardSummary));
        Field(ToSig(quest.Summary));
        for (int i = 0; i < 3; i++) Field(ToSig(quest.Desc[i]));
        Val(quest.Check0Npc == null ? 0 : 1);
        if (quest.Check0Npc != null)
            Field(CharaModelReference.NpcSignature(quest.Check0Npc, npc));
        Val(quest.Check1NpcID);
        Reward(quest.Reward);
        Reward(quest.Act1Reward);
        Val(quest.MedalCategory);
        Val(quest.Category.Count);
        foreach (var value in quest.Category) Val(value);
        Val(quest.Check1Items.Count);
        foreach (var kv in quest.Check1Items)
        {
            Field(kv.Key);
            Val(kv.Value.ID);
            Val(kv.Value.Count);
        }
        Val(quest.Check1Infoex.Count);
        foreach (var kv in quest.Check1Infoex)
        {
            Field(kv.Key);
            Val(kv.Value ? 1 : 0);
        }
        Val(quest.State);
        return sb.ToString();
    }

    // Quest 한 이미지: NPC 픽셀만 비우고 원본 `CreateFromNode` 를 그대로 부른다.
    static (CharaSim.Quest quest, CharaModelReference.NpcCaptured npc) ParseQuest(
        Wz_Node image, CharaModelReference.DataRootFinder finder)
    {
        var npcId = image.FindNodeByPath("Check\\0\\npc")?.GetValueEx<int>(0) ?? 0;
        Wz_Node npcNode = npcId != 0 ? finder.Find($"Npc/{npcId:d7}.img") : null;
        var captured = npcNode == null ? null : CharaModelReference.CaptureNpc(npcNode, finder);
        var restores = new List<(Wz_Node node, object value)>();
        if (npcNode != null) CharaModelReference.NeutralizeNpc(npcNode, finder, restores);
        try
        {
            var quest = CharaSim.Quest.CreateFromNode(image, finder.Find, null);
            return (quest, captured);
        }
        finally
        {
            for (int i = restores.Count - 1; i >= 0; i--)
                restores[i].node.Value = restores[i].value;
        }
    }

    static void SingleQuest(string dataRoot, string file, string imageName) =>
        Single(dataRoot, file, imageName, "QuestData", (image, finder) =>
        {
            var (quest, npc) = ParseQuest(image, finder);
            return quest == null
                ? null
                : new { row = QuestRow(quest, npc), signature = QuestSignature(quest, npc) };
        });

    static void ScanQuest(string dataRoot)
    {
        var finder = new CharaModelReference.DataRootFinder(dataRoot);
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

        foreach (var wz in CharaModelReference.AllSplitFiles(Path.Combine(dataRoot, "Quest", "QuestData")))
        {
            var relative = Path.GetRelativePath(dataRoot, wz).Replace('\\', '/');
            var sb = new StringBuilder();
            int count = 0, errors = 0, withName = 0, withDesc = 0, blocked = 0,
                lvLimit = 0, recommendExcept = 0, demandBase = 0, demandSummary = 0,
                placeSummary = 0, rewardSummary = 0, summary = 0, check0Npc = 0,
                check1Npc = 0, check1Items = 0, infoex = 0, rewardValues = 0,
                act1Values = 0, category = 0, medal = 0, state = 0, imagesTotal = 0;
            var errorSamples = new List<string>();
            foreach (var (imageName, image) in CharaModelReference.Images(wz))
            {
                imagesTotal++;
                CharaSim.Quest quest;
                CharaModelReference.NpcCaptured npc;
                try
                {
                    (quest, npc) = ParseQuest(image, finder);
                }
                catch (Exception ex)
                {
                    errors++;
                    if (errorSamples.Count < 5)
                        errorSamples.Add(imageName + ": " + ex.GetType().Name + " " + ex.Message);
                    continue;
                }
                if (quest == null) continue;
                object row = QuestRow(quest, npc);
                sb.Append(QuestSignature(quest, npc)).Append('\u001e');
                count++;
                total++;
                if (!sampledImage)
                {
                    imagesOut.Add(new
                    {
                        categoryName = "QuestData",
                        file = relative,
                        image = imageName,
                        count = 1,
                        rows = new[] { row },
                    });
                    sampledImage = true;
                }
                if (quest.Name != null) { withName++; Feature("name", relative, imageName, row); }
                if (quest.Desc.Any(d => d != null)) { withDesc++; Feature("desc", relative, imageName, row); }
                if (quest.Blocked) { blocked++; Feature("blocked", relative, imageName, row); }
                if (quest.LvLimit) { lvLimit++; Feature("lv_limit", relative, imageName, row); }
                if (quest.RecommendExcept) { recommendExcept++; Feature("recommend_except", relative, imageName, row); }
                if (quest.DemandBase != null) { demandBase++; Feature("demand_base", relative, imageName, row); }
                if (quest.DemandSummary != null) { demandSummary++; Feature("demand_summary", relative, imageName, row); }
                if (quest.PlaceSummary != null) { placeSummary++; Feature("place_summary", relative, imageName, row); }
                if (quest.RewardSummary != null) { rewardSummary++; Feature("reward_summary", relative, imageName, row); }
                if (quest.Summary != null) { summary++; Feature("summary", relative, imageName, row); }
                if (quest.Check0Npc != null) { check0Npc++; Feature("check0_npc", relative, imageName, row); }
                if (quest.Check1NpcID != 0) { check1Npc++; Feature("check1_npc", relative, imageName, row); }
                if (quest.Check1Items.Count > 0) { check1Items++; Feature("check1_items", relative, imageName, row); }
                if (quest.Check1Infoex.Count > 0) { infoex++; Feature("infoex", relative, imageName, row); }
                if (quest.Reward.HasValues) { rewardValues++; Feature("reward_values", relative, imageName, row); }
                if (quest.Act1Reward.HasValues) { act1Values++; Feature("act1_values", relative, imageName, row); }
                if (quest.Category.Count > 0) { category++; Feature("category", relative, imageName, row); }
                if (quest.MedalCategory != 0) { medal++; Feature("medal_category", relative, imageName, row); }
                if (quest.State != 0) { state++; Feature("state", relative, imageName, row); }
            }
            rows.Add(new
            {
                file = relative,
                count,
                errors,
                sha256 = CharaModelReference.Sha256Hex(sb.ToString()),
                with_name = withName,
                with_desc = withDesc,
                blocked,
                lv_limit = lvLimit,
                recommend_except = recommendExcept,
                demand_base = demandBase,
                demand_summary = demandSummary,
                place_summary = placeSummary,
                reward_summary = rewardSummary,
                summary,
                check0_npc = check0Npc,
                check1_npc = check1Npc,
                check1_items = check1Items,
                infoex,
                reward_values = rewardValues,
                act1_values = act1Values,
                category,
                medal_category = medal,
                state,
                images_total = imagesTotal,
                error_samples = errorSamples,
            });
        }
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            count = rows.Count, total, rows, images = imagesOut, features,
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    // `wz quest-tooltips` 회귀 fixture — 렌더러가 쓰는 부분집합만 캐논화한다.
    // (Rust `commands::db2::quest_tooltip_tests` 와 같은 순서/구분자)
    static void QuestTooltipCanon(string dataRoot)
    {
        var finder = new CharaModelReference.DataRootFinder(dataRoot);
        var quests = new List<(CharaSim.Quest quest, CharaModelReference.NpcCaptured npc)>();
        foreach (var wz in CharaModelReference.AllSplitFiles(Path.Combine(dataRoot, "Quest", "QuestData")))
        {
            foreach (var (_, image) in CharaModelReference.Images(wz))
            {
                var (quest, npc) = ParseQuest(image, finder);
                if (quest != null) quests.Add((quest, npc));
            }
        }
        quests.Sort((a, b) => a.quest.ID.CompareTo(b.quest.ID));

        var rec = "\u001e";
        var field = "\u001f";
        string Join(IEnumerable<string> parts, string sep) => string.Join(sep, parts);
        var rows = quests.Select(q =>
        {
            var aw = q.quest.Act1Reward;
            var reward = Join(new[]
            {
                aw.Exp.ToString(),
                aw.Meso.ToString(),
                aw.Pop.ToString(),
                aw.PetTameness.ToString(),
                Join(aw.AttrExps.Select(kv => $"{kv.Key}:{kv.Value}"), ";"),
                Join(aw.Items.Select(i => string.Join(":", new[]
                {
                    i.ID.ToString(), i.Count.ToString(),
                    i.Prob.HasValue ? i.Prob.Value.ToString() : "None",
                    i.Job.ToString(), i.Gender.ToString(),
                })), ";"),
                Join(aw.Sps.Select(s => $"{s.SP}:{Join(s.Jobs.Select(j => j.ToString()), ",")}"), ";"),
            }, field);
            return Join(new[]
            {
                q.quest.ID.ToString(),
                q.quest.Name ?? "",
                Join(q.quest.Desc.Select(d => d ?? ""), "|"),
                q.quest.Blocked ? "1" : "0",
                q.quest.Lvmin.ToString(),
                q.quest.Lvmax.ToString(),
                q.quest.LvLimit ? "1" : "0",
                q.quest.RecommendExcept ? "1" : "0",
                q.quest.DemandBase ?? "",
                q.quest.Check1NpcID.ToString(),
                Join(q.quest.Check1Items.Select(i => $"{i.Key}:{i.Value.ID}:{i.Value.Count}"), ";"),
                Join(q.quest.Check1Infoex.Select(kv => $"{kv.Key}:{(kv.Value ? 1 : 0)}"), ";"),
                reward,
            }, rec.ToString());
        }).ToList();
        var canon = Join(rows, rec.ToString());
        Console.WriteLine(JsonSerializer.Serialize(new
        {
            rows = rows.Count,
            sha256 = CharaModelReference.Sha256Hex(canon),
        }, new JsonSerializerOptions { WriteIndented = true }));
    }

    // ── Map ───────────────────────────────────────────────────────
    static object MapRow(CharaSim.Map map)
    {
        object Icon(CharaSim.Map.MiniMapIcon icon) => new
        {
            x = icon.X,
            y = icon.Y,
            type = icon.Type,
        };
        return new
        {
            id = map.MapID,
            link = map.Link,
            barrier = map.Barrier,
            barrier_arc = map.BarrierArc,
            barrier_aut = map.BarrierAut,
            has_mini_map = map.MiniMapNode != null,
            mini_map_width = map.MiniMapWidth,
            mini_map_height = map.MiniMapHeight,
            mini_map_center_x = map.MiniMapCenterX,
            mini_map_center_y = map.MiniMapCenterY,
            map_mark = map.MapMark,
            bgm = map.Bgm,
            mobs = map.Mobs,
            npcs = map.Npcs,
            mini_map_npcs = map.MiniMapNpcs.Select(Icon).ToList(),
            mini_map_mobs = map.MiniMapMobs.Select(Icon).ToList(),
            mini_map_portals = map.MiniMapPortals.Select(Icon).ToList(),
            mini_map_illuminant_clusters = map.MiniMapIlluminantClusters.Select(Icon).ToList(),
        };
    }

    // `Map` 전 필드 서명. Rust `map_signature` 와 같은 순서/구분자.
    static string MapSignature(CharaSim.Map map)
    {
        var sb = new StringBuilder();
        void Val(long v) => CharaModelReference.SigValue(sb, v);
        void Field(string v) => CharaModelReference.SigField(sb, v);
        void Icons(List<CharaSim.Map.MiniMapIcon> icons)
        {
            Val(icons.Count);
            foreach (var icon in icons)
            {
                Val(icon.X);
                Val(icon.Y);
                Val(icon.Type);
            }
        }

        Val(map.MapID);
        Val(map.Link ?? -1);
        Val(map.Barrier);
        Val(map.BarrierArc);
        Val(map.BarrierAut);
        Val(map.MiniMapNode == null ? 0 : 1);
        Val(map.MiniMapWidth);
        Val(map.MiniMapHeight);
        Val(map.MiniMapCenterX);
        Val(map.MiniMapCenterY);
        Field(ToSig(map.MapMark));
        Field(ToSig(map.Bgm));
        Val(map.Mobs.Count);
        foreach (var id in map.Mobs) Val(id);
        Val(map.Npcs.Count);
        foreach (var id in map.Npcs) Val(id);
        Icons(map.MiniMapNpcs);
        Icons(map.MiniMapMobs);
        Icons(map.MiniMapPortals);
        Icons(map.MiniMapIlluminantClusters);
        return sb.ToString();
    }

    static void SingleMap(string dataRoot, string file, string imageName) =>
        Single(dataRoot, file, imageName, "Map", (image, finder) =>
        {
            var map = CharaSim.Map.CreateFromNode(image, finder.Find, null);
            return map == null
                ? null
                : new { row = MapRow(map), signature = MapSignature(map) };
        });

    static void ScanMap(string dataRoot)
    {
        var finder = new CharaModelReference.DataRootFinder(dataRoot);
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

        var dir = Path.Combine(dataRoot, "Map", "Map");
        foreach (var wz in CharaModelReference.AllSplitFiles(dir))
        {
            // `Map_000.wz`(AreaCode/FieldGenerator/Graph)는 맵 이미지가 아니고,
            // `_Canvas` 분할 파일의 이미지는 이름만 9자리일 뿐 맵 노드가 아니다.
            if (Path.GetFileName(wz) == "Map_000.wz") continue;
            if (wz.Contains("/_Canvas/") || wz.Contains("\\_Canvas\\")) continue;
            var relative = Path.GetRelativePath(dataRoot, wz).Replace('\\', '/');
            var sb = new StringBuilder();
            int count = 0, errors = 0, withLink = 0, withBarrier = 0, withMiniMap = 0,
                withMapMark = 0, withBgm = 0, withMobs = 0, withNpcs = 0,
                withMiniMapNpcs = 0, withMiniMapMobs = 0, withMiniMapPortals = 0,
                withClusters = 0, imagesTotal = 0, rejectedName = 0;
            var rejectedSamples = new List<string>();
            var errorSamples = new List<string>();
            foreach (var (imageName, image) in CharaModelReference.Images(wz))
            {
                imagesTotal++;
                CharaSim.Map map;
                try
                {
                    map = CharaSim.Map.CreateFromNode(image, finder.Find, null);
                }
                catch (Exception ex)
                {
                    errors++;
                    if (errorSamples.Count < 5)
                        errorSamples.Add(imageName + ": " + ex.GetType().Name + " " + ex.Message);
                    continue;
                }
                if (map == null)
                {
                    rejectedName++;
                    if (rejectedSamples.Count < 5) rejectedSamples.Add(imageName);
                    continue;
                }
                object row = MapRow(map);
                sb.Append(MapSignature(map)).Append('\u001e');
                count++;
                total++;
                if (!sampledImage)
                {
                    imagesOut.Add(new
                    {
                        categoryName = "Map",
                        file = relative,
                        image = imageName,
                        count = 1,
                        rows = new[] { row },
                    });
                    sampledImage = true;
                }
                if (map.Link != null) { withLink++; Feature("link", relative, imageName, row); }
                if (map.Barrier != 0) { withBarrier++; Feature("barrier", relative, imageName, row); }
                if (map.MiniMapNode != null) { withMiniMap++; Feature("mini_map", relative, imageName, row); }
                if (map.MapMark != null) { withMapMark++; Feature("map_mark", relative, imageName, row); }
                if (map.Bgm != null) { withBgm++; Feature("bgm", relative, imageName, row); }
                if (map.Mobs.Count > 0) { withMobs++; Feature("mobs", relative, imageName, row); }
                if (map.Npcs.Count > 0) { withNpcs++; Feature("npcs", relative, imageName, row); }
                if (map.MiniMapNpcs.Count > 0) { withMiniMapNpcs++; Feature("mini_map_npcs", relative, imageName, row); }
                if (map.MiniMapMobs.Count > 0) { withMiniMapMobs++; Feature("mini_map_mobs", relative, imageName, row); }
                if (map.MiniMapPortals.Count > 0) { withMiniMapPortals++; Feature("mini_map_portals", relative, imageName, row); }
                if (map.MiniMapIlluminantClusters.Count > 0) { withClusters++; Feature("illuminant_clusters", relative, imageName, row); }
            }
            rows.Add(new
            {
                file = relative,
                count,
                errors,
                sha256 = CharaModelReference.Sha256Hex(sb.ToString()),
                with_link = withLink,
                with_barrier = withBarrier,
                with_mini_map = withMiniMap,
                with_map_mark = withMapMark,
                with_bgm = withBgm,
                with_mobs = withMobs,
                with_npcs = withNpcs,
                with_mini_map_npcs = withMiniMapNpcs,
                with_mini_map_mobs = withMiniMapMobs,
                with_mini_map_portals = withMiniMapPortals,
                with_illuminant_clusters = withClusters,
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

    // ── 공용 ──────────────────────────────────────────────────────
    static void Single(string dataRoot, string file, string imageName, string group,
        Func<Wz_Node, CharaModelReference.DataRootFinder, object> parse)
    {
        var finder = new CharaModelReference.DataRootFinder(dataRoot);
        var path = Path.IsPathRooted(file) ? file : Path.Combine(dataRoot, file);
        var node = CharaModelReference.Images(path)
            .FirstOrDefault(x => x.name == imageName || x.name + ".img" == imageName);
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
            group,
            count = parsed == null ? 0 : 1,
            rows = parsed == null ? Array.Empty<object>() : new[] { parsed },
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    public static void Run(string[] args)
    {
        if (args[0] == "questmodels" && args.Length >= 4) SingleQuest(args[1], args[2], args[3]);
        else if (args[0] == "questmodels") ScanQuest(args[1]);
        else if (args[0] == "questtooltipcanon") QuestTooltipCanon(args[1]);
        else if (args[0] == "mapmodels" && args.Length >= 4) SingleMap(args[1], args[2], args[3]);
        else if (args[0] == "mapmodels") ScanMap(args[1]);
        else throw new ArgumentException("unknown quest/map model mode: " + args[0]);
    }
}
