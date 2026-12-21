//! 줄 단위 프레이밍. 한 메시지는 JSON 한 줄과 `\n` 이다.
//!
//! 받는 쪽은 줄 끝을 찾기 전에 길이를 센다. [`MAX_FRAME`] 을 넘으면 나머지를 버퍼에 쌓지 않고
//! [`FrameError::TooLarge`] 로 멈춘다(JSON 을 해석하지 않는다). 그 연결은 더 쓰지 않는다.

use std::io::{self, BufRead, Write};

/// 한 줄(요청·응답)의 최대 바이트 수(줄바꿈 제외). 큰 결과는 산출물 파일로 넘긴다.
pub const MAX_FRAME: usize = 8 * 1024 * 1024;

/// 프레임을 읽거나 쓰다 난 오류.
#[derive(Debug)]
pub enum FrameError {
    /// 한 줄이 상한을 넘었다.
    TooLarge {
        /// 적용한 상한.
        limit: usize,
    },
    /// 입출력 오류.
    Io(io::Error),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { limit } => write!(f, "메시지 한 줄이 {limit} 바이트를 넘는다"),
            Self::Io(err) => write!(f, "IPC 입출력 오류: {err}"),
        }
    }
}

impl std::error::Error for FrameError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::TooLarge { .. } => None,
        }
    }
}

impl From<io::Error> for FrameError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// 한 줄을 읽는다. 끝에 닿았으면 `None`. 줄바꿈 없이 끝난 마지막 조각도 한 줄로 돌려준다.
///
/// # Errors
/// 상한을 넘으면 [`FrameError::TooLarge`], 읽기 실패면 [`FrameError::Io`].
pub fn read_frame<R: BufRead>(reader: &mut R, limit: usize) -> Result<Option<Vec<u8>>, FrameError> {
    let mut line = Vec::new();
    loop {
        let available = match reader.fill_buf() {
            Ok(buf) => buf,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err.into()),
        };
        if available.is_empty() {
            return Ok((!line.is_empty()).then_some(line));
        }
        let (chunk, found) = match available.iter().position(|&b| b == b'\n') {
            Some(at) => (&available[..at], true),
            None => (available, false),
        };
        if line.len() + chunk.len() > limit {
            return Err(FrameError::TooLarge { limit });
        }
        line.extend_from_slice(chunk);
        let used = chunk.len() + usize::from(found);
        reader.consume(used);
        if found {
            return Ok(Some(line));
        }
    }
}

/// 값을 JSON 한 줄로 쓰고 비운다. `serde_json` 의 압축 출력은 문자열 안의 줄바꿈을 이스케이프하므로
/// 한 메시지가 두 줄로 갈라지지 않는다.
///
/// # Errors
/// 직렬화 결과가 상한을 넘으면 [`FrameError::TooLarge`], 쓰기 실패면 [`FrameError::Io`].
pub fn write_frame<W: Write, T: serde::Serialize>(
    writer: &mut W,
    message: &T,
    limit: usize,
) -> Result<(), FrameError> {
    let mut line = encode(message)?;
    if line.len() > limit {
        return Err(FrameError::TooLarge { limit });
    }
    line.push(b'\n');
    writer.write_all(&line)?;
    writer.flush()?;
    Ok(())
}

pub(crate) fn encode<T: serde::Serialize>(message: &T) -> Result<Vec<u8>, FrameError> {
    serde_json::to_vec(message).map_err(|err| FrameError::Io(io::Error::other(err)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn reads_lines_and_trailing_fragment() {
        let mut r = BufReader::with_capacity(4, &b"{\"a\":1}\n{}\nlast"[..]);
        assert_eq!(
            read_frame(&mut r, 100).ok().flatten(),
            Some(b"{\"a\":1}".to_vec())
        );
        assert_eq!(read_frame(&mut r, 100).ok().flatten(), Some(b"{}".to_vec()));
        assert_eq!(
            read_frame(&mut r, 100).ok().flatten(),
            Some(b"last".to_vec())
        );
        assert!(matches!(read_frame(&mut r, 100), Ok(None)));
    }

    #[test]
    fn stops_at_limit_without_buffering_the_rest() {
        // 상한보다 훨씬 긴 줄: 상한 + 한 조각 이상 읽지 않고 멈춘다.
        let data = vec![b'x'; 1_000_000];
        let mut r = BufReader::with_capacity(64, &data[..]);
        assert!(matches!(
            read_frame(&mut r, 100),
            Err(FrameError::TooLarge { limit: 100 })
        ));
        // 정확히 상한인 줄은 받는다.
        let mut ok = vec![b'y'; 100];
        ok.push(b'\n');
        let mut r = BufReader::with_capacity(7, &ok[..]);
        assert_eq!(
            read_frame(&mut r, 100).ok().flatten().map(|l| l.len()),
            Some(100)
        );
    }

    #[test]
    fn writes_one_line_even_with_newlines_in_strings() {
        let mut out = Vec::new();
        assert!(write_frame(&mut out, &serde_json::json!({ "s": "a\nb" }), 100).is_ok());
        assert_eq!(out.iter().filter(|&&b| b == b'\n').count(), 1);
        assert!(matches!(
            write_frame(&mut Vec::new(), &"x".repeat(200), 100),
            Err(FrameError::TooLarge { .. })
        ));
    }
}
