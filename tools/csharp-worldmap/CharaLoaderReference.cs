using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using WzComparerR2;
using WzComparerR2.CharaSim;
using WzComparerR2.PluginBase;
using WzComparerR2.WzLib;

/// <summary>
/// `CharaSimLoader` 오라클.
///
/// 원본 `CharaSimLoader.Load*` 는 `PluginManager.FindWz` 로 **이미 열린**
/// WZ 를 찾는다. 그 검색기는 `MainForm` 이 internal 이벤트
/// `PluginManager.WzFileFinding` 으로 주입한다. 이 하네스는 `Wz_Structure` 로
/// 데이터 폴더를 직접 열고, `MainForm.CharaSimLoader_WzFileFinding` 을
/// **축자 전사**한 핸들러를 리플렉션으로 그 이벤트에 붙인 뒤 실제
/// `CharaSimLoader` 메서드를 호출한다. 그래서 `SetItem.CreateFromNode` 등
/// 실제 모델 파서가 그대로 실행된다.
/// </summary>
static class CharaLoaderReference
{
    static readonly List<Wz_Structure> Opened = new();

    public static void Run(string[] args)
    {
        string dataRoot = args[1];
        var setIds = new List<int>();
        var extraActions = new List<string>();
        for (int i = 2; i < args.Length; i++)
        {
            if (args[i] == "--sets" && i + 1 < args.Length)
                setIds.AddRange(args[++i].Split(',', StringSplitOptions.RemoveEmptyEntries)
                    .Select(s => int.Parse(s.Trim(), CultureInfo.InvariantCulture)));
            else if (args[i] == "--actions" && i + 1 < args.Length)
                extraActions.AddRange(args[++i].Split(',', StringSplitOptions.RemoveEmptyEntries)
                    .Select(s => s.Trim()));
        }

        // 그룹 폴더 로드: 엔트리 WZ + 분할 WZ 병합 (Wz_Structure.LoadWzFolder).
        foreach (var group in new[] { "Character", "Etc", "Item", "UI" })
        {
            string folder = Path.Combine(dataRoot, group);
            if (!Directory.Exists(folder))
                continue;
            var st = new Wz_Structure();
            Wz_Node node = null;
            st.LoadWzFolder(folder, ref node);
            Opened.Add(st);
        }

        AttachFindWz();

        CharaSimLoader.ClearAll();
        CharaSimLoader.LoadSetItems(null);
        CharaSimLoader.LoadAstraSubWeapons(null);
        CharaSimLoader.LoadDestinyWeapons(null);
        CharaSimLoader.LoadExclusiveEquips(null);
        CharaSimLoader.LoadCommodities(null, 0);

        var setKeys = CharaSimLoader.LoadedSetItems.Keys.OrderBy(k => k).ToList();
        var astraKeys = CharaSimLoader.LoadedAstraSubWeapons.Keys.OrderBy(k => k).ToList();
        var destinyKeys = CharaSimLoader.LoadedDestinyWeapons.Keys.OrderBy(k => k).ToList();
        var exclusiveKeys = CharaSimLoader.LoadedExclusiveEquips.Keys.OrderBy(k => k).ToList();
        var snKeys = CharaSimLoader.LoadedCommoditiesBySN.Keys.OrderBy(k => k).ToList();
        var itemIdKeys = CharaSimLoader.LoadedCommoditiesByItemId.Keys.OrderBy(k => k).ToList();
        var priceSlot0 = CharaSimLoader.LoadedCommodityPricesByItemId[0];
        var priceSlot1 = CharaSimLoader.LoadedCommodityPricesByItemId[1];
        var priceKeys0 = priceSlot0.Keys.OrderBy(k => k).ToList();
        var priceKeys1 = priceSlot1.Keys.OrderBy(k => k).ToList();

        var digests = new
        {
            set_items = Digest(setKeys, setKeys.Select(id =>
            {
                var set = CharaSimLoader.LoadedSetItems[id];
                return string.Join("|",
                    I(id), set.SetItemName ?? "", I(set.CompleteCount),
                    set.Parts ? "1" : "0", set.ExpandToolTip ? "1" : "0",
                    I(set.Effects.Count), I(set.ItemIDs.Parts.Count));
            })),
            astra_sub_weapons = Digest(astraKeys, astraKeys.Select(id =>
            {
                var info = CharaSimLoader.LoadedAstraSubWeapons[id];
                return string.Join("|", I(info.ID), I(info.Index), I(info.Job));
            })),
            destiny_weapons = Digest(destinyKeys, destinyKeys.Select(phase =>
            {
                var ids = CharaSimLoader.LoadedDestinyWeapons[phase];
                return $"{I(phase)}|{string.Join(",", ids.Select(I))}";
            })),
            exclusive_equips = Digest(exclusiveKeys, exclusiveKeys.Select(id =>
            {
                var equip = CharaSimLoader.LoadedExclusiveEquips[id];
                return string.Join("|", I(id), equip.Info ?? "",
                    string.Join(",", equip.Items.Select(I)), equip.Msg ?? "");
            })),
            commodities_by_sn = Digest(snKeys, snKeys.Select(sn =>
            {
                var c = CharaSimLoader.LoadedCommoditiesBySN[sn];
                return string.Join("|", I(c.SN), I(c.ItemId), I(c.Count), I(c.Price), I(c.OnSale),
                    I(c.PriceInfo.Count), I(c.PriceInfo.Price),
                    c.PriceInfo.Meso ? "1" : "0", c.PriceInfo.Reboot ? "1" : "0");
            })),
            commodities_by_item_id = Digest(itemIdKeys, itemIdKeys.Select(itemId =>
            {
                var c = CharaSimLoader.LoadedCommoditiesByItemId[itemId];
                return $"{I(itemId)}|{I(c.SN)}";
            })),
            commodity_prices_by_item_id = new[]
            {
                Digest(priceKeys0, priceKeys0.Select(itemId =>
                    $"{I(itemId)}|{PriceLine(priceSlot0[itemId])}")),
                Digest(priceKeys1, priceKeys1.Select(itemId =>
                    $"{I(itemId)}|{PriceLine(priceSlot1[itemId])}")),
            },
        };

        // `LoadSetItem` 샘플: 인자가 없으면 결정적으로 5개(+없는 ID)를 고른다.
        if (setIds.Count == 0)
        {
            if (setKeys.Count > 0)
            {
                setIds.Add(setKeys[0]);
                setIds.Add(setKeys[setKeys.Count / 2]);
                setIds.Add(setKeys[setKeys.Count - 1]);
                if (CharaSimLoader.LoadedSetItems.ContainsKey(352))
                    setIds.Add(352);
                setIds.Add(setKeys
                    .OrderByDescending(id => CharaSimLoader.LoadedSetItems[id].Effects.Count)
                    .ThenBy(id => id)
                    .First());
            }
            setIds.Add(999999999); // 존재하지 않는 ID → null 경로
        }
        setIds = setIds.Distinct().OrderBy(x => x).ToList();

        var samples = setIds.Select(id =>
        {
            var set = CharaSimLoader.LoadSetItem(id, null);
            return new
            {
                id,
                found = set != null,
                item = set == null ? null : Program.SetItemRow(set),
            };
        }).ToList();

        // 액션: `Character/00002000.img` 의 모든 액션 + 요청/프로브.
        var actionRoot = PluginManager.FindWz("Character/00002000.img");
        var actions = actionRoot == null
            ? new List<string>()
            : actionRoot.Nodes.Select(n => n.Text).OrderBy(s => s, StringComparer.Ordinal).ToList();
        var probes = new List<string>(actions);
        probes.AddRange(extraActions);
        probes.Add("");
        probes.Add("__missing__");
        probes = probes.Distinct().ToList();

        var delays = probes.Select(name => new
        {
            action = name,
            delay = CharaSimLoader.GetActionDelay(name, null),
        }).ToList();

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            data_root = dataRoot,
            digests,
            set_item_samples = samples,
            action_delays = delays,
        }, new JsonSerializerOptions { WriteIndented = false }));
    }

    static string PriceLine(List<CommodityPriceInfo> prices)
    {
        return string.Join(";", prices.Select(p =>
            $"{I(p.Count)},{I(p.Price)},{(p.Meso ? "1" : "0")},{(p.Reboot ? "1" : "0")}"));
    }

    static string I(int value) => value.ToString(CultureInfo.InvariantCulture);

    static object Digest(IReadOnlyList<int> keys, IEnumerable<string> lines)
    {
        var keyText = string.Join("\n", keys.Select(I));
        var lineText = string.Join("\n", lines);
        return new
        {
            count = keys.Count,
            keys_sha256 = Sha256Hex(keyText),
            summary_sha256 = Sha256Hex(lineText),
        };
    }

    static string Sha256Hex(string text) =>
        Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(text))).ToLowerInvariant();

    static void AttachFindWz()
    {
        var field = typeof(PluginManager).GetField(
            "WzFileFinding", BindingFlags.NonPublic | BindingFlags.Static);
        if (field == null)
            throw new Exception("PluginManager.WzFileFinding 이벤트를 찾지 못했습니다");
        var handler = new FindWzEventHandler(FindWzHandler);
        field.SetValue(null, Delegate.Combine((Delegate)field.GetValue(null), handler));
    }

    /// <summary>`MainForm.CharaSimLoader_WzFileFinding` 축자 전사.</summary>
    static void FindWzHandler(object sender, FindWzEventArgs e)
    {
        string[] fullPath = null;
        if (!string.IsNullOrEmpty(e.FullPath))
        {
            fullPath = e.FullPath.Split('/', '\\');
            e.WzType = Enum.TryParse<Wz_Type>(fullPath[0], true, out var wzType)
                ? wzType : Wz_Type.Unknown;
        }

        var preSearch = new List<Wz_Node>();
        if (e.WzType != Wz_Type.Unknown)
        {
            IEnumerable<Wz_Structure> preSearchWz = e.WzFile?.WzStructure != null
                ? new[] { e.WzFile.WzStructure }
                : Opened;
            foreach (var wzs in preSearchWz)
            {
                Wz_File baseWz = null;
                bool find = false;
                foreach (Wz_File wz_f in wzs.wz_files)
                {
                    if (wz_f.Type == e.WzType)
                    {
                        if (wz_f.Node.Nodes.Count <= 0)
                            continue;
                        preSearch.Add(wz_f.Node);
                        find = true;
                    }
                    if (wz_f.Type == Wz_Type.Base)
                        baseWz = wz_f;
                }

                // data.wz 형식 감지
                if (baseWz != null && !find)
                {
                    string key = e.WzType.ToString();
                    foreach (Wz_Node node in baseWz.Node.Nodes)
                    {
                        if (node.Text == key && node.Nodes.Count > 0)
                            preSearch.Add(node);
                    }
                }
            }
        }

        if (fullPath == null || fullPath.Length <= 1)
        {
            if (e.WzType != Wz_Type.Unknown && preSearch.Count > 0)
            {
                e.WzNode = preSearch[0];
                e.WzFile = preSearch[0].Value as Wz_File;
            }
            return;
        }

        if (preSearch.Count <= 0)
            return;

        foreach (var wzFileNode in preSearch)
        {
            var searchNode = wzFileNode;
            for (int i = 1; i < fullPath.Length && searchNode != null; i++)
            {
                searchNode = searchNode.Nodes[fullPath[i]];
                var img = searchNode.GetValueEx<Wz_Image>(null);
                if (img != null)
                    searchNode = img.TryExtract() ? img.Node : null;
            }

            if (searchNode != null)
            {
                e.WzNode = searchNode;
                e.WzFile = wzFileNode.Value as Wz_File;
                return;
            }
        }
        e.WzNode = null;
        e.WzFile = null;
    }
}
