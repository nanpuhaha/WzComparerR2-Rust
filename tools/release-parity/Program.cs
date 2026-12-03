using System.Runtime.Loader;
using System.Text.Json;

if (args.Length != 2)
{
    Console.Error.WriteLine("Usage: Wcr2ReleaseProbe <release-directory> <archive>");
    return 2;
}

string release = Path.GetFullPath(args[0]);
string archive = Path.GetFullPath(args[1]);
var context = new AssemblyLoadContext("Wcr2ReleaseProbe");
string[] assemblyDirs = [release, Path.Combine(release, "Lib")];
context.Resolving += (loader, name) =>
{
    foreach (string directory in assemblyDirs)
    {
        string candidate = Path.Combine(directory, name.Name + ".dll");
        if (File.Exists(candidate))
            return loader.LoadFromAssemblyPath(candidate);
    }
    return null;
};

var library = context.LoadFromAssemblyName(new("WzComparerR2.WzLib"));
var structureType = library.GetType("WzComparerR2.WzLib.Wz_Structure", throwOnError: true)!;
dynamic structure = Activator.CreateInstance(structureType)!;
bool isMs = Path.GetExtension(archive).Equals(".ms", StringComparison.OrdinalIgnoreCase);

static void ReadMsNames(dynamic nodes, Type imageType, string prefix, List<string> names)
{
    foreach (dynamic node in nodes)
    {
        string path = prefix + (string)node.Text;
        if (imageType.IsInstanceOfType((object?)node.Value))
            names.Add(path.Replace('\\', '/'));
        else
            ReadMsNames(node.Nodes, imageType, path + "/", names);
    }
}

try
{
    if (isMs)
        structure.LoadMsFile(archive);
    else
        structure.Load(archive, false);

    var names = new List<string>();
    if (isMs)
    {
        var imageType = library.GetType("WzComparerR2.WzLib.Wz_Image", throwOnError: true)!;
        ReadMsNames(structure.WzNode.Nodes, imageType, "", names);
    }
    else
        foreach (dynamic node in structure.WzNode.Nodes)
            names.Add((string)node.Text);

    if (names.Count == 0)
        throw new InvalidDataException($"No inventory entries in {archive}");

    Console.WriteLine(JsonSerializer.Serialize(names));
}
finally
{
    structure.Clear();
}
return 0;
