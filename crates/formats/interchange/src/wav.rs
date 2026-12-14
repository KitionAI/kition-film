//! WAVE and AIFF payloads for AAF and OMF exchange.
pub use kition_media_source::pcm::interchange::{aiff_file, aiff_header, parse_aiff, parse_wav, wav_file, wav_header};

#[cfg(test)]
mod tests {
    /// A mutated EDL whose clip ran for days produced an OMF descriptor for more than 4 GiB of
    /// PCM: the RIFF size field overflowed ("attempt to add with overflow").
    #[test]
    fn huge_wav_header_saturates() {
        let h = super::wav_header(u32::MAX, 2, u32::MAX, 24);
        assert_eq!(&h[4..8], &u32::MAX.to_le_bytes());
    }

    use super::*;

    #[test]
    fn wav_and_aiff_round_trip() {
        let pcm: Vec<u8> = (0..48u8).collect(); // 8 stereo 24-bit frames
        let w = wav_file(&pcm, 2, 48_000, 24);
        assert_eq!(parse_wav(&w), Some((pcm.clone(), 2, 48_000, 24)));
        let a = aiff_file(&pcm, 2, 44_100, 24);
        assert_eq!(parse_aiff(&a), Some((pcm.clone(), 2, 44_100, 24)));
        let p16: Vec<u8> = (0..32u8).collect();
        assert_eq!(parse_aiff(&aiff_file(&p16, 1, 96_000, 16)), Some((p16, 1, 96_000, 16)));
        assert!(parse_wav(b"RIFF").is_none());
        assert!(parse_aiff(&a[..30]).is_none());
        for cut in 0..w.len() {
            let _ = parse_wav(&w[..cut]);
            let _ = parse_aiff(&a[..cut.min(a.len())]);
        }
    }
}
