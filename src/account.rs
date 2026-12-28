//! 계정 전체에서 쓴 양. 채팅·클라우드·Claude Code·Cowork가 함께 쓰는 한도의 변화로 계산한다.
//!
//! 채팅과 클라우드 세션은 토큰 기록을 PC에 남기지 않지만, 한도 사용률에는 모두 반영된다.
//! 주간 한도의 사용률이 기준이고, 같은 양에도 더 크게 움직이는 5시간 한도로 오늘 값을 다듬는다.

use crate::format;

/// 주간 한도의 `Limit::id`
pub const WEEKLY: &str = "seven_day";
/// 5시간 한도의 `Limit::id`
pub const SESSION: &str = "five_hour";
const HOUR: i64 = 3600;
const WEEK: i64 = 7 * 24 * HOUR;
/// 주간 한도가 이만큼은 늘어야 5시간 한도와의 비율을 믿는다. 사용률이 1% 단위로 오기 때문이다.
const ENOUGH: f64 = 3.0;

/// 어느 시각에 확인한 한도 사용률
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub ts: i64,
    pub used: f64,
    pub resets_at: Option<i64>,
}

/// 주간 한도를 100으로 본 사용량
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccountUsage {
    pub today: f64,
    pub week: f64,
    /// 오늘 0시부터가 아니라면 `today`를 세기 시작한 시각
    pub today_since: Option<i64>,
    /// 5시간 한도로 다듬은 `today`는 추정치다.
    pub today_estimated: bool,
}

/// `from`부터 `to`까지 쓴 양
#[derive(Clone, Copy, Debug)]
struct Step {
    from: i64,
    to: i64,
    more: f64,
}

/// 두 기록은 시간순이어야 한다. `today`와 `week`는 각 기간이 시작하는 시각이다.
pub fn usage(weekly: &[Reading], session: &[Reading], today: i64, week: i64) -> Option<AccountUsage> {
    let first = weekly.first()?;
    let steps = steps(weekly, WEEK);
    // 첫 확인 전에도 이번 주 한도는 0에서 시작했다. 언제 썼는지는 모르므로 고르게 나눈다.
    let start = first.resets_at.map_or(first.ts, |r| r - WEEK);
    let before = Step { from: start.min(first.ts), to: first.ts, more: first.used };
    let mut out = AccountUsage {
        today: sum(&steps, today),
        week: sum(&steps, week) + before.since(week),
        today_since: None,
        today_estimated: false,
    };
    let counted = today.max(first.ts);
    if first.ts > today {
        if start >= today {
            out.today += first.used;
        } else {
            out.today_since = Some(first.ts);
        }
    }
    // 5시간 한도를 오늘 세기 시작한 때부터 함께 확인했을 때만 다듬을 수 있다.
    if let Some(s) = session.first().filter(|s| s.ts <= counted + 60)
        && let Some(rate) = rate(&steps, session, week)
    {
        let finer = rate * sum(&self::steps(session, 5 * HOUR), counted);
        let measured = sum(&steps, counted);
        // 위젯이 꺼진 사이에 지나간 5시간 구간은 보이지 않는다. 그때는 주간 한도의 값을 그대로 쓴다.
        if finer > measured - 1.0 {
            out.today += finer.min(measured + 1.0) - measured;
            out.today_estimated = true;
        }
        // 첫 확인 때의 5시간 구간은 시작 시각을 알 수 있어, 그 전에 쓴 양도 오늘에 넣는다.
        if out.today_since.is_some()
            && let Some(start) =
                s.resets_at.map(|r| r - 5 * HOUR).filter(|t| *t < s.ts && s.ts - t <= 5 * HOUR)
        {
            let early = Step { from: start, to: s.ts, more: (rate * s.used).min(first.used) };
            out.today += early.since(today);
            out.today_since = Some(start).filter(|t| *t > today);
            out.today_estimated = true;
        }
    }
    out.week = out.week.max(out.today);
    Some(out)
}

/// 5시간 한도 1%가 주간 한도 몇 %인지. 둘 다 이어서 확인한 구간만 비교한다.
fn rate(weekly: &[Step], session: &[Reading], since: i64) -> Option<f64> {
    let (mut w, mut s) = (0.0, 0.0);
    let steps = steps(session, 5 * HOUR);
    let (mut i, mut j) = (0, 0);
    // 기록이 시간순이라 한 번만 훑는다.
    let take = |list: &[Step], at: &mut usize, to: i64| {
        let start = *at;
        *at += list[start..].iter().take_while(|x| x.to <= to).count();
        list[start..*at].iter().map(|x| x.more).sum::<f64>()
    };
    let (Some(a), Some(b)) = (weekly.first(), weekly.last()) else { return None };
    // 두 한도는 한 번에 확인하므로 같은 시각까지 늘어난 양끼리 견준다.
    for p in session.windows(2) {
        let (from, to) = (p[0].ts, p[1].ts);
        if from < since.max(a.from) || to > b.to + 60 || (to - from > HOUR && p[0].used != p[1].used) {
            continue;
        }
        take(weekly, &mut i, from);
        take(&steps, &mut j, from);
        w += take(weekly, &mut i, to);
        s += take(&steps, &mut j, to);
    }
    (w >= ENOUGH && s > w).then_some(w / s)
}

fn sum(steps: &[Step], since: i64) -> f64 {
    steps.iter().map(|s| s.since(since)).sum()
}

/// 확인할 때마다 늘어난 양. `length`는 한도가 이어지는 기간(초)이다.
fn steps(log: &[Reading], length: i64) -> Vec<Step> {
    let Some(first) = log.first() else { return Vec::new() };
    let (mut old, mut level) = (*first, first.used);
    let mut out = Vec::with_capacity(log.len());
    for (i, new) in log.iter().enumerate().skip(1) {
        let mut from = old.ts;
        match change(level, old, *new, &log[i + 1..]) {
            // 확인하는 방법마다 소수점 처리가 달라 값이 조금 줄어 보일 수 있다.
            Change::Same => {}
            Change::Stale => continue,
            Change::Restarted => {
                let start = new.resets_at.map(|r| r - length).or(old.resets_at);
                from = start.map_or(from, |t| t.clamp(old.ts, new.ts));
                level = 0.0;
            }
        }
        out.push(Step { from, to: new.ts, more: (new.used - level).max(0.0) });
        level = level.max(new.used);
        old = *new;
    }
    out
}

enum Change {
    Same,
    /// 한도가 초기화되어 0부터 다시 셈
    Restarted,
    /// 뒤늦게 도착한 옛 값
    Stale,
}

/// 두 확인 사이에 한도가 초기화됐는지. `later`는 그 뒤에 확인한 값들이다.
fn change(level: f64, old: Reading, new: Reading, later: &[Reading]) -> Change {
    if old.resets_at.is_some_and(|r| r <= new.ts) {
        return Change::Restarted;
    }
    let same_window = |r: &Reading| match (old.resets_at, r.resets_at) {
        (Some(a), Some(b)) => (a - b).abs() < HOUR,
        _ => false,
    };
    let drop = level - new.used;
    if !same_window(&new) {
        return if drop > 1.0 { Change::Restarted } else { Change::Same };
    }
    // 초기화 혜택을 쓰면 예정 시각 전에도 0이 된다.
    if drop < 5.0 && !(drop > 1.0 && new.used < 1.0) {
        return Change::Same;
    }
    let mut soon = later.iter().take_while(|r| r.ts <= new.ts + HOUR);
    match soon.any(|r| same_window(r) && r.used >= level - 1.0) {
        true => Change::Stale,
        false => Change::Restarted,
    }
}

impl AccountUsage {
    pub fn today_text(&self) -> String {
        match self.today_estimated {
            true => format::percent_estimated(self.today),
            false => format::percent_used(self.today),
        }
    }
}

impl Step {
    /// 고르게 썼다고 볼 때 `since` 이후에 쓴 양
    fn since(&self, since: i64) -> f64 {
        let (from, to) = (self.from, self.to);
        if from >= since {
            self.more
        } else if to <= since {
            0.0
        } else {
            self.more * (to - since) as f64 / (to - from) as f64
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = HOUR;
    const DAY: i64 = 24 * H;
    /// 오늘 0시. 최근 7일은 6일 전 0시부터다.
    const TODAY: i64 = 100 * DAY;

    fn at(ts: i64, used: f64, resets_at: i64) -> Reading {
        Reading { ts, used, resets_at: Some(resets_at) }
    }

    fn check(log: &[Reading]) -> AccountUsage {
        usage(log, &[], TODAY, TODAY - 6 * DAY).unwrap()
    }

    #[test]
    fn counts_every_increase_once() {
        let end = TODAY + 3 * DAY;
        let u = check(&[
            at(TODAY - H, 10.0, end),
            at(TODAY, 10.0, end),
            at(TODAY + H, 12.5, end),
            at(TODAY + 2 * H, 12.0, end + 30), // 반올림해서 알려준 값
            at(TODAY + 3 * H, 12.5, end),
            at(TODAY + 4 * H, 15.0, end),
        ]);
        assert_eq!((u.today, u.week, u.today_since, u.today_estimated), (5.0, 15.0, None, false));
    }

    #[test]
    fn first_reading_belongs_to_the_week_only() {
        let u = check(&[at(TODAY + 9 * H, 40.0, TODAY + 2 * DAY), at(TODAY + 10 * H, 43.0, TODAY + 2 * DAY)]);
        assert_eq!((u.today, u.today_since), (3.0, Some(TODAY + 9 * H)));
        assert_eq!(u.week, 43.0);
    }

    #[test]
    fn continues_after_a_reset() {
        let reset = TODAY + 5 * H;
        let u = check(&[
            at(TODAY, 90.0, reset),
            at(TODAY + 4 * H, 95.0, reset),
            at(TODAY + 6 * H, 2.0, reset + WEEK),
            // 새 주에 전보다 많이 쓴 뒤에 확인해도 초기화를 놓치지 않는다.
            at(TODAY + 7 * H, 4.0, reset + WEEK),
        ]);
        assert_eq!(u.today, 9.0);
        let u = check(&[at(TODAY - DAY, 10.0, TODAY - 12 * H), at(TODAY - H, 30.0, TODAY + 6 * DAY)]);
        assert_eq!(u.today, 0.0);
        assert!(u.week > 30.0);
        // 초기화 시각을 모를 때는 뚜렷하게 줄었을 때만 초기화로 본다.
        let open = |ts, used| Reading { ts, used, resets_at: None };
        assert_eq!(check(&[open(TODAY, 50.0), open(TODAY + H, 49.5), open(TODAY + 2 * H, 1.0)]).today, 1.0);
    }

    #[test]
    fn splits_a_gap_at_midnight() {
        let end = TODAY + DAY;
        let u = check(&[at(TODAY - 6 * H, 10.0, end), at(TODAY + 2 * H, 18.0, end)]);
        assert_eq!(u.today, 2.0);
        assert_eq!(usage(&[], &[], TODAY, 0), None);
    }

    #[test]
    fn early_reset_restarts_from_zero() {
        let end = TODAY + 3 * DAY;
        let day = |rest: &[f64]| {
            let log: Vec<_> =
                rest.iter().enumerate().map(|(i, u)| at(TODAY + i as i64 * 600, *u, end)).collect();
            check(&log).today
        };
        assert_eq!(day(&[60.0, 2.0, 9.0]), 9.0);
        assert_eq!(day(&[4.0, 0.0, 2.0]), 2.0);
        // 곧바로 되돌아오면 늦게 도착한 옛 값이다.
        assert_eq!(day(&[60.0, 50.0, 60.0, 61.0]), 1.0);
        assert_eq!(day(&[60.0, 2.0, 60.0, 3.0]), 3.0);
    }

    #[test]
    fn a_week_that_started_today_is_all_today() {
        let u = check(&[at(TODAY + 9 * H, 12.0, TODAY + 2 * H + WEEK)]);
        assert_eq!((u.today, u.week, u.today_since), (12.0, 12.0, None));
    }

    /// 5분마다 두 한도를 함께 확인한 기록. 5시간 한도 10%가 주간 한도 1%다.
    fn both(from: i64, session: impl Fn(i64) -> f64, minutes: i64) -> (Vec<Reading>, Vec<Reading>) {
        let ts = (0..=minutes / 5).map(|i| from + i * 300);
        ts.map(|t| {
            let s = session((t - from) / 60);
            (at(t, (20.0 + s / 10.0).floor(), TODAY + 4 * DAY), at(t, s, from + 3 * H))
        })
        .unzip()
    }

    #[test]
    fn session_limit_fills_in_the_first_day() {
        // 15시에 설치했고, 13시에 시작한 5시간 구간에서 이미 20%를 썼다.
        let first = TODAY + 15 * H;
        let (w, s) = both(first, |m| 20.0 + (m as f64 / 2.0).floor(), 130);
        let u = usage(&w, &s, TODAY, TODAY - 6 * DAY).unwrap();
        assert!((u.today - 8.5).abs() < 1.2, "{u:?}");
        assert_eq!((u.today_since, u.today_estimated), (Some(TODAY + 13 * H), true));
        // 비율을 알아내기 전에는 주간 한도만으로 센다.
        let (w, s) = both(first, |m| 20.0 + (m as f64 / 2.0).floor(), 30);
        let u = usage(&w, &s, TODAY, TODAY - 6 * DAY).unwrap();
        assert_eq!((u.today, u.today_since, u.today_estimated), (1.0, Some(first), false));
    }

    #[test]
    fn session_limit_shows_small_use() {
        // 어제 비율을 알아냈고, 오늘은 주간 한도가 움직이지 않을 만큼만 썼다.
        let (mut w, mut s) = both(TODAY - 4 * H, |m| (m as f64 / 2.0).floor(), 160);
        let end = TODAY + 8 * H;
        for (t, used) in [(0, 0.0), (3, 0.0), (4, 4.0)] {
            w.push(at(TODAY + t * H, 28.0, TODAY + 4 * DAY));
            s.push(at(TODAY + t * H, used, end));
        }
        let u = usage(&w, &s, TODAY, TODAY - 6 * DAY).unwrap();
        assert!(u.today > 0.3 && u.today < 0.5 && u.today_estimated, "{u:?}");
        // 5시간 한도를 확인하지 못한 사이에 늘었다면 주간 한도의 값을 쓴다.
        w.push(at(TODAY + 12 * H, 34.0, TODAY + 4 * DAY));
        s.push(at(TODAY + 12 * H, 1.0, TODAY + 16 * H));
        let u = usage(&w, &s, TODAY, TODAY - 6 * DAY).unwrap();
        assert_eq!((u.today, u.today_estimated), (6.0, false));
    }
}
