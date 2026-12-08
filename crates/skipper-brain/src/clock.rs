//! Where the time comes from, so tests can say what time it is.

use jiff::ZonedDateTime;

pub trait Clock: Send + Sync {
    /// Now, in the user's time zone.
    fn now(&self) -> ZonedDateTime;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> ZonedDateTime {
        ZonedDateTime::now()
    }
}

/// A clock that moves only when told to. In UTC.
#[cfg(test)]
pub struct FakeClock(std::sync::Mutex<i64>);

#[cfg(test)]
impl FakeClock {
    pub fn at(year: i16, month: i8, day: i8, hour: u8, minute: u8) -> FakeClock {
        let moment = jiff::civil::date(year, month, day)
            .at(hour as i8, minute as i8, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap();
        FakeClock(std::sync::Mutex::new(moment.timestamp().as_second()))
    }

    pub fn advance(&self, by: std::time::Duration) {
        *self.0.lock().unwrap() += by.as_secs() as i64;
    }
}

#[cfg(test)]
impl Clock for FakeClock {
    fn now(&self) -> ZonedDateTime {
        let second = *self.0.lock().unwrap();
        let moment = jiff::Timestamp::from_second(second).unwrap();
        ZonedDateTime::new(moment, jiff::tz::TimeZone::UTC)
    }
}
