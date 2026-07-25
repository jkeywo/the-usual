use serde::{Deserialize, Serialize};

/// The authoritative simulation interval. Presentation speed changes how
/// quickly ticks are consumed, never this value.
pub const TICK_DURATION_MS: u64 = 250;

/// The number of ticks that advance the in-world clock by one minute. One
/// in-world minute per tick makes a full day 1440 ticks; the value is a fixed
/// simulation semantic, unrelated to presentation speed.
pub const TICKS_PER_IN_WORLD_MINUTE: u64 = 1;

pub(crate) const MINUTES_PER_DAY: u32 = 24 * 60;

/// A wall-clock time of day within a single 24-hour village day. The clock is
/// deterministic: it is a pure function of the tick and the scenario's authored
/// starting time, never of presentation speed.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
}

impl TimeOfDay {
    /// Builds a time of day from minutes since midnight, wrapping across a day.
    #[must_use]
    pub fn from_minute_of_day(minutes: u32) -> Self {
        let minutes = minutes % MINUTES_PER_DAY;
        Self {
            hour: (minutes / 60) as u8,
            minute: (minutes % 60) as u8,
        }
    }

    /// Minutes elapsed since midnight.
    #[must_use]
    pub fn minute_of_day(self) -> u32 {
        u32::from(self.hour) * 60 + u32::from(self.minute)
    }
}

pub(crate) fn default_start_time_of_day() -> TimeOfDay {
    TimeOfDay { hour: 8, minute: 0 }
}

/// The King's Head opens in the early evening. The social charge of its corner
/// seat only applies while the pub is open.
pub const PUB_OPENS_AT: TimeOfDay = TimeOfDay {
    hour: 17,
    minute: 0,
};

/// A resident on the ground floor at or beyond this column is inside the pub
/// region, and so may witness what happens there.
pub(crate) const PUB_REGION_MIN_X: i32 = 20;
