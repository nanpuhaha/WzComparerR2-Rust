using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.IO.Compression;

// `WzComparerR2.Updater/Program.cs` 의 파일 로직만 실행하는 참조 구현.
//
// 제외한 것 (Windows/UI 전용):
// - KillProcess("WzComparerR2") / KillProcess("WzComparerR2.anycpu")
// - MessageBox.Show(...)
// - finally { Process.Start(wzComparerR2Path) }
//
// 포함한 것 (macOS 에서 그대로 동작):
// - GetTargetSubFolder
// - ZipFile.ExtractToDirectory + 경로 탈출 거부
// - Lib/Plugin/runtimes 의 .dll/.json 삭제, 루트 WzComparerR2.* 삭제
// - <target>/ 파일/디렉터리를 설치 루트로 이동
// - 실패 시 zip 과 UpdateTemp 정리 (원본과 같다. 백업/롤백은 원본에 없다.)
static class UpdaterReference
{
    public static void Run(string[] args)
    {
        string fixturePath = args[1];
        string workDir = args[2];
        var fixture = JsonDocument.Parse(File.ReadAllText(fixturePath)).RootElement;
        string version = fixture.GetProperty("version").GetString();
        string zipName = fixture.GetProperty("zip").GetString();
        string zipSource = Path.Combine(
            Path.GetDirectoryName(Path.GetFullPath(fixturePath)), zipName);

        if (Directory.Exists(workDir)) Directory.Delete(workDir, true);
        Directory.CreateDirectory(workDir);

        foreach (var item in fixture.GetProperty("initial_files").EnumerateArray())
        {
            string rel = item.GetProperty("path").GetString();
            string content = item.GetProperty("content").GetString();
            string path = Path.Combine(workDir, rel.Replace('/', Path.DirectorySeparatorChar));
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            File.WriteAllText(path, content, new UTF8Encoding(false));
        }

        string zipPath = Path.Combine(workDir, "update.zip");
        File.Copy(zipSource, zipPath);

        var result = new SortedDictionary<string, string>();
        string error = null;
        try
        {
            Apply(workDir, zipPath, version);
        }
        catch (Exception ex)
        {
            error = ex.GetType().Name + ": " + ex.Message;
        }

        if (error == null)
            Collect(workDir, "", result);

        Console.WriteLine(JsonSerializer.Serialize(
            new { files = result, error },
            new JsonSerializerOptions { WriteIndented = true }));
    }

    static void Apply(string currentDirectory, string updateZipPath, string versionArg)
    {
        string tempUpdateFolder = Path.Combine(currentDirectory, "UpdateTemp");
        string targetSubFolder = GetTargetSubFolder(versionArg);
        if (string.IsNullOrEmpty(targetSubFolder))
            throw new ArgumentException("unsupported version: " + versionArg);

        try
        {
            // 원본: KillProcess 두 번. Windows 전용이라 생략.

            if (Directory.Exists(tempUpdateFolder))
                Directory.Delete(tempUpdateFolder, true);
            Directory.CreateDirectory(tempUpdateFolder);
            ZipFile.ExtractToDirectory(updateZipPath, tempUpdateFolder);

            string[] directoriesToDelete = { "Lib", "Plugin", "runtimes" };
            var exts = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
            {
                ".dll", ".json"
            };
            foreach (var dir in directoriesToDelete)
            {
                string dirPath = Path.Combine(currentDirectory, dir);
                if (!Directory.Exists(dirPath)) continue;

                foreach (var file in Directory.GetFiles(dirPath, "*", SearchOption.AllDirectories))
                {
                    if (exts.Contains(Path.GetExtension(file)))
                        File.Delete(file);
                }
            }

            var deletableFiles = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
            {
                "WzComparerR2.exe",
                "WzComparerR2.exe.config",
                "WzComparerR2.dll",
                "WzComparerR2.dll.config",
                "WzComparerR2.deps.json",
                "WzComparerR2.runtimeconfig.json",
            };
            foreach (var file in Directory.GetFiles(currentDirectory))
            {
                var name = Path.GetFileName(file);
                if (deletableFiles.Contains(name))
                    File.Delete(file);
            }

            foreach (var file in Directory.GetFiles(Path.Combine(tempUpdateFolder, targetSubFolder)))
            {
                string fileName = Path.GetFileName(file);
                string destFile = Path.Combine(currentDirectory, fileName);
                if (File.Exists(destFile)) File.Delete(destFile);
                File.Move(file, destFile);
            }

            MoveDirectory(Path.Combine(tempUpdateFolder, targetSubFolder), currentDirectory);
            File.Delete(updateZipPath);
            Directory.Delete(tempUpdateFolder, true);
        }
        catch
        {
            if (File.Exists(updateZipPath)) File.Delete(updateZipPath);
            if (Directory.Exists(tempUpdateFolder)) Directory.Delete(tempUpdateFolder, true);
            throw;
        }
    }

    static string GetTargetSubFolder(string versionArg)
    {
        switch (versionArg)
        {
            case "4": return "net462";
            case "6": return "net6.0-windows";
            case "8": return "net8.0-windows";
            default: return null;
        }
    }

    static void MoveDirectory(string sourceDir, string targetDir)
    {
        if (!Directory.Exists(targetDir))
            Directory.CreateDirectory(targetDir);

        foreach (var file in Directory.GetFiles(sourceDir))
        {
            string fileName = Path.GetFileName(file);
            string destFile = Path.Combine(targetDir, fileName);
            if (File.Exists(destFile)) File.Delete(destFile);
            File.Move(file, destFile);
        }

        foreach (var subDir in Directory.GetDirectories(sourceDir))
        {
            string dirName = Path.GetFileName(subDir);
            string destDir = Path.Combine(targetDir, dirName);
            MoveDirectory(subDir, destDir);
        }
    }

    static void Collect(string root, string rel, SortedDictionary<string, string> outFiles)
    {
        string dir = rel.Length == 0 ? root : Path.Combine(root, rel);
        foreach (var file in Directory.GetFiles(dir))
        {
            string childRel = rel.Length == 0
                ? Path.GetFileName(file)
                : rel + "/" + Path.GetFileName(file);
            byte[] bytes = File.ReadAllBytes(file);
            outFiles[childRel] = Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant();
        }
        foreach (var sub in Directory.GetDirectories(dir))
        {
            string name = Path.GetFileName(sub);
            string childRel = rel.Length == 0 ? name : rel + "/" + name;
            Collect(root, childRel, outFiles);
        }
    }
}
