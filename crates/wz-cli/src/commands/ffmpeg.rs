//! 외부 ffmpeg 로 애니메이션을 동영상으로 만든다(원본 `FFmpegEncoder`, #106).
//!
//! 원본은 이름 있는 파이프(`\\.\pipe\…`)로 BGRA 프레임을 흘려 보낸다. 여기서는 같은 바이트를 ffmpeg
//! 의 표준 입력(`pipe:0`)으로 보낸다. 인자 형식의 `%i` 는 `pipe:0` 이 된다.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// 원본 `FFmpegEncoder.DefaultExecutionFileName`.
pub const DEFAULT_FFMPEG: &str = "ffmpeg";

/// 원본 `FFmpegEncoder.DefaultArgumentFormat`(H.264 mp4).
pub const DEFAULT_FFMPEG_ARGS: &str = r#"-y -f rawvideo -pixel_format bgra -s %w*%h -r 1000/%t -i "%i" -vf "crop=trunc(iw/2)*2:trunc(ih/2)*2" -vcodec libx264 -pix_fmt yuv420p "%o""#;

/// 원본 `SubstituteParams`: `%i`·`%w`·`%h`·`%t`·`%o`·`%%`. 그 밖의 `%` 는 그대로 둔다.
pub fn substitute(
    format: &str,
    input: &str,
    width: u32,
    height: u32,
    delay_ms: u32,
    output: &str,
) -> String {
    let mut out = String::with_capacity(format.len());
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('i') => out.push_str(input),
            Some('w') => out.push_str(&width.to_string()),
            Some('h') => out.push_str(&height.to_string()),
            Some('t') => out.push_str(&delay_ms.to_string()),
            Some('o') => out.push_str(output),
            Some('%') => out.push('%'),
            // 원본 정규식 `%[iwhto%]` 에 걸리지 않는 `%` 는 그대로 둔다.
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

/// 명령줄 문자열을 인자로 나눈다. 공백으로 나누고, 큰따옴표 안의 공백은 인자에 남긴다(따옴표는
/// 뺀다). 원본은 이 문자열을 `ProcessStartInfo.Arguments` 로 넘겨 Windows 규칙으로 나눈다.
#[must_use]
pub fn split_args(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut has = false;
    for c in line.chars() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                has = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has {
                    args.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        args.push(cur);
    }
    args
}

/// ffmpeg 에 넘길 인자: 형식을 [`split_args`] 로 나눈 뒤 각 인자에 [`substitute`] 한다(`%i` = `pipe:0`).
#[must_use]
pub fn build_args(
    args_format: &str,
    width: u32,
    height: u32,
    step_ms: u32,
    output: &str,
) -> Vec<String> {
    split_args(args_format)
        .iter()
        .map(|arg| substitute(arg, "pipe:0", width, height, step_ms, output))
        .collect()
}

/// ffmpeg 를 띄워 RGBA8 프레임(고정 간격 `step_ms`)을 BGRA 로 보내고 끝날 때까지 기다린다.
///
/// # Errors
///
/// ffmpeg 를 띄우지 못하거나, 쓰는 중 끊기거나, 0 이 아닌 코드로 끝나면 오류 문자열(ffmpeg 표준
/// 오류의 끝부분 포함).
pub fn encode_with_ffmpeg(
    bin: &str,
    args_format: &str,
    width: u32,
    height: u32,
    step_ms: u32,
    frames: &[&[u8]],
    out: &Path,
) -> Result<(), String> {
    // 인자 형식을 먼저 나누고 나서 값을 넣는다. 경로에 든 공백·큰따옴표가 인자를 나누지 않는다.
    let output = out.to_string_lossy();
    let args = build_args(args_format, width, height, step_ms, &output);
    let mut child = Command::new(bin)
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("ffmpeg 을 실행하지 못했다 ({bin}): {err}"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "ffmpeg 표준 입력을 열지 못했다".to_owned())?;
    // 표준 오류를 다른 스레드에서 읽어야 ffmpeg 이 오류를 쓰다 막히지 않는다.
    let stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut stderr) = stderr {
            let _ = std::io::Read::read_to_string(&mut stderr, &mut text);
        }
        text
    });
    let mut write_err = None;
    let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
    for frame in frames {
        bgra.clear();
        for px in frame.as_chunks::<4>().0 {
            bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
        if let Err(err) = stdin.write_all(&bgra) {
            write_err = Some(err);
            break;
        }
    }
    drop(stdin);
    let status = child
        .wait()
        .map_err(|err| format!("ffmpeg 을 기다리지 못했다: {err}"))?;
    let log = reader.join().unwrap_or_default();
    let tail: String = {
        let lines: Vec<&str> = log.lines().collect();
        lines[lines.len().saturating_sub(5)..].join("\n")
    };
    if !status.success() {
        return Err(format!("ffmpeg 이 실패했다 ({status}):\n{tail}"));
    }
    if let Some(err) = write_err {
        return Err(format!("ffmpeg 에 프레임을 보내지 못했다: {err}\n{tail}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes_like_the_original() {
        let line = substitute(DEFAULT_FFMPEG_ARGS, "pipe:0", 10, 20, 30, "a b.mp4");
        assert!(line.contains("-s 10*20 -r 1000/30 -i \"pipe:0\""), "{line}");
        assert!(line.ends_with("\"a b.mp4\""), "{line}");
        assert_eq!(substitute("100%% %q", "", 0, 0, 0, ""), "100% %q");
    }

    #[test]
    fn splits_quoted_arguments() {
        assert_eq!(
            split_args(r#"-i "pipe:0" -vf "crop=a:b"  "out file.mp4" """#),
            ["-i", "pipe:0", "-vf", "crop=a:b", "out file.mp4", ""]
        );
    }

    #[test]
    fn output_path_keeps_spaces_and_quotes() {
        let path = r#"/tmp/my anim "quoted".mp4"#;
        let args = build_args(DEFAULT_FFMPEG_ARGS, 4, 2, 30, path);
        assert_eq!(args.last().map(String::as_str), Some(path));
        assert!(args.iter().any(|a| a == "pipe:0"));
        assert!(args.iter().any(|a| a == "4*2"));
    }
}
