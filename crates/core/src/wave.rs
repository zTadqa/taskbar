//! Keep the attack of a short beat even between reports to the compositor.
pub const BANDS: usize = 5;

#[derive(Default)]
pub struct Wave {
    levels: [f32; BANDS],
    sent: [f32; BANDS],
    skip: bool,
}

impl Wave {
    /// Sample every 33 ms, report at most every other sample. Compare with the last
    /// report so a slow change adds up. A bar travels about 21 pixels at 125%.
    pub fn sample(&mut self, bands: [f32; BANDS]) -> Option<[f32; BANDS]> {
        for (v, n) in self.levels.iter_mut().zip(bands) {
            *v = if n > *v { *v + (n - *v) * 0.65 } else { *v * 0.80 + n * 0.20 };
        }
        if std::mem::take(&mut self.skip) {
            return None;
        }
        let mut next = self.sent;
        if self.levels.iter().all(|v| *v < 0.01) {
            self.levels = [0.0; BANDS];
            next = self.levels;
        } else {
            for (target, v) in next.iter_mut().zip(self.levels) {
                if (v - *target).abs() >= 0.015 {
                    *target = v;
                }
            }
        }
        if next == self.sent {
            return None;
        }
        self.sent = next;
        self.skip = self.sent != [0.0; BANDS];
        Some(self.sent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beats_survive_between_reports_and_silence_settles_once() {
        let mut w = Wave::default();
        let quiet = [0.0; BANDS];
        assert_eq!(w.sample(quiet), None);
        assert_eq!(w.sample([1.0; BANDS]), Some([0.65; BANDS]));
        assert_eq!(w.sample([1.0; BANDS]), None);
        assert!(w.sample(quiet).unwrap()[0] > 0.65);
        let tail: Vec<_> = (0..100).filter_map(|_| w.sample(quiet)).collect();
        assert_eq!(tail.last(), Some(&quiet));
        assert_eq!(tail.iter().filter(|v| **v == quiet).count(), 1);
        assert!(w.sample([1.0; BANDS]).is_some());
    }

    #[test]
    fn active_music_reports_half_the_samples_and_ignores_jitter_in_other_bands() {
        let mut w = Wave::default();
        let reports: Vec<_> = (0..30).filter_map(|i| w.sample([if i % 4 < 2 { 1.0 } else { 0.0 }, 0.012, 0.0, 0.0, 0.0])).collect();
        assert_eq!(reports.len(), 15);
        assert!(reports.iter().all(|v| v[1] == 0.0));
    }

    #[test]
    fn tiny_changes_accumulate_but_steady_sound_stops_waking_the_ui() {
        let mut w = Wave::default();
        for _ in 0..20 {
            w.sample([0.5; BANDS]);
        }
        assert_eq!(w.sample([0.5; BANDS]), None);
        let mut bands = [0.5; BANDS];
        assert!((1..=10).any(|_| {
            bands[4] += 0.003;
            w.sample(bands).is_some()
        }));
    }
}
