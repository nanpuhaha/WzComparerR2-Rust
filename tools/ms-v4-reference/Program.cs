using System.Security.Cryptography;
using WzComparerR2.WzLib;

if (args.Length != 1 || !Directory.Exists(args[0]))
{
    Console.Error.WriteLine("usage: dotnet run --project tools/ms-v4-reference -- <Data directory>");
    return 2;
}

var dataRoot = Path.GetFullPath(args[0]);
var files = Directory.GetFiles(dataRoot, "*", SearchOption.AllDirectories)
    .Where(path => Path.GetExtension(path).Equals(".ms", StringComparison.OrdinalIgnoreCase)
        || Path.GetExtension(path).Equals(".mn", StringComparison.OrdinalIgnoreCase))
    .OrderBy(path => path, StringComparer.Ordinal)
    .ToArray();
long imageCount = 0;

foreach (var path in files)
{
    using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
    using var bundle = new Ms_FileV2(stream, path, new Wz_Structure(), leaveOpen: true);
    bundle.ReadEntries();

    foreach (var entry in bundle.Entries.OrderBy(entry => entry.Name, StringComparer.Ordinal))
    {
        var image = new Ms_ImageV2(Path.GetFileName(entry.Name), entry, bundle);
        using var plaintext = image.OpenRead();
        var digest = Convert.ToHexString(SHA256.HashData(plaintext)).ToLowerInvariant();
        var relativePath = Path.GetRelativePath(dataRoot, path).Replace(Path.DirectorySeparatorChar, '/');
        Console.WriteLine($"{relativePath}\t{entry.Name}\t{entry.Size}\t{digest}");
        imageCount++;
    }
}

Console.Error.WriteLine($"WzComparerR2 reference: files={files.Length}\timages={imageCount}");
return 0;
