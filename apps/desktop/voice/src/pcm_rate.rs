//! The rates a call carried as raw PCM meets: this side's 48 kHz mono to the
//! call's 16 kHz, and the far side's 16 kHz back to 48 kHz stereo.

/// 10 ms of this side's 48 kHz mono as 16 kHz: each three samples averaged.
pub fn decimated(frame: &[i16]) -> Vec<i16> {
    frame.chunks(3).map(|c| (c.iter().map(|&s| s as i32).sum::<i32>() / c.len() as i32) as i16).collect()
}

/// 60 ms of the far side's 16 kHz mono as six 10 ms frames of 48 kHz stereo.
pub fn upsampled(frame: &[i16]) -> Vec<Vec<i16>> {
    let mut mono = Vec::with_capacity(frame.len() * 3);
    for (i, &s) in frame.iter().enumerate() {
        let next = frame.get(i + 1).copied().unwrap_or(s) as i32;
        let s = s as i32;
        mono.extend([s, s + (next - s) / 3, s + 2 * (next - s) / 3].map(|v| v as i16));
    }
    mono.chunks(480).map(|c| c.iter().flat_map(|&s| [s, s]).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rates_meet_in_frames_of_the_right_size() {
        let ten_ms = vec![300i16; 480];
        assert_eq!(decimated(&ten_ms).len(), 160);
        assert!(decimated(&ten_ms).iter().all(|&s| s == 300));
        let sixty_ms: Vec<i16> = (0..960).map(|i| (i % 100) as i16).collect();
        let frames = upsampled(&sixty_ms);
        assert_eq!(frames.len(), 6);
        assert!(frames.iter().all(|f| f.len() == 960), "10 ms of stereo each");
        assert_eq!((frames[0][0], frames[0][1]), (0, 0), "the same sample on both channels");
    }
}
