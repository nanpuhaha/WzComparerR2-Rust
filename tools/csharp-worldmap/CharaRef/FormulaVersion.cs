// 원본 C# 소스의 **수정 없는 복사본** (namespace 만 CharaRef 로 바꿈).
//
// 배포 바이너리(`release_seotbeo_m26102401/WzComparerR2.dll`)의
// `Character.UpdateProps` 는 소스보다 오래된 addProp 집합을 담고 있어
// 소스 기준 오라클이 필요하다. 아래 파일은
// `WzComparerR2/CharaSim/*.cs` 를 그대로 옮기고 namespace/using 만 바꾼 것이다.
using System;
using System.Collections.Generic;
using System.Text;

namespace CharaRef
{
    public enum FormulaVersion
    {
        Bigbang = 0,
        Chaos = 1
    }
}
