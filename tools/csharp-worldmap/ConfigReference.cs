// WzComparerR2 Config 계층의 macOS 검증용 참조 구현.
//
// 원본은 WzComparerR2.Common/Config/*.cs 와 WzComparerR2/Config/*.cs 에 있다.
// 이 파일은 그 소스에서 **WinForms / DevComponents 의존성만 제거**하고
// 나머지(섹션명, ConfigurationProperty 이름, 기본값, 타입, 컬렉션 형태,
// OnDeserializeUnrecognizedElement)를 그대로 옮긴 것이다.
//
// 왜 복사했나: 원본 WzComparerR2.dll 의 Config 타입은 DevComponents.DotNetBar2
// (WinForms 전용) 와 System.Windows.Forms 를 요구하므로 macOS .NET 10 에서
// 타입 로딩 자체가 불가능하다. 반면 System.Configuration 의 직렬화 규칙은
// macOS 에서 정상 동작하므로(검증됨), 값 모델만 이식해 실제
// ConfigurationManager 로 저장/재로드하여 파리티를 검증한다.
//
// 원본과 다른 점(모두 값 모델에만 영향, 직렬화 형태는 동일):
// - DevComponents.DotNetBar.eStyle → EStyle (멤버 이름 15개 동일, 순서 동일)
// - System.Windows.Forms 상태는 값 모델(int/string)만 유지
// - ConfigManager 의 Application.StartupPath 경로 계산은 하네스가 경로를 받는다
// - ConfigSectionBase<T>.Default / ConfigManager.RegisterAllSection 의
//   호출 어셈블리 탐색은 하네스 어셈블리로 고정한다

using System.ComponentModel;
using System.Configuration;
using System.Drawing;
using System.Reflection;
using System.Globalization;
using System.Xml;

namespace WzComparerR2Harness.Config
{
    // ── 원본 Common/Config 어휘 ─────────────────────────────────────────
    public sealed class SectionNameAttribute : Attribute
    {
        public SectionNameAttribute(string sectionName) => Name = sectionName;
        public string Name { get; set; }
    }

    public class ConfigItem<T> : ConfigurationElement
    {
        [ConfigurationProperty("value", IsRequired = true)]
        public T Value
        {
            get { return (T)this["value"]; }
            set { this["value"] = value; }
        }

        public static implicit operator T(ConfigItem<T> item) => item.Value;
        public static implicit operator ConfigItem<T>(T item) => new ConfigItem<T> { Value = item };
        public override string ToString() => "ConfigItem [" + Value + "]";
    }

    public class ConfigArrayList<T> : ConfigurationElementCollection, IEnumerable<T>
    {
        public T this[int index]
        {
            get { return ((ItemElement)BaseGet(index)).Value; }
            set
            {
                BaseRemoveAt(index);
                BaseAdd(index, new ItemElement { Value = value });
            }
        }

        public void Add(T item) => BaseAdd(new ItemElement { Value = item }, false);
        public void Insert(int index, T item) => BaseAdd(index, new ItemElement { Value = item });
        public void RemoveAt(int index) => BaseRemoveAt(index);

        public bool Remove(T item)
        {
            int index = IndexOf(item);
            if (index > -1)
            {
                BaseRemoveAt(index);
                return true;
            }
            return false;
        }

        public int IndexOf(T item)
        {
            var elem = this.OfType<ItemElement>().FirstOrDefault(e => object.Equals(e.Value, item));
            return elem == null ? -1 : BaseIndexOf(elem);
        }

        public void Clear() => BaseClear();

        // 하네스 전용 접근자(원본 API 변경 아님): 해시를 고정해 결정적 fixture 를 만든다.
        public int Count => base.Count;
        public ItemElement GetItem(int index) => (ItemElement)BaseGet(index);

        protected override ConfigurationElement CreateNewElement() => new ItemElement();
        protected override object GetElementKey(ConfigurationElement element) => element;
        public new IEnumerator<T> GetEnumerator() => this.OfType<ItemElement>().Select(e => e.Value).GetEnumerator();

        protected override string ElementName => "item";

        public class ItemElement : ConfigurationElement
        {
            public ItemElement() => Hash = Guid.NewGuid();

            [ConfigurationProperty("hash", IsRequired = true)]
            public Guid Hash
            {
                get { return (Guid)this["hash"]; }
                set { this["hash"] = value; }
            }

            [ConfigurationProperty("value", IsRequired = true)]
            public T Value
            {
                get { return (T)this["value"]; }
                set { this["value"] = value; }
            }

            public override string ToString() => Convert.ToString(Value, CultureInfo.InvariantCulture);
        }
    }

    public class ConfigItemCollectionBase<T> : ConfigurationElementCollection
        where T : ConfigurationElement, new()
    {
        public T this[int index]
        {
            get { return (T)BaseGet(index); }
            set
            {
                BaseRemoveAt(index);
                BaseAdd(index, value);
            }
        }

        public void Add(T item) => BaseAdd(item, false);
        public void Insert(int index, T item) => BaseAdd(index, item);
        public void RemoveAt(int index) => BaseRemoveAt(index);

        public void Remove(T item)
        {
            int index = BaseIndexOf(item);
            if (index > -1) BaseRemoveAt(index);
        }

        public void Clear() => BaseClear();
        protected override ConfigurationElement CreateNewElement() => new T();
        protected override object GetElementKey(ConfigurationElement element) => element;
    }

    public abstract class ConfigSectionBase<T> : ConfigurationSection
        where T : ConfigSectionBase<T>, new()
    {
        public static T Default => ConfigManager.ConfigFile.GetSection(ConfigManager.GetSectionName(typeof(T))) as T;
    }

    public static class ConfigManager
    {
        private static Configuration _configFile;
        private static string _path;

        public static string ConfigFileName => _path;

        public static Configuration ConfigFile
        {
            get { return _configFile ??= Open(_path); }
        }

        public static void SetPath(string path)
        {
            _path = path;
            _configFile = null;
        }

        public static Configuration Open(string path)
        {
            return ConfigurationManager.OpenMappedMachineConfiguration(
                new ConfigurationFileMap { MachineConfigFilename = path });
        }

        public static void Reload() => _configFile = Open(_path);

        public static void Save() => _configFile?.Save(ConfigurationSaveMode.Full);

        public static bool RegisterSection(Type type)
        {
            string secName = GetSectionName(type);
            if (ConfigFile.GetSection(secName) == null)
            {
                ConfigFile.Sections.Add(secName, (ConfigurationSection)Activator.CreateInstance(type));
                return true;
            }
            return false;
        }

        public static void RegisterAllSection(Assembly assembly)
        {
            var secTypes = assembly.GetExportedTypes().Where(type =>
            {
                var baseType = type.BaseType;
                return baseType != null && baseType.IsGenericType
                    && baseType.GetGenericTypeDefinition() == typeof(ConfigSectionBase<>);
            });
            bool needSave = false;
            foreach (var type in secTypes)
                needSave |= RegisterSection(type);
            if (needSave) Save();
        }

        public static string GetSectionName(Type type)
        {
            var attr = type.GetCustomAttributes(typeof(SectionNameAttribute), false)
                .OfType<SectionNameAttribute>()
                .Select(a => a.Name)
                .FirstOrDefault(n => !string.IsNullOrEmpty(n));
            return attr ?? type.Name;
        }
    }

    // ── DevComponents.DotNetBar.eStyle 대체 (멤버 이름/순서 동일) ────────
    public enum EStyle
    {
        Office2007Blue = 0,
        Office2007Silver,
        Office2007Black,
        Office2007VistaGlass,
        Office2010Silver,
        Office2010Blue,
        Office2010Black,
        Windows7Blue,
        VisualStudio2010Blue,
        Metro,
        Office2013,
        VisualStudio2012Light,
        VisualStudio2012Dark,
        OfficeMobile2014,
        Office2016,
    }

    // ── WzComparerR2/Patcher (Config 직렬화에 필요한 부분만) ─────────────
    public class PatcherSetting : ConfigurationElement
    {
        public PatcherSetting()
        {
        }

        public PatcherSetting(string serverName)
            : this(serverName, null, 1)
        {
        }

        public PatcherSetting(string serverName, string urlFormat)
            : this(serverName, urlFormat, 1)
        {
        }

        public PatcherSetting(string serverName, string urlFormat, int maxVersion)
        {
            UrlFormat = urlFormat;
            ServerName = serverName;
            MaxVersion = maxVersion;
        }

        [ConfigurationProperty("serverName", IsRequired = true)]
        public string ServerName
        {
            get { return (string)this["serverName"]; }
            set { this["serverName"] = value; }
        }

        [ConfigurationProperty("urlFormat")]
        public string UrlFormat
        {
            get { return (string)this["urlFormat"]; }
            set { this["urlFormat"] = value; }
        }

        [ConfigurationProperty("version0")]
        public int? Version0
        {
            get { return (int?)this["version0"]; }
            set { this["version0"] = value; }
        }

        [ConfigurationProperty("version1")]
        public int? Version1
        {
            get { return (int?)this["version1"]; }
            set { this["version1"] = value; }
        }

        [ConfigurationProperty("maxVersion")]
        public int MaxVersion
        {
            get { return (int)this["maxVersion"]; }
            set { this["maxVersion"] = value; }
        }

        [ConfigurationProperty("versions")]
        [TypeConverter(typeof(IntArrayToStringConverter))]
        public int[] Versions
        {
            get { return (int[])this["versions"]; }
            set { this["versions"] = value; }
        }

        public string Url
        {
            get
            {
                if (UrlFormat == null) return null;
                if (Versions != null) return string.Format(UrlFormat, Versions.Cast<object>().ToArray());
                if (MaxVersion > 0) return string.Format(UrlFormat, Enumerable.Repeat<object>(0, MaxVersion).ToArray());
                return UrlFormat;
            }
        }

        public override string ToString() => ServerName;

        public class IntArrayToStringConverter : TypeConverter
        {
            public override bool CanConvertFrom(ITypeDescriptorContext context, Type sourceType)
                => sourceType == typeof(string);
            public override bool CanConvertTo(ITypeDescriptorContext context, Type destinationType)
                => destinationType == typeof(int[]);

            public override object ConvertFrom(ITypeDescriptorContext context, CultureInfo culture, object value)
            {
                if (value is string s)
                    return s.Split(',').Select(seg => int.Parse(seg, NumberStyles.Integer, CultureInfo.InvariantCulture)).ToArray();
                return null;
            }

            public override object ConvertTo(ITypeDescriptorContext context, CultureInfo culture, object value, Type destinationType)
            {
                if (value is int[] array && destinationType == typeof(string))
                    return string.Join(",", array.Select(v => v.ToString(CultureInfo.InvariantCulture)));
                return null;
            }
        }
    }

    public class PatcherSettingCollection : ConfigItemCollectionBase<PatcherSetting>
    {
        protected override object GetElementKey(ConfigurationElement element) => ((PatcherSetting)element).ServerName;
    }

    // ── WzComparerR2/Config ─────────────────────────────────────────────
    [SectionName("WcR2")]
    public sealed class WcR2Config : ConfigSectionBase<WcR2Config>
    {
        public WcR2Config()
        {
            MainStyle = EStyle.Office2007VistaGlass;
            MainStyleColor = Color.DimGray;
            SortWzOnOpened = true;
            AutoDetectExtFiles = true;
            AutoDetectUpdate = true;
            PreferredLanguage = string.Empty;
        }

        [ConfigurationProperty("recentDocuments")]
        [ConfigurationCollection(typeof(ConfigArrayList<string>.ItemElement))]
        public ConfigArrayList<string> RecentDocuments => (ConfigArrayList<string>)this["recentDocuments"];

        [ConfigurationProperty("mainStyle")]
        public ConfigItem<EStyle> MainStyle
        {
            get { return (ConfigItem<EStyle>)this["mainStyle"]; }
            set { this["mainStyle"] = value; }
        }

        [ConfigurationProperty("mainStyleColor")]
        public ConfigItem<Color> MainStyleColor
        {
            get { return (ConfigItem<Color>)this["mainStyleColor"]; }
            set { this["mainStyleColor"] = value; }
        }

        [ConfigurationProperty("comparerOutputFolder")]
        public ConfigItem<string> ComparerOutputFolder
        {
            get { return (ConfigItem<string>)this["comparerOutputFolder"]; }
            set { this["comparerOutputFolder"] = value; }
        }

        [ConfigurationProperty("sortWzOnOpened")]
        public ConfigItem<bool> SortWzOnOpened
        {
            get { return (ConfigItem<bool>)this["sortWzOnOpened"]; }
            set { this["sortWzOnOpened"] = value; }
        }

        [ConfigurationProperty("sortWzByImgID")]
        public ConfigItem<bool> SortWzByImgID
        {
            get { return (ConfigItem<bool>)this["sortWzByImgID"]; }
            set { this["sortWzByImgID"] = value; }
        }

        [ConfigurationProperty("wzEncoding")]
        public ConfigItem<int> WzEncoding
        {
            get { return (ConfigItem<int>)this["wzEncoding"]; }
            set { this["wzEncoding"] = value; }
        }

        [ConfigurationProperty("autoDetectExtFiles")]
        public ConfigItem<bool> AutoDetectExtFiles
        {
            get { return (ConfigItem<bool>)this["autoDetectExtFiles"]; }
            set { this["autoDetectExtFiles"] = value; }
        }

        [ConfigurationProperty("imgCheckDisabled")]
        public ConfigItem<bool> ImgCheckDisabled
        {
            get { return (ConfigItem<bool>)this["imgCheckDisabled"]; }
            set { this["imgCheckDisabled"] = value; }
        }

        [ConfigurationProperty("patcherSettings")]
        [ConfigurationCollection(typeof(PatcherSetting), CollectionType = ConfigurationElementCollectionType.AddRemoveClearMap)]
        public PatcherSettingCollection PatcherSettings => (PatcherSettingCollection)this["patcherSettings"];

        [ConfigurationProperty("autoDetectUpdate")]
        public ConfigItem<bool> AutoDetectUpdate
        {
            get { return (ConfigItem<bool>)this["autoDetectUpdate"]; }
            set { this["autoDetectUpdate"] = value; }
        }

        [ConfigurationProperty("nexonOpenAPIKey")]
        public ConfigItem<string> NexonOpenAPIKey
        {
            get { return (ConfigItem<string>)this["nexonOpenAPIKey"]; }
            set { this["nexonOpenAPIKey"] = value; }
        }

        [ConfigurationProperty("preferredLanguage")]
        public ConfigItem<string> PreferredLanguage
        {
            get { return (ConfigItem<string>)this["preferredLanguage"]; }
            set { this["preferredLanguage"] = value; }
        }

        private static readonly HashSet<string> ObsoleteElements = new(StringComparer.OrdinalIgnoreCase)
        {
            "wzVersionVerifyMode",
        };

        protected override bool OnDeserializeUnrecognizedElement(string elementName, XmlReader reader)
        {
            if (ObsoleteElements.Contains(elementName))
            {
                reader.Skip();
                return true;
            }
            return base.OnDeserializeUnrecognizedElement(elementName, reader);
        }
    }

    [SectionName("WcR2.CharaSim")]
    public sealed class CharaSimConfig : ConfigSectionBase<CharaSimConfig>
    {
        [ConfigurationProperty("selectedFontIndex")]
        public ConfigItem<int> SelectedFontIndex
        {
            get { return (ConfigItem<int>)this["selectedFontIndex"]; }
            set { this["selectedFontIndex"] = value; }
        }

        [ConfigurationProperty("autoQuickView")]
        public ConfigItem<bool> AutoQuickView
        {
            get { return (ConfigItem<bool>)this["autoQuickView"]; }
            set { this["autoQuickView"] = value; }
        }

        [ConfigurationProperty("skill")]
        public CharaSimSkillConfig Skill => (CharaSimSkillConfig)this["skill"];

        [ConfigurationProperty("damageSkin")]
        public CharaSimDamageSkinConfig DamageSkin => (CharaSimDamageSkinConfig)this["damageSkin"];

        [ConfigurationProperty("gear")]
        public CharaSimGearConfig Gear => (CharaSimGearConfig)this["gear"];

        [ConfigurationProperty("item")]
        public CharaSimItemConfig Item => (CharaSimItemConfig)this["item"];

        [ConfigurationProperty("recipe")]
        public CharaSimRecipeConfig Recipe => (CharaSimRecipeConfig)this["recipe"];

        [ConfigurationProperty("map")]
        public CharaSimMapConfig Map => (CharaSimMapConfig)this["map"];

        [ConfigurationProperty("mob")]
        public CharaSimMobConfig Mob => (CharaSimMobConfig)this["mob"];

        [ConfigurationProperty("npc")]
        public CharaSimNpcConfig Npc => (CharaSimNpcConfig)this["npc"];

        [ConfigurationProperty("quest")]
        public CharaSimQuestConfig Quest => (CharaSimQuestConfig)this["quest"];

        [ConfigurationProperty("misc")]
        public CharaSimMiscConfig Misc => (CharaSimMiscConfig)this["misc"];
    }

    public class CharaSimSkillConfig : ConfigurationElement
    {
        [ConfigurationProperty("showID", DefaultValue = true)]
        public bool ShowID { get => (bool)this["showID"]; set => this["showID"] = value; }

        [ConfigurationProperty("showProperties", DefaultValue = true)]
        public bool ShowProperties { get => (bool)this["showProperties"]; set => this["showProperties"] = value; }

        [ConfigurationProperty("showDelay", DefaultValue = true)]
        public bool ShowDelay { get => (bool)this["showDelay"]; set => this["showDelay"] = value; }

        [ConfigurationProperty("showArea", DefaultValue = true)]
        public bool ShowArea { get => (bool)this["showArea"]; set => this["showArea"] = value; }

        [ConfigurationProperty("showReqSkill", DefaultValue = true)]
        public bool ShowReqSkill { get => (bool)this["showReqSkill"]; set => this["showReqSkill"] = value; }

        [ConfigurationProperty("displayCooltimeMSAsSec", DefaultValue = true)]
        public bool DisplayCooltimeMSAsSec { get => (bool)this["displayCooltimeMSAsSec"]; set => this["displayCooltimeMSAsSec"] = value; }

        [ConfigurationProperty("displayPermyriadAsPercent", DefaultValue = true)]
        public bool DisplayPermyriadAsPercent { get => (bool)this["displayPermyriadAsPercent"]; set => this["displayPermyriadAsPercent"] = value; }

        [ConfigurationProperty("ignoreEvalError", DefaultValue = true)]
        public bool IgnoreEvalError { get => (bool)this["ignoreEvalError"]; set => this["ignoreEvalError"] = value; }

        [ConfigurationProperty("showSkillValuesByJob", DefaultValue = false)]
        public bool ShowSkillValuesByJob { get => (bool)this["showSkillValuesByJob"]; set => this["showSkillValuesByJob"] = value; }

        [ConfigurationProperty("defaultLevel", DefaultValue = DefaultLevel.LevelMax)]
        public DefaultLevel DefaultLevel { get => (DefaultLevel)this["defaultLevel"]; set => this["defaultLevel"] = value; }

        [ConfigurationProperty("intervalLevel", DefaultValue = 10)]
        public int IntervalLevel { get => (int)this["intervalLevel"]; set => this["intervalLevel"] = value; }

        [ConfigurationProperty("skillLevelViewMode", DefaultValue = 1)]
        public int SkillLevelViewMode { get => (int)this["skillLevelViewMode"]; set => this["skillLevelViewMode"] = value; }
    }

    public enum DefaultLevel
    {
        Level0 = 0,
        Level1 = 1,
        LevelMax = 2,
        LevelMaxWithCO = 3,
    }

    public class CharaSimDamageSkinConfig : ConfigurationElement
    {
        [ConfigurationProperty("showDamageSkinID", DefaultValue = true)]
        public bool ShowDamageSkinID { get => (bool)this["showDamageSkinID"]; set => this["showDamageSkinID"] = value; }

        [ConfigurationProperty("showDamageSkin", DefaultValue = true)]
        public bool ShowDamageSkin { get => (bool)this["showDamageSkin"]; set => this["showDamageSkin"] = value; }

        [ConfigurationProperty("useMiniSize", DefaultValue = false)]
        public bool UseMiniSize { get => (bool)this["useMiniSize"]; set => this["useMiniSize"] = value; }

        [ConfigurationProperty("alwaysUseMseaFormat", DefaultValue = false)]
        public bool AlwaysUseMseaFormat { get => (bool)this["alwaysUseMseaFormat"]; set => this["alwaysUseMseaFormat"] = value; }

        [ConfigurationProperty("displayUnitOnSingleLine", DefaultValue = false)]
        public bool DisplayUnitOnSingleLine { get => (bool)this["displayUnitOnSingleLine"]; set => this["displayUnitOnSingleLine"] = value; }

        [ConfigurationProperty("damageSkinNumber", DefaultValue = 1_2345_6789_0000L)]
        public long DamageSkinNumber { get => (long)this["damageSkinNumber"]; set => this["damageSkinNumber"] = value; }
    }

    public class CharaSimGearConfig : ConfigurationElement
    {
        [ConfigurationProperty("showID", DefaultValue = true)]
        public bool ShowID { get => (bool)this["showID"]; set => this["showID"] = value; }

        [ConfigurationProperty("showWeaponSpeed", DefaultValue = true)]
        public bool ShowWeaponSpeed { get => (bool)this["showWeaponSpeed"]; set => this["showWeaponSpeed"] = value; }

        [ConfigurationProperty("showLevelOrSealed", DefaultValue = true)]
        public bool ShowLevelOrSealed { get => (bool)this["showLevelOrSealed"]; set => this["showLevelOrSealed"] = value; }

        [ConfigurationProperty("showMedalTag", DefaultValue = false)]
        public bool ShowMedalTag { get => (bool)this["showMedalTag"]; set => this["showMedalTag"] = value; }

        [ConfigurationProperty("showPurchasePrice", DefaultValue = true)]
        public bool ShowPurchasePrice { get => (bool)this["showPurchasePrice"]; set => this["showPurchasePrice"] = value; }

        [ConfigurationProperty("maxStar25", DefaultValue = false)]
        public bool MaxStar25 { get => (bool)this["maxStar25"]; set => this["maxStar25"] = value; }

        [ConfigurationProperty("showCosmetic", DefaultValue = true)]
        public bool ShowCosmetic { get => (bool)this["showCosmetic"]; set => this["showCosmetic"] = value; }
    }

    public class CharaSimItemConfig : ConfigurationElement
    {
        [ConfigurationProperty("showID", DefaultValue = true)]
        public bool ShowID { get => (bool)this["showID"]; set => this["showID"] = value; }

        [ConfigurationProperty("linkRecipeInfo", DefaultValue = true)]
        public bool LinkRecipeInfo { get => (bool)this["linkRecipeInfo"]; set => this["linkRecipeInfo"] = value; }

        [ConfigurationProperty("linkRecipeItem", DefaultValue = true)]
        public bool LinkRecipeItem { get => (bool)this["linkRecipeItem"]; set => this["linkRecipeItem"] = value; }

        [ConfigurationProperty("showNickTag", DefaultValue = true)]
        public bool ShowNickTag { get => (bool)this["showNickTag"]; set => this["showNickTag"] = value; }

        [ConfigurationProperty("cosmeticHairColor", DefaultValue = 0)]
        public int CosmeticHairColor { get => (int)this["cosmeticHairColor"]; set => this["cosmeticHairColor"] = value; }

        [ConfigurationProperty("cosmeticFaceColor", DefaultValue = 0)]
        public int CosmeticFaceColor { get => (int)this["cosmeticFaceColor"]; set => this["cosmeticFaceColor"] = value; }

        [ConfigurationProperty("showPurchasePrice", DefaultValue = true)]
        public bool ShowPurchasePrice { get => (bool)this["showPurchasePrice"]; set => this["showPurchasePrice"] = value; }
    }

    public class CharaSimRecipeConfig : ConfigurationElement
    {
        [ConfigurationProperty("showID", DefaultValue = true)]
        public bool ShowID { get => (bool)this["showID"]; set => this["showID"] = value; }
    }

    public class CharaSimMapConfig : ConfigurationElement
    {
        [ConfigurationProperty("showMiniMap", DefaultValue = true)]
        public bool ShowMiniMap { get => (bool)this["showMiniMap"]; set => this["showMiniMap"] = value; }

        [ConfigurationProperty("showMiniMapMob", DefaultValue = true)]
        public bool ShowMiniMapMob { get => (bool)this["showMiniMapMob"]; set => this["showMiniMapMob"] = value; }

        [ConfigurationProperty("showMiniMapNpc", DefaultValue = true)]
        public bool ShowMiniMapNpc { get => (bool)this["showMiniMapNpc"]; set => this["showMiniMapNpc"] = value; }

        [ConfigurationProperty("showMiniMapPortal", DefaultValue = true)]
        public bool ShowMiniMapPortal { get => (bool)this["showMiniMapPortal"]; set => this["showMiniMapPortal"] = value; }
    }

    public class CharaSimMobConfig : ConfigurationElement
    {
        [ConfigurationProperty("showID", DefaultValue = true)]
        public bool ShowID { get => (bool)this["showID"]; set => this["showID"] = value; }
    }

    public class CharaSimNpcConfig : ConfigurationElement
    {
        [ConfigurationProperty("showID", DefaultValue = true)]
        public bool ShowID { get => (bool)this["showID"]; set => this["showID"] = value; }

        [ConfigurationProperty("showAllIllustAtOnce", DefaultValue = false)]
        public bool ShowAllIllustAtOnce { get => (bool)this["showAllIllustAtOnce"]; set => this["showAllIllustAtOnce"] = value; }

        [ConfigurationProperty("showNpcQuotes", DefaultValue = true)]
        public bool ShowNpcQuotes { get => (bool)this["showNpcQuotes"]; set => this["showNpcQuotes"] = value; }
    }

    public class CharaSimQuestConfig : ConfigurationElement
    {
        [ConfigurationProperty("showID", DefaultValue = true)]
        public bool ShowID { get => (bool)this["showID"]; set => this["showID"] = value; }

        [ConfigurationProperty("defaultState", DefaultValue = 1)]
        public int DefaultState
        {
            get => Math.Min(Math.Max((int)this["defaultState"], 0), 2);
            set => this["defaultState"] = Math.Min(Math.Max(value, 0), 2);
        }

        [ConfigurationProperty("showAllStates", DefaultValue = false)]
        public bool ShowAllStates { get => (bool)this["showAllStates"]; set => this["showAllStates"] = value; }
    }

    public class CharaSimMiscConfig : ConfigurationElement
    {
        [ConfigurationProperty("enable22AniStyle", DefaultValue = true)]
        public bool Enable22AniStyle { get => (bool)this["enable22AniStyle"]; set => this["enable22AniStyle"] = value; }

        [ConfigurationProperty("PreferredStringCopyMethod", DefaultValue = 1)]
        public int PreferredStringCopyMethod { get => (int)this["PreferredStringCopyMethod"]; set => this["PreferredStringCopyMethod"] = value; }

        [ConfigurationProperty("enableWorldArchive", DefaultValue = true)]
        public bool EnableWorldArchive { get => (bool)this["enableWorldArchive"]; set => this["enableWorldArchive"] = value; }
    }

    [SectionName("WcR2.CustomCSS")]
    public class CustomCSSConfig : ConfigSectionBase<CustomCSSConfig>
    {
        public CustomCSSConfig()
        {
            BackgroundColor = Color.FromArgb(int.Parse("ffffffff", NumberStyles.HexNumber));
            NormalTextColor = Color.FromArgb(int.Parse("ff000000", NumberStyles.HexNumber));
            ChangedBackgroundColor = Color.FromArgb(int.Parse("fffff4c4", NumberStyles.HexNumber));
            AddedBackgroundColor = Color.FromArgb(int.Parse("ffebf2f8", NumberStyles.HexNumber));
            RemovedBackgroundColor = Color.FromArgb(int.Parse("ffffffff", NumberStyles.HexNumber));
            ChangedTextColor = Color.FromArgb(int.Parse("ff000000", NumberStyles.HexNumber));
            AddedTextColor = Color.FromArgb(int.Parse("ff000000", NumberStyles.HexNumber));
            RemovedTextColor = Color.FromArgb(int.Parse("ff000000", NumberStyles.HexNumber));
            HyperlinkColor = Color.FromArgb(int.Parse("ff0000ff", NumberStyles.HexNumber));
        }

        [ConfigurationProperty("backgroundColor")]
        public Color BackgroundColor { get => (Color)this["backgroundColor"]; set => this["backgroundColor"] = value; }

        [ConfigurationProperty("normalTextColor")]
        public Color NormalTextColor { get => (Color)this["normalTextColor"]; set => this["normalTextColor"] = value; }

        [ConfigurationProperty("changedBackgroundColor")]
        public Color ChangedBackgroundColor { get => (Color)this["changedBackgroundColor"]; set => this["changedBackgroundColor"] = value; }

        [ConfigurationProperty("addedBackgroundColor")]
        public Color AddedBackgroundColor { get => (Color)this["addedBackgroundColor"]; set => this["addedBackgroundColor"] = value; }

        [ConfigurationProperty("removedBackgroundColor")]
        public Color RemovedBackgroundColor { get => (Color)this["removedBackgroundColor"]; set => this["removedBackgroundColor"] = value; }

        [ConfigurationProperty("changedTextColor")]
        public Color ChangedTextColor { get => (Color)this["changedTextColor"]; set => this["changedTextColor"] = value; }

        [ConfigurationProperty("addedTextColor")]
        public Color AddedTextColor { get => (Color)this["addedTextColor"]; set => this["addedTextColor"] = value; }

        [ConfigurationProperty("removedTextColor")]
        public Color RemovedTextColor { get => (Color)this["removedTextColor"]; set => this["removedTextColor"] = value; }

        [ConfigurationProperty("hyperlinkColor")]
        public Color HyperlinkColor { get => (Color)this["hyperlinkColor"]; set => this["hyperlinkColor"] = value; }
    }

    [SectionName("WcR2.ImageHandler")]
    public sealed class ImageHandlerConfig : ConfigSectionBase<ImageHandlerConfig>
    {
        public ImageHandlerConfig()
        {
            GifEncoder = 1;
            BackgroundColor = Color.White;
            BackgroundType = ImageBackgroundType.Transparent;
            MinMixedAlpha = 0;
            MinDelay = 30;
            OverlayRectColor = Color.Cyan;
            OverlayRectAlpha = 60;
        }

        [ConfigurationProperty("autoSavePictureFolder")]
        public ConfigItem<string> AutoSavePictureFolder
        {
            get { return (ConfigItem<string>)this["autoSavePictureFolder"]; }
            set { this["autoSavePictureFolder"] = value; }
        }

        [ConfigurationProperty("autoSaveEnabled")]
        public ConfigItem<bool> AutoSaveEnabled
        {
            get { return (ConfigItem<bool>)this["autoSaveEnabled"]; }
            set { this["autoSaveEnabled"] = value; }
        }

        [ConfigurationProperty("savePngFramesEnabled")]
        public ConfigItem<bool> SavePngFramesEnabled
        {
            get { return (ConfigItem<bool>)this["savePngFramesEnabled"]; }
            set { this["savePngFramesEnabled"] = value; }
        }

        [ConfigurationProperty("gifEncoder")]
        public ConfigItem<int> GifEncoder
        {
            get { return (ConfigItem<int>)this["gifEncoder"]; }
            set { this["gifEncoder"] = value; }
        }

        [ConfigurationProperty("backgroundType")]
        public ConfigItem<ImageBackgroundType> BackgroundType
        {
            get { return (ConfigItem<ImageBackgroundType>)this["backgroundType"]; }
            set { this["backgroundType"] = value; }
        }

        [ConfigurationProperty("backgroundColor")]
        public ConfigItem<Color> BackgroundColor
        {
            get { return (ConfigItem<Color>)this["backgroundColor"]; }
            set { this["backgroundColor"] = value; }
        }

        [ConfigurationProperty("minMixedAlpha")]
        public ConfigItem<int> MinMixedAlpha
        {
            get { return (ConfigItem<int>)this["minMixedAlpha"]; }
            set { this["minMixedAlpha"] = value; }
        }

        [ConfigurationProperty("minDelay")]
        public ConfigItem<int> MinDelay
        {
            get { return (ConfigItem<int>)this["minDelay"]; }
            set { this["minDelay"] = value; }
        }

        [ConfigurationProperty("mosaicInfo")]
        public MosaicInfo MosaicInfo
        {
            get { return (MosaicInfo)this["mosaicInfo"]; }
            set { this["mosaicInfo"] = value; }
        }

        [ConfigurationProperty("imageNameMethod")]
        public ConfigItem<ImageNameMethod> ImageNameMethod
        {
            get { return (ConfigItem<ImageNameMethod>)this["imageNameMethod"]; }
            set { this["imageNameMethod"] = value; }
        }

        [ConfigurationProperty("paletteOptimized")]
        public ConfigItem<bool> PaletteOptimized
        {
            get { return (ConfigItem<bool>)this["paletteOptimized"]; }
            set { this["paletteOptimized"] = value; }
        }

        [ConfigurationProperty("overlayRectColor")]
        public ConfigItem<Color> OverlayRectColor
        {
            get { return (ConfigItem<Color>)this["overlayRectColor"]; }
            set { this["overlayRectColor"] = value; }
        }

        [ConfigurationProperty("overlayRectAlpha")]
        public ConfigItem<int> OverlayRectAlpha
        {
            get { return (ConfigItem<int>)this["overlayRectAlpha"]; }
            set { this["overlayRectAlpha"] = value; }
        }

        [ConfigurationProperty("ffmpegBinPath")]
        public ConfigItem<string> FFmpegBinPath
        {
            get { return (ConfigItem<string>)this["ffmpegBinPath"]; }
            set { this["ffmpegBinPath"] = value; }
        }

        [ConfigurationProperty("ffmpegArgument")]
        public ConfigItem<string> FFmpegArgument
        {
            get { return (ConfigItem<string>)this["ffmpegArgument"]; }
            set { this["ffmpegArgument"] = value; }
        }

        [ConfigurationProperty("ffmpegOutputFileExtension")]
        public ConfigItem<string> FFmpegOutputFileExtension
        {
            get { return (ConfigItem<string>)this["ffmpegOutputFileExtension"]; }
            set { this["ffmpegOutputFileExtension"] = value; }
        }
    }

    public enum ImageBackgroundType
    {
        Transparent = 0,
        Color = 1,
        Mosaic = 2,
    }

    public enum ImageNameMethod
    {
        Default = 0,
        PathToImage = 1,
        PathToWz = 2,
    }

    public class MosaicInfo : ConfigurationElement
    {
        [ConfigurationProperty("color0")]
        public Color Color0 { get => (Color)this["color0"]; set => this["color0"] = value; }

        [ConfigurationProperty("color1")]
        public Color Color1 { get => (Color)this["color1"]; set => this["color1"] = value; }

        [ConfigurationProperty("blockSize")]
        public int BlockSize { get => (int)this["blockSize"]; set => this["blockSize"] = value; }
    }

    [SectionName("WcR2.UIState")]
    public sealed class UIStateConfig : ConfigSectionBase<UIStateConfig>
    {
        [ConfigurationProperty("windowState")]
        public ConfigItem<int> WindowState { get => (ConfigItem<int>)this["windowState"]; set => this["windowState"] = value; }

        [ConfigurationProperty("windowWidth")]
        public ConfigItem<int> WindowWidth { get => (ConfigItem<int>)this["windowWidth"]; set => this["windowWidth"] = value; }

        [ConfigurationProperty("windowHeight")]
        public ConfigItem<int> WindowHeight { get => (ConfigItem<int>)this["windowHeight"]; set => this["windowHeight"] = value; }

        [ConfigurationProperty("ribbonExpanded")]
        public ConfigItem<bool> RibbonExpanded { get => (ConfigItem<bool>)this["ribbonExpanded"]; set => this["ribbonExpanded"] = value; }

        [ConfigurationProperty("selectedRibbonTabIndex")]
        public ConfigItem<int> SelectedRibbonTabIndex { get => (ConfigItem<int>)this["selectedRibbonTabIndex"]; set => this["selectedRibbonTabIndex"] = value; }

        [ConfigurationProperty("splitterPosition1")]
        public ConfigItem<int> SplitterPosition1 { get => (ConfigItem<int>)this["splitterPosition1"]; set => this["splitterPosition1"] = value; }

        [ConfigurationProperty("splitterPosition2")]
        public ConfigItem<int> SplitterPosition2 { get => (ConfigItem<int>)this["splitterPosition2"]; set => this["splitterPosition2"] = value; }

        [ConfigurationProperty("columnWidth3")]
        public ConfigItem<int> ColumnWidth3 { get => (ConfigItem<int>)this["columnWidth3"]; set => this["columnWidth3"] = value; }

        [ConfigurationProperty("columnWidth4")]
        public ConfigItem<int> ColumnWidth4 { get => (ConfigItem<int>)this["columnWidth4"]; set => this["columnWidth4"] = value; }

        [ConfigurationProperty("columnWidth5")]
        public ConfigItem<int> ColumnWidth5 { get => (ConfigItem<int>)this["columnWidth5"]; set => this["columnWidth5"] = value; }

        [ConfigurationProperty("columnWidth6")]
        public ConfigItem<int> ColumnWidth6 { get => (ConfigItem<int>)this["columnWidth6"]; set => this["columnWidth6"] = value; }

        [ConfigurationProperty("columnWidth7")]
        public ConfigItem<int> ColumnWidth7 { get => (ConfigItem<int>)this["columnWidth7"]; set => this["columnWidth7"] = value; }

        [ConfigurationProperty("columnWidth8")]
        public ConfigItem<int> ColumnWidth8 { get => (ConfigItem<int>)this["columnWidth8"]; set => this["columnWidth8"] = value; }

        [ConfigurationProperty("columnWidth9")]
        public ConfigItem<int> ColumnWidth9 { get => (ConfigItem<int>)this["columnWidth9"]; set => this["columnWidth9"] = value; }

        [ConfigurationProperty("barLayout")]
        public ConfigItem<string> BarLayout { get => (ConfigItem<string>)this["barLayout"]; set => this["barLayout"] = value; }
    }

    [SectionName("WcR2.MapRender")]
    public sealed class MapRenderConfig : ConfigSectionBase<MapRenderConfig>
    {
        public MapRenderConfig()
        {
            Volume = 1f;
            MuteOnLeaveFocus = true;
            ClipMapRegion = true;
            EnableMobMovement = true;
        }

        [ConfigurationProperty("volume")]
        public ConfigItem<float> Volume { get => (ConfigItem<float>)this["volume"]; set => this["volume"] = value; }

        [ConfigurationProperty("muteOnLeaveFocus")]
        public ConfigItem<bool> MuteOnLeaveFocus { get => (ConfigItem<bool>)this["muteOnLeaveFocus"]; set => this["muteOnLeaveFocus"] = value; }

        [ConfigurationProperty("defaultFontIndex")]
        public ConfigItem<int> DefaultFontIndex { get => (ConfigItem<int>)this["defaultFontIndex"]; set => this["defaultFontIndex"] = value; }

        [ConfigurationProperty("clipMapRegion")]
        public ConfigItem<bool> ClipMapRegion { get => (ConfigItem<bool>)this["clipMapRegion"]; set => this["clipMapRegion"] = value; }

        [ConfigurationProperty("useD2DRenderer")]
        public ConfigItem<bool> UseD2dRenderer { get => (ConfigItem<bool>)this["useD2DRenderer"]; set => this["useD2DRenderer"] = value; }

        [ConfigurationProperty("topBar.Visible")]
        public ConfigItem<bool> TopBarVisible { get => (ConfigItem<bool>)this["topBar.Visible"]; set => this["topBar.Visible"] = value; }

        [ConfigurationProperty("minimap.CameraRegionVisible")]
        public ConfigItem<bool> MinimapCameraRegionVisible { get => (ConfigItem<bool>)this["minimap.CameraRegionVisible"]; set => this["minimap.CameraRegionVisible"] = value; }

        [ConfigurationProperty("worldMap.UseImageNameAsInfoName")]
        public ConfigItem<bool> WorldMapUseImageNameAsInfoName { get => (ConfigItem<bool>)this["worldMap.UseImageNameAsInfoName"]; set => this["worldMap.UseImageNameAsInfoName"] = value; }

        [ConfigurationProperty("screenshotBackgroundColor")]
        public ConfigItem<string> ScreenshotBackgroundColor { get => (ConfigItem<string>)this["screenshotBackgroundColor"]; set => this["screenshotBackgroundColor"] = value; }

        [ConfigurationProperty("forceCaptureWithResolution")]
        public ConfigItem<bool> ForceCaptureWithResolution { get => (ConfigItem<bool>)this["forceCaptureWithResolution"]; set => this["forceCaptureWithResolution"] = value; }

        [ConfigurationProperty("showFootholdBoundary")]
        public ConfigItem<bool> ShowFootholdBoundary { get => (ConfigItem<bool>)this["showFootholdBoundary"]; set => this["showFootholdBoundary"] = value; }

        [ConfigurationProperty("enableMobMovement")]
        public ConfigItem<bool> EnableMobMovement { get => (ConfigItem<bool>)this["enableMobMovement"]; set => this["enableMobMovement"] = value; }
    }

    [SectionName("WcR2.LuaConsole")]
    public class LuaConsoleConfig : ConfigSectionBase<LuaConsoleConfig>
    {
        [ConfigurationProperty("recentDocuments")]
        [ConfigurationCollection(typeof(ConfigArrayList<string>.ItemElement))]
        public ConfigArrayList<string> RecentDocuments => (ConfigArrayList<string>)this["recentDocuments"];
    }
}
