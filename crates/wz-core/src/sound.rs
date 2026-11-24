//! `Sound_DX8` node support.
//!
//! WZ stores audio as a DirectShow `AM_MEDIA_TYPE` header followed by the raw
//! codec payload. The payload is either an MPEG-1 audio frame (extracted as-is)
//! or headerless PCM (wrapped in a WAV container on the way out).
//!
//! Ported from `Wz_Sound` / `Interop` in WzComparerR2.

use crate::error::Result;
use crate::reader::Slice;

/// How a sound payload should be interpreted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundType {
    /// MPEG layer 3 data; extract verbatim.
    Mp3,
    /// Headerless PCM; wrap in a RIFF/WAVE container.
    Pcm,
    /// Opaque blob with a nonsensical duration; this is how fonts are stored.
    Binary,
    /// Header we do not understand.
    Unknown,
}

/// Parsed `WAVEFORMATEX` (18 bytes, packed).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WaveFormatEx {
    pub format_tag: u16,
    pub channels: u16,
    pub samples_per_sec: u32,
    pub avg_bytes_per_sec: u32,
    pub block_align: u16,
    pub bits_per_sample: u16,
    pub cb_size: u16,
}

/// Byte length of a packed `WAVEFORMATEX`.
pub const WAVE_FORMAT_EX_SIZE: usize = 18;
/// Byte length of a packed `MPEGLAYER3WAVEFORMAT`.
pub const MPEG_LAYER3_WAVE_FORMAT_SIZE: usize = 30;

pub const WAVE_FORMAT_PCM: u16 = 0x0001;
pub const WAVE_FORMAT_MPEGLAYER3: u16 = 0x0055;

fn guid_eq(a: &[u8; 16], b: &[u8; 16]) -> bool {
    a == b
}

/// `{e436eb83-524f-11ce-9f53-0020af0ba770}` — `MEDIATYPE_Stream`
pub const MEDIATYPE_STREAM: [u8; 16] = [
    0x83, 0xeb, 0x36, 0xe4, 0x4f, 0x52, 0xce, 0x11, 0x9f, 0x53, 0x00, 0x20, 0xaf, 0x0b, 0xa7, 0x70,
];
/// `{e436eb87-524f-11ce-9f53-0020af0ba770}` — `MEDIASUBTYPE_MPEG1Audio`
pub const MEDIASUBTYPE_MPEG1_AUDIO: [u8; 16] = [
    0x87, 0xeb, 0x36, 0xe4, 0x4f, 0x52, 0xce, 0x11, 0x9f, 0x53, 0x00, 0x20, 0xaf, 0x0b, 0xa7, 0x70,
];
/// `{e436eb8b-524f-11ce-9f53-0020af0ba770}` — `MEDIASUBTYPE_WAVE`
pub const MEDIASUBTYPE_WAVE: [u8; 16] = [
    0x8b, 0xeb, 0x36, 0xe4, 0x4f, 0x52, 0xce, 0x11, 0x9f, 0x53, 0x00, 0x20, 0xaf, 0x0b, 0xa7, 0x70,
];

/// Everything read out of a `Sound_DX8` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundInfo {
    /// Offset of the payload, relative to the start of the owning `.img`.
    pub offset: u32,
    /// Payload length in bytes.
    pub data_len: u32,
    /// Duration in milliseconds (meaningless for `Binary`).
    pub ms: u32,
    /// `MEDIATYPE_Stream` GUID as stored on disk.
    pub major_type: [u8; 16],
    /// `MEDIASUBTYPE_*` GUID as stored on disk.
    pub subtype: [u8; 16],
    /// `true` when the header declares a format block we successfully decoded.
    pub has_format: bool,
    /// Present when [`has_format`](Self::has_format) is true.
    pub format: Option<WaveFormatEx>,
    /// `true` when the format block is `MPEGLAYER3WAVEFORMAT` sized.
    pub is_mpeg_layer3_format: bool,
}

impl SoundInfo {
    /// Classify the payload, mirroring `Wz_Sound.SoundType`.
    pub fn sound_type(&self) -> SoundType {
        if !guid_eq(&self.major_type, &MEDIATYPE_STREAM) {
            return SoundType::Unknown;
        }
        if guid_eq(&self.subtype, &MEDIASUBTYPE_MPEG1_AUDIO) {
            return SoundType::Mp3;
        }
        if guid_eq(&self.subtype, &MEDIASUBTYPE_WAVE) {
            if self.is_mpeg_layer3_format {
                return SoundType::Mp3;
            }
            if let Some(f) = self.format {
                if f.format_tag == WAVE_FORMAT_PCM {
                    // MapleStory stores fonts as "PCM" with a nonsensical
                    // duration equal to the byte length; that combination marks
                    // an opaque blob rather than audio.
                    if self.ms == 1000 && self.frequency() == self.data_len {
                        return SoundType::Binary;
                    }
                    return SoundType::Pcm;
                }
            }
        }
        SoundType::Unknown
    }

    /// Sample rate declared by the format block, or 0.
    pub fn frequency(&self) -> u32 {
        self.format.map(|f| f.samples_per_sec).unwrap_or(0)
    }

    /// Channel count declared by the format block, or 0.
    pub fn channels(&self) -> u16 {
        self.format.map(|f| f.channels).unwrap_or(0)
    }
}

/// Read a packed `WAVEFORMATEX` from `bytes`.
pub fn parse_wave_format_ex(bytes: &[u8]) -> Option<WaveFormatEx> {
    if bytes.len() < WAVE_FORMAT_EX_SIZE {
        return None;
    }
    let g = |o: usize| u16::from_le_bytes([bytes[o], bytes[o + 1]]);
    let d = |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    Some(WaveFormatEx {
        format_tag: g(0),
        channels: g(2),
        samples_per_sec: d(4),
        avg_bytes_per_sec: d(8),
        block_align: g(12),
        bits_per_sample: g(14),
        cb_size: g(16),
    })
}

/// A `WAVEFORMATEX` is only accepted if its declared size matches the buffer,
/// which is how WzComparerR2 tells PCM apart from MP3 without the GUIDs.
pub fn looks_like_wave_format_ex(bytes: &[u8], f: &WaveFormatEx) -> bool {
    bytes.len() == f.cb_size as usize + WAVE_FORMAT_EX_SIZE
        || (bytes.len() == f.cb_size as usize && f.format_tag == WAVE_FORMAT_MPEGLAYER3)
}

/// Read the raw payload bytes described by `info` from `img`.
pub fn read_payload(img: &mut Slice, info: &SoundInfo) -> Result<Vec<u8>> {
    img.read_vec_at(info.offset as u64, info.data_len as usize)
}

/// Wrap headerless PCM in a minimal 44 byte RIFF/WAVE container.
pub fn wrap_pcm_wav(format: &WaveFormatEx, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((payload.len() + 36) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&format.format_tag.to_le_bytes());
    out.extend_from_slice(&format.channels.to_le_bytes());
    out.extend_from_slice(&format.samples_per_sec.to_le_bytes());
    out.extend_from_slice(&format.avg_bytes_per_sec.to_le_bytes());
    out.extend_from_slice(&format.block_align.to_le_bytes());
    out.extend_from_slice(&format.bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// File extension WZ-Dumper gives this sound.
///
/// Faithful to `WzExtractor.GetSoundExtension`, including its ordering quirk:
/// a node whose *name* contains `sound` is always written as `.mp3`, even when
/// the payload is not MP3, and the `sound` check is case sensitive.
pub fn extension_for(info: &SoundInfo, node_name: &str) -> &'static str {
    if info.sound_type() == SoundType::Mp3 || node_name.contains("sound") {
        return ".mp3";
    }
    if info.sound_type() == SoundType::Binary && node_name.eq_ignore_ascii_case("FONT_DATA") {
        return ".ttf";
    }
    if info.sound_type() == SoundType::Pcm {
        return ".wav";
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm_info(ms: u32, data_len: u32) -> SoundInfo {
        SoundInfo {
            offset: 0,
            data_len,
            ms,
            major_type: MEDIATYPE_STREAM,
            subtype: MEDIASUBTYPE_WAVE,
            has_format: true,
            format: Some(WaveFormatEx {
                format_tag: WAVE_FORMAT_PCM,
                channels: 1,
                samples_per_sec: 22050,
                ..Default::default()
            }),
            is_mpeg_layer3_format: false,
        }
    }

    /// A "PCM" blob whose sample rate equals its byte count: MapleStory's marker
    /// for an opaque payload (fonts) rather than audio.
    fn font_info(data_len: u32) -> SoundInfo {
        SoundInfo {
            ms: 1000,
            format: Some(WaveFormatEx {
                format_tag: WAVE_FORMAT_PCM,
                channels: 1,
                samples_per_sec: data_len,
                ..Default::default()
            }),
            ..pcm_info(1000, data_len)
        }
    }

    #[test]
    fn pcm_vs_binary_classification() {
        assert_eq!(pcm_info(500, 1000).sound_type(), SoundType::Pcm);
        assert_eq!(font_info(1000).sound_type(), SoundType::Binary);
    }

    #[test]
    fn mpeg_subtype_wins_over_format_block() {
        let mut i = font_info(1000);
        i.subtype = MEDIASUBTYPE_MPEG1_AUDIO;
        assert_eq!(i.sound_type(), SoundType::Mp3);
    }

    #[test]
    fn extension_quirks_are_preserved() {
        // A binary blob whose name contains "sound" still becomes .mp3.
        assert_eq!(extension_for(&font_info(1000), "BT_sound"), ".mp3");
        assert_eq!(extension_for(&font_info(1000), "FONT_DATA"), ".ttf");
        assert_eq!(extension_for(&pcm_info(500, 1000), "some_pcm"), ".wav");

        // A sound whose header we could not classify gets no extension at all,
        // unless its name mentions sound.
        let mut unknown = pcm_info(500, 1000);
        unknown.format = None;
        assert_eq!(extension_for(&unknown, "opaque"), "");
        assert_eq!(extension_for(&unknown, "opaque_sound"), ".mp3");
    }

    #[test]
    fn wav_header_round_trips() {
        let info = pcm_info(500, 4);
        let wav = wrap_pcm_wav(info.format.as_ref().unwrap(), &[1, 2, 3, 4]);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 48);
    }

    #[test]
    fn guid_bytes_match_text_form() {
        // First three GUID fields are little endian on the wire.
        assert_eq!(MEDIATYPE_STREAM[0], 0x83);
        assert!(guid_eq(&MEDIATYPE_STREAM, &MEDIATYPE_STREAM));
    }
}
