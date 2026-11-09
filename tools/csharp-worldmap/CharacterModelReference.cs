using System.Globalization;
using System.Text;
using System.Text.Json;
using WzComparerR2.WzLib;
using CharaSim = WzComparerR2.CharaSim;

// `Character` / `CharacterStatus` / `CharaEquip` 오라클.
//
// - `charstatus <input.json>`: 합성 `Gear`/`SetItem` 으로 `Character.UpdateProps`,
//   `ChangeGear`, `CheckGearEnabled`, `CalcAttack`, `ExpToNextLevel` 전 필드를 덤프.
// - `charequip <input.json>`: 슬롯 매핑/빈 슬롯/추가/교체 규칙 전수.
// - `character <input.json> <dataRoot>`: 실제 WZ 장비를 읽어 같은 시나리오를 실행.
static class CharacterModelReference
{
    static string Hex(long bits) => ((ulong)bits).ToString(CultureInfo.InvariantCulture);

    static CharaSim.GearState ParseState(string text, CharaSim.GearState fallback)
    {
        if (string.IsNullOrEmpty(text)) return fallback;
        return text switch
        {
            "itemList" => CharaSim.GearState.itemList,
            "enable" => CharaSim.GearState.enable,
            "disable" => CharaSim.GearState.disable,
            _ => fallback,
        };
    }

    static int GearTypeOf(JsonElement spec)
    {
        if (spec.TryGetProperty("type", out var t)) return t.GetInt32();
        return (int)CharaSim.Gear.GetGearType(spec.GetProperty("id").GetInt32());
    }

    static CharaSim.Gear BuildGear(JsonElement spec)
    {
        var gear = new CharaSim.Gear();
        gear.ItemID = spec.GetProperty("id").GetInt32();
        gear.type = (CharaSim.GearType)GearTypeOf(spec);
        gear.State = ParseState(
            spec.TryGetProperty("state", out var st) ? st.GetString() : null,
            CharaSim.GearState.itemList);
        if (spec.TryGetProperty("props", out var props))
        {
            foreach (var p in props.EnumerateArray())
            {
                gear.Props[(CharaSim.GearPropType)p[0].GetInt32()] = p[1].GetInt32();
            }
        }
        if (spec.TryGetProperty("options", out var options))
        {
            int i = 0;
            foreach (var option in options.EnumerateArray())
            {
                if (i >= 3) break;
                if (option.ValueKind != JsonValueKind.Null)
                {
                    var potential = new CharaSim.Potential
                    {
                        code = option.GetProperty("code").GetInt32(),
                        optionType = option.TryGetProperty("option_type", out var ot)
                            ? ot.GetInt32() : 0,
                        reqLevel = option.TryGetProperty("req_level", out var rl)
                            ? rl.GetInt32() : 0,
                        weight = option.TryGetProperty("weight", out var w)
                            ? w.GetInt32() : 0,
                    };
                    if (option.TryGetProperty("props", out var pprops))
                    {
                        foreach (var p in pprops.EnumerateArray())
                        {
                            potential.props[(CharaSim.GearPropType)p[0].GetInt32()] = p[1].GetInt32();
                        }
                    }
                    gear.Options[i] = potential;
                }
                i++;
            }
        }
        if (spec.TryGetProperty("additions", out var additions))
        {
            foreach (var a in additions.EnumerateArray())
            {
                var addition = new CharaSim.Addition
                {
                    Type = (CharaSim.AdditionType)a.GetProperty("type").GetInt32(),
                    ConType = (CharaSim.GearPropType)a.GetProperty("con_type").GetInt32(),
                };
                foreach (var v in a.GetProperty("con_value").EnumerateArray())
                    addition.ConValue.Add(v.GetInt32());
                if (a.TryGetProperty("props", out var aprops))
                {
                    foreach (var p in aprops.EnumerateObject())
                        addition.Props[p.Name] = p.Value.GetString();
                }
                gear.Additions.Add(addition);
            }
        }
        return gear;
    }

    static List<CharaSim.SetItem> BuildSetItems(JsonElement root)
    {
        var list = new List<CharaSim.SetItem>();
        if (!root.TryGetProperty("set_items", out var sets)) return list;
        foreach (var spec in sets.EnumerateArray())
        {
            var set = new CharaSim.SetItem
            {
                SetItemID = spec.GetProperty("id").GetInt32(),
            };
            var ids = new List<int>();
            foreach (var id in spec.GetProperty("items").EnumerateArray()) ids.Add(id.GetInt32());
            set.ItemIDs.Add(1, new CharaSim.SetItemIDPart(ids));
            foreach (var e in spec.GetProperty("effects").EnumerateArray())
            {
                var effect = new CharaSim.SetItemEffect();
                foreach (var p in e.GetProperty("props").EnumerateObject())
                {
                    if (p.Name == "Option")
                    {
                        var potens = new List<CharaSim.Potential>();
                        foreach (var opt in p.Value.EnumerateArray())
                        {
                            var potential = new CharaSim.Potential
                            {
                                code = opt.GetProperty("code").GetInt32(),
                            };
                            foreach (var pp in opt.GetProperty("props").EnumerateArray())
                            {
                                potential.props[(CharaSim.GearPropType)pp[0].GetInt32()] =
                                    pp[1].GetInt32();
                            }
                            potens.Add(potential);
                        }
                        effect.Props[CharaSim.GearPropType.Option] = potens;
                    }
                    else
                    {
                        var type = (CharaSim.GearPropType)Enum.Parse(
                            typeof(CharaSim.GearPropType), p.Name);
                        effect.Props[type] = p.Value.GetInt32();
                    }
                }
                set.Effects[e.GetProperty("count").GetInt32()] = effect;
            }
            list.Add(set);
        }
        return list;
    }

    static void ApplyBase(CharaRef.CharacterStatus status, JsonElement root)
    {
        if (!root.TryGetProperty("base", out var b)) return;
        var map = new Dictionary<string, Action<int>>(StringComparer.Ordinal)
        {
            ["max_hp"] = v => status.MaxHP.BaseVal = v,
            ["max_mp"] = v => status.MaxMP.BaseVal = v,
            ["str"] = v => status.Strength.BaseVal = v,
            ["dex"] = v => status.Dexterity.BaseVal = v,
            ["int"] = v => status.Intelligence.BaseVal = v,
            ["luk"] = v => status.Luck.BaseVal = v,
            ["crit"] = v => status.CriticalRate.BaseVal = v,
            ["speed"] = v => status.MoveSpeed.BaseVal = v,
            ["jump"] = v => status.Jump.BaseVal = v,
            ["crit_dam"] = v => status.CriticalDamage.BaseVal = v,
            ["pad"] = v => status.PADamage.BaseVal = v,
            ["mad"] = v => status.MADamage.BaseVal = v,
            ["pdd"] = v => status.PDDamage.BaseVal = v,
            ["mdd"] = v => status.MDDamage.BaseVal = v,
            ["pacc"] = v => status.PAccurate.BaseVal = v,
            ["macc"] = v => status.MAccurate.BaseVal = v,
            ["peva"] = v => status.PEvasion.BaseVal = v,
            ["meva"] = v => status.MEvasion.BaseVal = v,
            ["mastery"] = v => status.Mastery.BaseVal = v,
            ["dam_r"] = v => status.DamageRate.BaseVal = v,
            ["boss_dam_r"] = v => status.BossDamageRate.BaseVal = v,
            ["final_dam_r"] = v => status.FinalDamageRate.BaseVal = v,
            ["ignore_mob_def_r"] = v => status.IgnoreMobDefenceRate.BaseVal = v,
            ["status_res"] = v => status.StatusResistance.BaseVal = v,
            ["knockback_res"] = v => status.KnockbackResistance.BaseVal = v,
        };
        foreach (var p in b.EnumerateObject())
        {
            if (map.TryGetValue(p.Name, out var setter)) setter(p.Value.GetInt32());
        }
    }

    static object PropJson(CharaRef.CharaProp prop) => new
    {
        @base = prop.BaseVal,
        gear = prop.GearAdd,
        buff = prop.BuffAdd,
        ebuff = prop.EBuffAdd,
        rate = prop.Rate,
        abuff_rate = prop.ABuffRate,
        pbuff_rate = prop.PBuffRate,
        total_max = prop.TotalMax,
        smart = prop.Smart,
        sum = prop.GetSum(),
        gear_req_sum = prop.GetGearReqSum(),
        text = prop.ToString(),
    };

    static object StatusJson(CharaRef.CharacterStatus s) => new
    {
        job = s.Job,
        level = s.Level,
        hp = s.HP,
        mp = s.MP,
        exp = s.Exp,
        exptnl = s.Exptnl,
        pop = s.Pop,
        ap = s.Ap,
        props = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["max_hp"] = PropJson(s.MaxHP),
            ["max_mp"] = PropJson(s.MaxMP),
            ["strength"] = PropJson(s.Strength),
            ["dexterity"] = PropJson(s.Dexterity),
            ["intelligence"] = PropJson(s.Intelligence),
            ["luck"] = PropJson(s.Luck),
            ["pa_damage"] = PropJson(s.PADamage),
            ["ma_damage"] = PropJson(s.MADamage),
            ["pd_damage"] = PropJson(s.PDDamage),
            ["md_damage"] = PropJson(s.MDDamage),
            ["p_accurate"] = PropJson(s.PAccurate),
            ["m_accurate"] = PropJson(s.MAccurate),
            ["p_evasion"] = PropJson(s.PEvasion),
            ["m_evasion"] = PropJson(s.MEvasion),
            ["critical_rate"] = PropJson(s.CriticalRate),
            ["move_speed"] = PropJson(s.MoveSpeed),
            ["jump"] = PropJson(s.Jump),
            ["critical_damage"] = PropJson(s.CriticalDamage),
            ["mastery"] = PropJson(s.Mastery),
            ["damage_rate"] = PropJson(s.DamageRate),
            ["boss_damage_rate"] = PropJson(s.BossDamageRate),
            ["final_damage_rate"] = PropJson(s.FinalDamageRate),
            ["ignore_mob_defence_rate"] = PropJson(s.IgnoreMobDefenceRate),
            ["status_resistance"] = PropJson(s.StatusResistance),
            ["knockback_resistance"] = PropJson(s.KnockbackResistance),
        },
    };

    static object GearSlotJson(CharaSim.Gear gear) => new
    {
        item = gear.ItemID,
        type = (int)gear.type,
        state = (int)gear.State,
        state_name = gear.State.ToString(),
    };

    static object EquipJson(CharaRef.Character ch) => new
    {
        gear_slots = ch.Equip.GearSlots.Select((g, i) =>
            g == null ? null : new { slot = i, item = g.ItemID, type = (int)g.type, state = (int)g.State })
            .Where(x => x != null).ToList(),
        cash_slots = ch.Equip.CashGearSlots.Select((g, i) =>
            g == null ? null : new { slot = i, item = g.ItemID, type = (int)g.type, state = (int)g.State })
            .Where(x => x != null).ToList(),
    };

    static object InventoryJson(CharaRef.Character ch) => ch.ItemSlots[0]
        .Select((g, i) => g == null ? null : new { slot = i, item = g.ItemID, state = (int)((CharaSim.Gear)g).State })
        .Where(x => x != null).ToList();

    static object SetItemsJson(List<CharaSim.SetItem> sets) => sets.Select(set => new
    {
        id = set.SetItemID,
        current_count = set.currentCount,
        enabled_ids = set.ItemIDs.Parts
            .SelectMany(p => p.Value.ItemIDs.Where(kv => kv.Value).Select(kv => kv.Key))
            .OrderBy(x => x).ToList(),
        effects = set.Effects.Select(kv => new { count = kv.Key, enabled = kv.Value.Enabled })
            .OrderBy(x => x.count).ToList(),
    }).ToList();

    static object RunScenario(JsonElement sc, string dataRoot, Dictionary<string, CharaSim.Gear> extraGears)
    {
        if (dataRoot != null) realCache.Clear();
        CharaRef.Character.Version =
            (CharaRef.FormulaVersion)sc.GetProperty("version").GetInt32();
        var ch = new CharaRef.Character();
        ch.Status.Job = sc.TryGetProperty("job", out var job) ? job.GetInt32() : 0;
        ch.Status.Level = sc.TryGetProperty("level", out var level) ? level.GetInt32() : 1;
        ApplyBase(ch.Status, sc);
        if (sc.TryGetProperty("hp", out var hp) && hp.ValueKind != JsonValueKind.Null)
            ch.Status.HP = hp.GetInt32();
        if (sc.TryGetProperty("mp", out var mp) && mp.ValueKind != JsonValueKind.Null)
            ch.Status.MP = mp.GetInt32();
        if (sc.TryGetProperty("exp", out var exp) && exp.ValueKind != JsonValueKind.Null)
            ch.Status.Exp = exp.GetInt64();
        if (sc.TryGetProperty("pop", out var pop)) ch.Status.Pop = pop.GetInt32();
        if (sc.TryGetProperty("ap", out var ap)) ch.Status.Ap = ap.GetInt32();

        var sets = new List<CharaSim.SetItem>();
        if (dataRoot == null)
        {
            sets = BuildSetItems(sc);
        }
        else if (sc.TryGetProperty("load_set_items", out var lsi) && lsi.GetBoolean())
        {
            sets = LoadRealSetItems(dataRoot);
        }

        CharaSim.CharaSimLoader.LoadedSetItems.Clear();
        foreach (var set in sets) CharaSim.CharaSimLoader.LoadedSetItems[set.SetItemID] = set;

        var gears = new List<CharaSim.Gear>();
        if (sc.TryGetProperty("gears", out var gearSpecs))
        {
            foreach (var spec in gearSpecs.EnumerateArray())
            {
                if (spec.TryGetProperty("key", out var key))
                {
                    gears.Add(extraGears[key.GetString()]);
                }
                else if (dataRoot != null && spec.TryGetProperty("file", out var file))
                {
                    gears.Add(LoadRealGear(dataRoot, file.GetString(),
                        spec.GetProperty("image").GetString()));
                }
                else
                {
                    gears.Add(BuildGear(spec));
                }
            }
        }
        if (sc.TryGetProperty("inventory", out var inventory))
        {
            foreach (var entry in inventory.EnumerateArray())
            {
                ch.ItemSlots[0][entry.GetProperty("slot").GetInt32()] =
                    gears[entry.GetProperty("gear").GetInt32()];
            }
        }
        if (sc.TryGetProperty("equip", out var equip))
        {
            foreach (var entry in equip.EnumerateArray())
            {
                var gear = gears[entry.GetProperty("gear").GetInt32()];
                gear.State = ParseState(
                    entry.TryGetProperty("state", out var st) ? st.GetString() : null,
                    CharaSim.GearState.enable);
                var cash = entry.TryGetProperty("cash", out var c) && c.GetBoolean();
                var tab = cash ? ch.Equip.CashGearSlots : ch.Equip.GearSlots;
                tab[entry.GetProperty("slot").GetInt32()] = gear;
            }
        }

        ch.UpdateProps();
        var results = new List<object>();
        if (sc.TryGetProperty("actions", out var actions))
        {
            foreach (var action in actions.EnumerateArray())
            {
                string kind = action.GetProperty("kind").GetString();
                try
                {
                    switch (kind)
                    {
                        case "change_gear":
                            {
                                int idx = action.GetProperty("item").GetInt32();
                                var gear = (CharaSim.Gear)ch.ItemSlots[0][idx];
                                if (gear == null)
                                {
                                    results.Add(new { action = kind, item = idx, result = "null_slot" });
                                }
                                else
                                {
                                    ch.ChangeGear(gear);
                                    results.Add(new { action = kind, item = idx, result = "ok" });
                                }
                            }
                            break;
                        case "remove_gear":
                            {
                                int slot = action.GetProperty("slot").GetInt32();
                                bool cash = action.TryGetProperty("cash", out var c)
                                    && c.GetBoolean();
                                var tab = cash ? ch.Equip.CashGearSlots : ch.Equip.GearSlots;
                                tab[slot] = null;
                                results.Add(new { action = kind, slot, result = "ok" });
                            }
                            break;
                        case "check_enabled":
                            results.Add(new
                            {
                                action = kind,
                                changed = ch.CheckGearEnabled(),
                            });
                            break;
                        case "set_level":
                            ch.Status.Level = action.GetProperty("level").GetInt32();
                            results.Add(new { action = kind, level = ch.Status.Level });
                            break;
                        case "set_job":
                            ch.Status.Job = action.GetProperty("job").GetInt32();
                            results.Add(new { action = kind, job = ch.Status.Job });
                            break;
                        case "set_pop":
                            ch.Status.Pop = action.GetProperty("pop").GetInt32();
                            results.Add(new { action = kind, pop = ch.Status.Pop });
                            break;
                        case "update_props":
                            ch.UpdateProps();
                            results.Add(new { action = kind, result = "ok" });
                            break;
                        default:
                            results.Add(new { action = kind, result = "unknown" });
                            break;
                    }
                }
                catch (Exception ex)
                {
                    results.Add(new
                    {
                        action = kind,
                        result = "exception",
                        type = ex.GetType().Name,
                        message = ex.Message,
                    });
                }
            }
        }

        ch.UpdateProps();
        ch.CalcAttack(out double max, out double min, out int sign);
        return new
        {
            name = sc.GetProperty("name").GetString(),
            version = (int)CharaRef.Character.Version,
            status = StatusJson(ch.Status),
            attack = new
            {
                max_bits = Hex(BitConverter.DoubleToInt64Bits(max)),
                min_bits = Hex(BitConverter.DoubleToInt64Bits(min)),
                sign,
            },
            equip = EquipJson(ch),
            inventory = InventoryJson(ch),
            set_items = SetItemsJson(sets),
            action_results = results,
        };
    }

    // ── 실제 WZ 장비 로딩 ─────────────────────────────────────────
    static Dictionary<string, CharaSim.Gear> realCache = new();
    static GearModelReference.Deps realDeps;

    static CharaSim.Gear LoadRealGear(string dataRoot, string file, string image)
    {
        string key = file + "|" + image;
        if (realCache.TryGetValue(key, out var cached)) return cached;
        realDeps ??= new GearModelReference.Deps(dataRoot);
        var path = Path.IsPathRooted(file) ? file : Path.Combine(dataRoot, file);
        Wz_Node imageNode = null;
        foreach (var (name, node) in GearModelReference.Images(path))
        {
            if (name == image || name + ".img" == image || name == image + ".img")
            {
                imageNode = node;
                break;
            }
        }
        if (imageNode == null)
            throw new Exception($"image not found: {file}|{image}");
        var gear = GearModelReference.ParseWithoutIcons(imageNode, realDeps);
        realCache[key] = gear;
        return gear;
    }

    static List<CharaSim.SetItem> LoadRealSetItems(string dataRoot)
    {
        var list = new List<CharaSim.SetItem>();
        Wz_Node setNode = null;
        foreach (var path in Directory.EnumerateFiles(Path.Combine(dataRoot, "Etc"), "Etc_*.wz")
                     .OrderBy(p => p, StringComparer.Ordinal))
        {
            var st = new Wz_Structure();
            st.Load(path);
            setNode = FindImage(st, "SetItemInfo.img");
            if (setNode != null) break;
        }
        if (setNode == null) return list;
        Wz_Node optionNode = null;
        var itemPath = Path.Combine(dataRoot, "Item", "Item_000.wz");
        if (File.Exists(itemPath))
        {
            var st = new Wz_Structure();
            st.Load(itemPath);
            optionNode = FindImage(st, "ItemOption.img");
        }
        foreach (Wz_Node node in setNode.Nodes)
        {
            if (!int.TryParse(node.Text, out _)) continue;
            var set = CharaSim.SetItem.CreateFromNode(node, optionNode);
            if (set != null) list.Add(set);
        }
        return list;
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

    // ── 모드 ──────────────────────────────────────────────────────
    public static void Run(string[] args)
    {
        var text = File.ReadAllText(args[1]);
        var root = JsonDocument.Parse(text).RootElement;
        if (args[0] == "charstatus") CharStatus(root);
        else if (args[0] == "charequip") CharaEquip(root);
        else if (args[0] == "character") CharStatus(root, args.Length > 2 ? args[2] : null);
    }

    static void CharStatus(JsonElement root, string dataRoot = null)
    {
        var scenarios = new List<object>();
        var extra = new Dictionary<string, CharaSim.Gear>(StringComparer.Ordinal);
        foreach (var sc in root.GetProperty("scenarios").EnumerateArray())
        {
            scenarios.Add(RunScenario(sc, dataRoot, extra));
        }

        var attackCases = new List<object>();
        if (root.TryGetProperty("calc_attack_cases", out var cases))
        {
            foreach (var c in cases.EnumerateArray())
            {
                var value = CharaRef.Character.CalcAttack(
                    c[0].GetInt32(), c[1].GetInt32(), c[2].GetInt32(), c[3].GetInt32(),
                    c[4].GetInt32(), c[5].GetInt32(),
                    (CharaSim.GearType)c[6].GetInt32(),
                    (CharaRef.FormulaVersion)c[7].GetInt32());
                attackCases.Add(new
                {
                    input = c.EnumerateArray().Select(x => x.GetInt32()).ToList(),
                    bits = Hex(BitConverter.DoubleToInt64Bits(value)),
                });
            }
        }

        var expCases = new List<object>();
        if (root.TryGetProperty("exp_range", out var range))
        {
            int from = range[0].GetInt32(), to = range[1].GetInt32();
            for (int level = from; level <= to; level++)
                expCases.Add(new { level, value = CharaRef.Character.ExpToNextLevel(level) });
        }

        var jobCases = new List<object>();
        if (root.TryGetProperty("check_job_req_cases", out var jc))
        {
            foreach (var c in jc.EnumerateArray())
            {
                jobCases.Add(new
                {
                    job = c[0].GetInt32(),
                    @base = c[1].GetInt32(),
                    result = CharaRef.Character.CheckJobReq(c[0].GetInt32(), c[1].GetInt32()),
                });
            }
        }

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            scenarios,
            calc_attack_cases = attackCases,
            exp_cases = expCases,
            check_job_req_cases = jobCases,
        }));
    }

    static CharaSim.Gear BuildSlotGear(JsonElement spec)
    {
        if (spec.ValueKind == JsonValueKind.Null) return null;
        return BuildGear(spec);
    }

    static void CharaEquip(JsonElement root)
    {
        var slotResults = new List<object>();
        int from = root.GetProperty("type_range")[0].GetInt32();
        int to = root.GetProperty("type_range")[1].GetInt32();
        var types = new List<int>();
        for (int t = from; t <= to; t++) types.Add(t);
        foreach (var t in root.GetProperty("extra_types").EnumerateArray()) types.Add(t.GetInt32());
        var indices = root.GetProperty("indices").EnumerateArray()
            .Select(x => x.GetInt32()).ToList();
        var equip = new CharaRef.CharaEquip();
        foreach (var t in types)
        {
            foreach (var i in indices)
                slotResults.Add(new[] { t, i, equip.GetGearSlot((CharaSim.GearType)t, i) });
        }

        var emptyResults = new List<object>();
        if (root.TryGetProperty("empty_cases", out var emptyCases))
        {
            foreach (var c in emptyCases.EnumerateArray())
            {
                var eq = new CharaRef.CharaEquip();
                if (c.TryGetProperty("initial", out var initial))
                {
                    foreach (var entry in initial.EnumerateArray())
                    {
                        var gear = BuildSlotGear(entry.GetProperty("gear"));
                        bool cash = entry.TryGetProperty("cash", out var cc) && cc.GetBoolean();
                        var tab = cash ? eq.CashGearSlots : eq.GearSlots;
                        tab[entry.GetProperty("slot").GetInt32()] = gear;
                    }
                }
                int type = c.GetProperty("type").GetInt32();
                bool cashFlag = c.TryGetProperty("cash", out var c2) && c2.GetBoolean();
                emptyResults.Add(new
                {
                    type,
                    cash = cashFlag,
                    index = eq.GetEmptySlotIndex((CharaSim.GearType)type, cashFlag),
                });
            }
        }

        var addResults = new List<object>();
        if (root.TryGetProperty("add_cases", out var addCases))
        {
            foreach (var c in addCases.EnumerateArray())
            {
                var eq = new CharaRef.CharaEquip();
                if (c.TryGetProperty("initial", out var initial))
                {
                    foreach (var entry in initial.EnumerateArray())
                    {
                        var gear = BuildSlotGear(entry.GetProperty("gear"));
                        bool cash = entry.TryGetProperty("cash", out var cc) && cc.GetBoolean();
                        var tab = cash ? eq.CashGearSlots : eq.GearSlots;
                        tab[entry.GetProperty("slot").GetInt32()] = gear;
                    }
                }
                var newGear = BuildSlotGear(c.GetProperty("gear"));
                int index = c.GetProperty("index").GetInt32();
                try
                {
                    bool ok = eq.AddGear(newGear, index, out CharaSim.Gear[] removed);
                    addResults.Add(new
                    {
                        name = c.GetProperty("name").GetString(),
                        ok,
                        error = (string)null,
                        removed = removed.Select(g => new
                        {
                            item = g.ItemID,
                            type = (int)g.type,
                            state = (int)g.State,
                        }).ToList(),
                        gear_slots = eq.GearSlots.Select((g, i) =>
                            g == null ? null : new { slot = i, item = g.ItemID, type = (int)g.type, state = (int)g.State })
                            .Where(x => x != null).ToList(),
                        cash_slots = eq.CashGearSlots.Select((g, i) =>
                            g == null ? null : new { slot = i, item = g.ItemID, type = (int)g.type, state = (int)g.State })
                            .Where(x => x != null).ToList(),
                    });
                }
                catch (Exception ex)
                {
                    addResults.Add(new
                    {
                        name = c.GetProperty("name").GetString(),
                        ok = false,
                        error = ex.GetType().Name,
                        removed = new List<object>(),
                        gear_slots = new List<object>(),
                        cash_slots = new List<object>(),
                    });
                }
            }
        }

        Console.WriteLine(JsonSerializer.Serialize(new
        {
            slot_results = slotResults,
            empty_cases = emptyResults,
            add_cases = addResults,
        }));
    }
}
