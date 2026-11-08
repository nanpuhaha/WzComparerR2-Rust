// 캐시패키지 툴팁 **텍스트**의 macOS 검증용 참조 구현.
//
// 원본은 WzComparerR2/CharaSimControl/CashPackageRender.cs 의
// `CashPackageTooltipRender.RenderCashPackage` 이다. 이 메서드는 private 이고
// 본문 전체가 System.Drawing(Graphics/Bitmap/TextRenderer)에 묶여 있어
// macOS 에서 호출할 수 없다. 그래서 원본 메서드에서 **문자열을 만드는 부분만**
// 그대로 옮기고, 그리기/폭 계산/열 나눔은 제거했다. 옮긴 구간은 원본
// `RenderCashPackage` 의 다음 줄들이다.
//
//   - `topAttrList` (판매기간/구매제한) — :196-247
//   - `desc` (onlyCash/onlyCashTrade) — :258-278
//   - 아이템별 `name`/`info`/`time`/할인율 — :357-470
//   - 합계 `totalPrice`/`totalOriginalPrice`/할인율 — :489-506
//
// 원본과 **다른 점은 레이아웃뿐**이다: 폭 측정, 열 나눔, 아이콘, 점선,
// `picH` 이동. 문자열 분기와 부수효과(originalPrice 추론)는 원본 그대로다.
//
// ⚠️ 이 파일은 "원본을 호출"한 것이 아니라 "원본 본문을 옮긴 것"이다.
// 따라서 Rust 쪽과 이 참조 구현이 같은 오독을 공유할 가능성은 남는다.
// 대신 실제 WZ 데이터 1,659 패키지 × 2 스타일로 문자열/순서/구분자를
// 고정하고, 별도로 원본 소스 줄과 대조했다.

using System;
using System.Collections.Generic;
using System.Text.Json;
using WzComparerR2.CharaSim;
using WzComparerR2.Common;
using WzComparerR2.WzLib;

static class CashPackageTooltipReference
{
    sealed class CashPackageRow
    {
        public int ItemID;
        public string name;
        public string desc;
        public int onlyCash;
        public List<int> SN = new List<int>();
    }

    public static void Run(Wz_Node itemRoot, Wz_Node cashRoot, Wz_Node commodityRoot, StringLinker linker)
    {
        var packages = new List<CashPackageRow>();
        if (itemRoot != null)
        {
            foreach (Wz_Node node in itemRoot.Nodes)
            {
                if (!int.TryParse(node.Text, out int id)) continue;
                var pkg = new CashPackageRow { ItemID = id };
                foreach (Wz_Node sub in node.Nodes)
                {
                    switch (sub.Text)
                    {
                        case "name": pkg.name = Convert.ToString(sub.Value); break;
                        case "desc": pkg.desc = Convert.ToString(sub.Value); break;
                        case "onlyCash": pkg.onlyCash = Convert.ToInt32(sub.Value); break;
                    }
                }
                var cashNode = cashRoot?.Nodes[id.ToString()];
                if (cashNode?.Nodes["SN"] != null)
                {
                    foreach (Wz_Node sub in cashNode.Nodes["SN"].Nodes)
                        pkg.SN.Add(Convert.ToInt32(sub.Value));
                }
                packages.Add(pkg);
            }
        }

        // `CharaSimLoader.LoadCommodities` 와 같은 삽입 순서/참조 공유.
        var bySn = new Dictionary<int, Commodity>();
        var byItemId = new Dictionary<int, Commodity>();
        if (commodityRoot != null)
        {
            foreach (Wz_Node node in commodityRoot.Nodes)
            {
                if (!int.TryParse(node.Text, out _)) continue;
                var c = Commodity.CreateFromNode(node);
                if (c == null) continue;
                bySn[c.SN] = c;
                if (c.ItemId / 10000 == 910) byItemId[c.ItemId] = c;
            }
        }

        var rows = new List<object>();
        foreach (var pkg in packages)
        {
            rows.Add(Render(pkg, bySn, byItemId, linker, false));
            rows.Add(Render(pkg, bySn, byItemId, linker, true));
        }
        Console.WriteLine(JsonSerializer.Serialize(rows));
    }

    static object Render(
        CashPackageRow pkg,
        Dictionary<int, Commodity> bySn,
        Dictionary<int, Commodity> byItemId,
        StringLinker linker,
        bool ani22)
    {
        bool onlyCashTrade = false;

        // 첫 루프(폭 계산)에서 남는 상태는 onlyCashTrade 하나뿐이다.
        foreach (int sn in pkg.SN)
        {
            var commodity = bySn[sn];
            if (commodity.Bonus == 2) onlyCashTrade = true;
        }

        Commodity commodityPackage = new Commodity();
        if (byItemId.ContainsKey(pkg.ItemID))
            commodityPackage = byItemId[pkg.ItemID];

        var banners = new List<string>();
        if (commodityPackage.termStart > 0 || commodityPackage.termEnd != null)
        {
            string term = "< 판매기간 :";
            if (commodityPackage.termStart > 0)
                term += string.Format(" {0}년 {1}월 {2}일",
                    commodityPackage.termStart / 1000000,
                    (commodityPackage.termStart / 10000) % 100,
                    (commodityPackage.termStart / 100) % 100);

            if (commodityPackage.termStart > 0 && commodityPackage.termEnd != null)
                term += "\n~";
            else
                term += " ~";

            if (commodityPackage.termEnd != null)
            {
                var parts = commodityPackage.termEnd.Split('/');
                int termEndDate = Convert.ToInt32(parts[0]);
                int termEndTime = Convert.ToInt32(parts[1]);
                term += string.Format(" {0}년 {1}월 {2}일 {3}시 {4}분 {5}초",
                    termEndDate / 10000,
                    (termEndDate / 100) % 100,
                    termEndDate % 100,
                    termEndTime / 10000,
                    (termEndTime / 100) % 100,
                    termEndTime % 100);
            }
            term += " >";
            banners.Add($"#$r{term}#");
        }
        if (commodityPackage.LimitMax > 0)
        {
            string limit;
            switch (commodityPackage.LimitMax)
            {
                case 1: limit = "메이플 ID"; break;
                case 2: limit = "월드"; break;
                case 3: limit = "넥슨 ID"; break;
                default: limit = commodityPackage.LimitMax.ToString(); break;
            }
            banners.Add($"#$r< {limit} 당 구매 제한 >#");
        }
        else if (commodityPackage.Limit > 0)
        {
            string limit = null;
            switch (commodityPackage.Limit)
            {
                case 2: break;
                case 3: limit = "넥슨 ID"; break;
                case 4: limit = "캐릭터"; break;
                default: limit = commodityPackage.Limit.ToString(); break;
            }
            if (!string.IsNullOrEmpty(limit))
                banners.Add($"#$r< {limit} 한정판매 >#");
        }

        var desc = pkg.desc;
        if (desc != null && desc.Length > 0)
            desc += "\n";
        else
            desc = "";
        if (pkg.onlyCash == 0)
        {
            var bonus = onlyCashTrade ? "(보너스 아이템 포함)" : "(보너스 아이템 제외)";
            desc += ani22
                ? $"#$r넥슨캐시로 구매 시 사용 전 타인과 1회 교환 가능 {bonus}#"
                : $"#넥슨캐시로 구매하면 사용 전 1회에 한해 타인과 교환 할 수 있습니다. {bonus}#";
        }
        else
        {
            desc += ani22
                ? "#$r넥슨캐시로만 구매 가능#"
                : "#넥슨캐시로만 구매할 수 있습니다.#";
            if (onlyCashTrade)
            {
                desc += ani22
                    ? $"\n#$r넥슨캐시로 구매 시 사용 전 타인과 1회 교환 가능 (보너스 아이템 포함)#"
                    : $"\n#넥슨캐시로 구매하면 사용 전 1회에 한해 타인과 교환 할 수 있습니다. (보너스 아이템 포함)#";
            }
        }

        int totalPrice = 0, totalOriginalPrice = 0;
        var items = new List<object>();

        foreach (int sn in pkg.SN)
        {
            var commodity = bySn[sn];
            string name;
            if (linker != null)
            {
                StringResult sr;
                if (linker.StringEqp.TryGetValue(commodity.ItemId, out sr))
                    name = sr.Name;
                else if (linker.StringItem.TryGetValue(commodity.ItemId, out sr))
                    name = sr.Name;
                else
                    name = "(null)";
            }
            else
            {
                name = "(null)";
            }
            name ??= "(null)";

            string info = "";
            if (commodity.Bonus == 0)
            {
                if (commodity.Count > 1)
                    info += commodity.Count + "개 ";
                if (commodity.originalPrice == 0)
                {
                    foreach (var commodity2 in bySn.Values)
                    {
                        if (commodity2.ItemId == commodity.ItemId
                            && commodity2.Count == commodity.Count
                            && commodity2.Period == commodity.Period
                            && commodity2.gameWorld == commodity.gameWorld
                            && commodity2.Price > commodity.originalPrice)
                            commodity.originalPrice = commodity2.Price;
                    }
                    if (commodity.originalPrice == commodity.Price)
                        commodity.originalPrice = 0;
                }
                if (commodity.originalPrice > 0 && commodity.Price < commodity.originalPrice)
                {
                    info += commodity.originalPrice + "캐시      ";
                    totalOriginalPrice += commodity.originalPrice;
                }
                else
                {
                    totalOriginalPrice += commodity.Price;
                }
                info += commodity.Price + "캐시";
                totalPrice += commodity.Price;
            }
            else
            {
                info += commodity.Count + "개 ";
                if (commodity.originalPrice > 0)
                {
                    info += commodity.originalPrice + "캐시";
                    totalOriginalPrice += commodity.originalPrice;
                }
                else
                {
                    info += commodity.Price + "캐시";
                    totalOriginalPrice += commodity.Price;
                }
            }

            string time = commodity.Period > 0 ? commodity.Period + "일동안 사용 가능" : null;
            string discount = null;
            if (commodity.Bonus == 0 && commodity.originalPrice > 0 && commodity.Price < commodity.originalPrice)
                discount = "-" + (int)(100 - 100.0 * commodity.Price / commodity.originalPrice) + "%";

            string displayName = time == null
                ? name.TrimEnd(Environment.NewLine.ToCharArray())
                : name.Replace(Environment.NewLine, "");

            items.Add(new
            {
                SN = sn,
                name,
                display_name = displayName,
                info,
                time,
                discount,
            });
        }

        string totalText;
        string totalDiscount = null;
        if (totalOriginalPrice == totalPrice)
        {
            totalText = totalPrice + "캐시";
        }
        else
        {
            totalText = totalOriginalPrice + "캐시     " + totalPrice + "캐시";
            totalDiscount = "-" + (int)(100 - 100.0 * totalPrice / totalOriginalPrice) + "%";
        }

        return new
        {
            ItemID = pkg.ItemID,
            title = pkg.name ?? "",
            banners,
            description = desc,
            items,
            total = new
            {
                original_price = totalOriginalPrice,
                price = totalPrice,
                discount = totalDiscount,
                text = totalText,
            },
        };
    }
}
