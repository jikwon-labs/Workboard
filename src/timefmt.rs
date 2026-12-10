// Between Unix timestamps (what tasks, messages and reminders store) and
// this computer's local dates and times (what people see and type).

use crate::model::{now_ts, parse_time_of_day, today};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, Offset, TimeZone};

/// A timestamp in local time. None only when it's out of range.
pub fn local(ts: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp(ts, 0).map(|d| d.with_timezone(&Local))
}

/// The local day a timestamp falls on (today when it's out of range).
pub fn local_date(ts: i64) -> NaiveDate {
    local(ts).map(|d| d.date_naive()).unwrap_or_else(today)
}

/// The timestamp of a local date and time. When the clocks go back and the
/// time happens twice, the first one; when they go forward over it, the
/// time the clock would have shown without the jump (2:30 becomes 3:30), so
/// a reminder set then still comes, just after the change. None only when
/// it's out of range.
pub fn local_ts(d: NaiveDate, t: NaiveTime) -> Option<i64> {
    local_ts_in(&Local, d, t)
}

/// `local_ts` in any time zone (tests use one with a clock change).
fn local_ts_in<Tz: TimeZone>(tz: &Tz, d: NaiveDate, t: NaiveTime) -> Option<i64> {
    let at = d.and_time(t);
    if let Some(x) = tz.from_local_datetime(&at).earliest() {
        return Some(x.timestamp());
    }
    // skipped: read with the offset in force just before the jump (no
    // clock change skips more than a day)
    let before = tz
        .from_local_datetime(&(at - Duration::days(1)))
        .earliest()?;
    let off = before.offset().fix().local_minus_utc() as i64;
    Some(at.and_utc().timestamp() - off)
}

/// 9:00, when reminders and typed hours land without a time of their own.
pub fn nine_am() -> NaiveTime {
    NaiveTime::from_hms_opt(9, 0, 0).unwrap_or_default()
}

/// A local date and a typed time ("14:30", "2pm", ...) as a timestamp:
/// 9:00 when the time isn't one (now only for a day out of range).
pub fn reminder_ts(d: NaiveDate, time: &str) -> i64 {
    let t = parse_time_of_day(time).unwrap_or_else(nine_am);
    local_ts(d, t).unwrap_or_else(now_ts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;

    #[test]
    fn a_timestamp_and_its_local_day_and_time_go_both_ways() {
        let d = NaiveDate::from_ymd_opt(2026, 3, 14).unwrap();
        let t = NaiveTime::from_hms_opt(15, 9, 0).unwrap();
        let ts = local_ts(d, t).unwrap();
        assert_eq!(local_date(ts), d);
        let back = local(ts).unwrap();
        assert_eq!((back.hour(), back.minute()), (15, 9));
        // out of range: today, not a panic
        assert_eq!(local(i64::MAX), None);
        assert_eq!(local_date(i64::MAX), today());
    }

    #[test]
    fn a_reminder_time_is_read_the_way_people_type_it() {
        let d = NaiveDate::from_ymd_opt(2026, 3, 14).unwrap();
        let at = |h, m| local_ts(d, NaiveTime::from_hms_opt(h, m, 0).unwrap()).unwrap();
        assert_eq!(reminder_ts(d, "14:30"), at(14, 30));
        assert_eq!(reminder_ts(d, " 2:30 pm "), at(14, 30));
        assert_eq!(reminder_ts(d, "7"), at(7, 0));
        // not a time: 9:00 that day
        assert_eq!(reminder_ts(d, ""), at(9, 0));
        assert_eq!(reminder_ts(d, "soon"), at(9, 0));
        assert_eq!(reminder_ts(d, "25:00"), at(9, 0));
    }

    /// A zone an hour behind UTC that goes forward to UTC at 2:00 on
    /// 2026-03-08 (2:00-2:59 doesn't happen that day) and back at 2:00 on
    /// 2026-11-01 (1:00-1:59 happens twice).
    #[derive(Clone, Copy, Debug)]
    struct Shifting;

    impl Shifting {
        fn summer_utc(at: chrono::NaiveDateTime) -> bool {
            // the changes at 3:00 UTC (spring) and 2:00 UTC (fall)
            let on = NaiveDate::from_ymd_opt(2026, 3, 8)
                .unwrap()
                .and_hms_opt(3, 0, 0)
                .unwrap();
            let off = NaiveDate::from_ymd_opt(2026, 11, 1)
                .unwrap()
                .and_hms_opt(2, 0, 0)
                .unwrap();
            at >= on && at < off
        }
    }

    impl TimeZone for Shifting {
        type Offset = chrono::FixedOffset;
        fn from_offset(_: &chrono::FixedOffset) -> Self {
            Shifting
        }
        fn offset_from_local_date(
            &self,
            _: &NaiveDate,
        ) -> chrono::LocalResult<chrono::FixedOffset> {
            unimplemented!()
        }
        fn offset_from_local_datetime(
            &self,
            local: &chrono::NaiveDateTime,
        ) -> chrono::LocalResult<chrono::FixedOffset> {
            let winter = chrono::FixedOffset::west_opt(3600).unwrap();
            let summer = chrono::FixedOffset::east_opt(0).unwrap();
            let fits = |o: chrono::FixedOffset| {
                let utc = *local - Duration::seconds(o.local_minus_utc() as i64);
                (Self::summer_utc(utc) == (o == summer)).then_some(o)
            };
            match (fits(winter), fits(summer)) {
                // the earlier moment first, as chrono's zones give them
                (Some(w), Some(s)) => chrono::LocalResult::Ambiguous(s, w),
                (Some(a), None) | (None, Some(a)) => chrono::LocalResult::Single(a),
                (None, None) => chrono::LocalResult::None,
            }
        }
        fn offset_from_utc_date(&self, _: &NaiveDate) -> chrono::FixedOffset {
            unimplemented!()
        }
        fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> chrono::FixedOffset {
            if Self::summer_utc(*utc) {
                chrono::FixedOffset::east_opt(0).unwrap()
            } else {
                chrono::FixedOffset::west_opt(3600).unwrap()
            }
        }
    }

    /// A time the clocks skip lands just after the change (2:30 is 3:30)
    /// instead of failing (reminders then came at once or not at all); one
    /// that happens twice is the first.
    #[test]
    fn a_time_the_clocks_skip_lands_after_the_change() {
        let hm = |h, m| NaiveTime::from_hms_opt(h, m, 0).unwrap();
        let utc = |d: NaiveDate, h, m| d.and_time(hm(h, m)).and_utc().timestamp();
        let spring = NaiveDate::from_ymd_opt(2026, 3, 8).unwrap();
        assert_eq!(
            local_ts_in(&Shifting, spring, hm(1, 30)),
            Some(utc(spring, 2, 30))
        );
        assert_eq!(
            local_ts_in(&Shifting, spring, hm(2, 30)),
            Some(utc(spring, 3, 30)),
            "skipped: as 3:30"
        );
        assert_eq!(
            local_ts_in(&Shifting, spring, hm(3, 30)),
            Some(utc(spring, 3, 30))
        );
        let fall = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        assert_eq!(
            local_ts_in(&Shifting, fall, hm(1, 30)),
            Some(utc(fall, 1, 30)),
            "twice: the first"
        );
    }
}
