//! 오래 사는 자식을 띄우고 먼저 끝나는 명령(`wz daemon start`, `wz gui`)이 쓰는 도우미(#89).
//!
//! Windows 표준 라이브러리는 `CreateProcessW(bInheritHandles = TRUE)` 로 자식을 띄워 이 프로세스의
//! 상속 가능한 핸들을 모두 넘긴다. 호출자가 우리 출력을 파이프로 받으면(에이전트·스크립트) 그
//! 파이프의 쓰기 끝이 데몬·GUI 에 넘어가, 우리는 끝나도 호출자는 자식이 끝날 때까지 EOF 를 받지
//! 못한다. 자식의 stdio 를 null 로 정해도 상속은 막지 못한다. 띄우기 전에 우리 표준 핸들의
//! 상속 플래그를 끈다. 자식에게 줄 stdio 는 표준 라이브러리가 따로 상속 가능한 복제본을 만들므로
//! 영향이 없다. Unix 는 표준 라이브러리가 stdio 밖의 fd 에 `CLOEXEC` 를 걸어 할 일이 없다.

/// 이후 띄우는 자식이 이 프로세스의 stdin·stdout·stderr 핸들을 물려받지 않게 한다.
/// 실패는 무시한다(콘솔 의사 핸들처럼 플래그가 없는 핸들도 있다).
pub fn keep_std_handles_from_children() {
    #[cfg(windows)]
    windows::clear_inherit_flags();
}

#[cfg(windows)]
mod windows {
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};

    pub(super) fn clear_inherit_flags() {
        let handles = [
            std::io::stdin().as_raw_handle(),
            std::io::stdout().as_raw_handle(),
            std::io::stderr().as_raw_handle(),
        ];
        for handle in handles {
            if handle.is_null() {
                continue;
            }
            // SAFETY: 표준 핸들은 이 프로세스가 살아 있는 동안 유효하다(닫지 않는다). 플래그만
            // 바꾸고 핸들 자체는 건드리지 않는다. 잘못된 핸들이면 함수가 0 을 돌려줄 뿐이다.
            #[expect(
                unsafe_code,
                reason = "Win32 SetHandleInformation 은 safe 래퍼가 없다 (#89)"
            )]
            let _ = unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
        }
    }
}
