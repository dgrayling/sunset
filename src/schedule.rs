//! Pure schedule logic: which temperature applies at a given time of day.

use anyhow::{Result, bail};
use chrono::{NaiveTime, Timelike};
use std::time::Duration;

const DAY_SECS: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub time: NaiveTime,
    pub temp: u32,
    /// Fade starts at `time` and reaches `temp` after this long.
    pub fade: Duration,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    /// Sorted by time, no duplicates.
    points: Vec<Point>,
    /// Used when there are no points.
    default_temp: u32,
}

impl Schedule {
    pub fn new(mut points: Vec<Point>, default_temp: u32) -> Result<Self> {
        points.sort_by_key(|p| p.time);
        for w in points.windows(2) {
            if w[0].time == w[1].time {
                bail!("two points share the time {}", w[0].time.format("%H:%M"));
            }
        }
        // A fade must finish before the next point starts, otherwise the next
        // fade would begin from a temperature that was never reached.
        let n = points.len();
        for (i, p) in points.iter().enumerate() {
            let fade = p.fade.as_secs() as i64;
            let gap = if n == 1 {
                DAY_SECS
            } else {
                let next = &points[(i + 1) % n];
                (secs(next.time) - secs(p.time)).rem_euclid(DAY_SECS)
            };
            if fade > gap {
                bail!(
                    "the fade at {} ({}) runs past the next point",
                    p.time.format("%H:%M"),
                    humantime::format_duration(p.fade)
                );
            }
        }
        Ok(Self { points, default_temp })
    }

    #[cfg(test)]
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// Temperature in Kelvin at time-of-day `now`.
    pub fn temp_at(&self, now: NaiveTime) -> u32 {
        let Some(idx) = self.current_index(now) else {
            return self.default_temp;
        };
        let n = self.points.len();
        let cur = &self.points[idx];
        let prev = &self.points[(idx + n - 1) % n];

        let elapsed = (secs(now) - secs(cur.time)).rem_euclid(DAY_SECS) as f64
            + now.nanosecond() as f64 / 1e9;
        let fade = cur.fade.as_secs_f64();
        if fade > 0.0 && elapsed < fade {
            let t = elapsed / fade;
            (prev.temp as f64 + (cur.temp as f64 - prev.temp as f64) * t).round() as u32
        } else {
            cur.temp
        }
    }

    /// The next point to start strictly after `now` (wrapping past midnight).
    pub fn next_point(&self, now: NaiveTime) -> Option<&Point> {
        let now = secs(now);
        self.points
            .iter()
            .find(|p| secs(p.time) > now)
            .or_else(|| self.points.first())
    }

    /// Index of the most recent point at or before `now`, wrapping to the
    /// last point of the previous day.
    fn current_index(&self, now: NaiveTime) -> Option<usize> {
        if self.points.is_empty() {
            return None;
        }
        let now = secs(now);
        Some(
            self.points
                .iter()
                .rposition(|p| secs(p.time) <= now)
                .unwrap_or(self.points.len() - 1),
        )
    }
}

fn secs(t: NaiveTime) -> i64 {
    t.num_seconds_from_midnight() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> NaiveTime {
        NaiveTime::parse_from_str(s, "%H:%M").unwrap()
    }

    fn p(time: &str, temp: u32, fade_mins: u64) -> Point {
        Point { time: t(time), temp, fade: Duration::from_secs(fade_mins * 60) }
    }

    fn sample() -> Schedule {
        Schedule::new(
            vec![p("19:00", 4500, 60), p("07:00", 6500, 30), p("22:00", 3400, 0)],
            6500,
        )
        .unwrap()
    }

    #[test]
    fn empty_uses_default() {
        let s = Schedule::new(vec![], 5000).unwrap();
        assert_eq!(s.temp_at(t("12:00")), 5000);
        assert!(s.next_point(t("12:00")).is_none());
    }

    #[test]
    fn single_point_is_constant() {
        let s = Schedule::new(vec![p("09:00", 4000, 30)], 6500).unwrap();
        assert_eq!(s.temp_at(t("03:00")), 4000);
        assert_eq!(s.temp_at(t("09:15")), 4000);
    }

    #[test]
    fn steady_state_between_points() {
        let s = sample();
        assert_eq!(s.temp_at(t("12:00")), 6500);
        assert_eq!(s.temp_at(t("20:30")), 4500);
    }

    #[test]
    fn mid_fade_interpolates() {
        let s = sample();
        assert_eq!(s.temp_at(t("19:00")), 6500);
        assert_eq!(s.temp_at(t("19:30")), 5500);
        assert_eq!(s.temp_at(t("07:15")), 4950);
    }

    #[test]
    fn zero_fade_switches_instantly() {
        let s = sample();
        assert_eq!(s.temp_at(t("21:59")), 4500);
        assert_eq!(s.temp_at(t("22:00")), 3400);
    }

    #[test]
    fn wraps_past_midnight() {
        let s = sample();
        assert_eq!(s.temp_at(t("00:00")), 3400);
        assert_eq!(s.temp_at(t("06:59")), 3400);
        assert_eq!(s.next_point(t("23:00")).unwrap().time, t("07:00"));
    }

    #[test]
    fn fade_spanning_midnight() {
        let s = Schedule::new(vec![p("12:00", 6500, 0), p("23:30", 3500, 60)], 6500).unwrap();
        assert_eq!(s.temp_at(t("00:00")), 5000);
        assert_eq!(s.temp_at(t("00:30")), 3500);
    }

    #[test]
    fn rejects_duplicates_and_overlong_fades() {
        assert!(Schedule::new(vec![p("07:00", 6500, 0), p("07:00", 3000, 0)], 6500).is_err());
        assert!(Schedule::new(vec![p("07:00", 6500, 120), p("08:00", 3000, 0)], 6500).is_err());
    }
}
