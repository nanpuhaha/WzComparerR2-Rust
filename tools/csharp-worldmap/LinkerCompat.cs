using System.Reflection;
using WzComparerR2.WzLib;

/// `StringLinker.Load` 는 원본마다 인자 수가 다르다(seotbeo 는 String/Item/Etc/Quest/Reactor 5개,
/// 예전 빌드는 3개, Kagamia 는 1개). 하네스는 앞 3개만 넘기므로, 실제 메서드의 인자 수에 맞춰
/// 남는 자리는 null 로 채워 부른다. 같은 소스로 어느 릴리스 DLL 에도 빌드된다.
static class LinkerCompat
{
    public static bool Load(object linker, Wz_File stringWz, Wz_File itemWz, Wz_File etcWz)
    {
        var given = new[] { stringWz, itemWz, etcWz };
        var method = linker.GetType()
            .GetMethods(BindingFlags.Public | BindingFlags.Instance)
            .Where(m => m.Name == "Load"
                && m.GetParameters().All(p => p.ParameterType == typeof(Wz_File)))
            .OrderByDescending(m => m.GetParameters().Length)
            .FirstOrDefault()
            ?? throw new MissingMethodException(linker.GetType().FullName, "Load");
        var count = method.GetParameters().Length;
        if (count < given.Length && given.Skip(count).Any(f => f != null))
        {
            throw new NotSupportedException(
                $"이 DLL 의 StringLinker.Load 는 인자 {count}개라 Item/Etc 를 받지 못한다");
        }
        var args = new object[count];
        for (int i = 0; i < count && i < given.Length; i++) args[i] = given[i];
        return (bool)method.Invoke(linker, args);
    }
}
