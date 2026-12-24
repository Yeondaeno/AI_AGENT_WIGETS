//! 계정 전체에서 쓴 양. 채팅·클라우드·Claude Code·Cowork가 함께 쓰는 주간 한도의 변화로 계산한다.
//!
//! 채팅과 클라우드 세션은 토큰 기록을 PC에 남기지 않지만, 한도 사용률에는 모두 반영된다.

/// 주간 한도의 `Limit::id`
pub const WEEKLY: &str = "seven_day";
const WEEK: i64 = 7 * 86400;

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
    /// 오늘 처음 확인했다면 그 시각. `today`는 이때부터 센 값이다.
    pub today_since: Option<i64>,
}

/// `log`는 시간순이어야 한다. `today`와 `week`는 각 기간이 시작하는 시각이다.
pub fn usage(log: &[Reading], today: i64, week: i64) -> Option<AccountUsage> {
    let first = log.first()?;
    let mut out = AccountUsage { today: 0.0, week: 0.0, today_since: None };
    // 첫 확인 전에도 이번 주 한도는 0에서 시작했다. 언제 썼는지는 모르므로 오늘 몫에는 넣지 않는다.
    out.week += first.used * share(first.resets_at.map_or(first.ts, |r| r - WEEK), first.ts, week);
    if first.ts > today {
        out.today_since = Some(first.ts);
    }
    let mut level = first.used;
    for w in log.windows(2) {
        let (old, new) = (w[0], w[1]);
        let mut from = old.ts;
        if restarted(level, old, new) {
            from = from.max(old.resets_at.filter(|r| *r < new.ts).unwrap_or(old.ts));
            level = 0.0;
        }
        // 확인하는 방법마다 소수점 처리가 달라 값이 조금 줄어 보일 수 있다.
        let more = (new.used - level).max(0.0);
        level = level.max(new.used);
        out.today += more * share(from, new.ts, today);
        out.week += more * share(from, new.ts, week);
    }
    Some(out)
}

/// 두 확인 사이에 한도가 초기화됐는지
fn restarted(level: f64, old: Reading, new: Reading) -> bool {
    if old.resets_at.is_some_and(|r| r <= new.ts) {
        return true;
    }
    let same_window = match (old.resets_at, new.resets_at) {
        (Some(a), Some(b)) => (a - b).abs() < 3600,
        _ => false,
    };
    !same_window && new.used < level - 1.0
}

/// `from`~`to`에 고르게 썼다고 볼 때 `since` 이후에 쓴 비율
fn share(from: i64, to: i64, since: i64) -> f64 {
    if from >= since {
        return 1.0;
    }
    if to <= since {
        return 0.0;
    }
    (to - since) as f64 / (to - from) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3600;
    const DAY: i64 = 24 * H;
    /// 오늘 0시. 최근 7일은 6일 전 0시부터다.
    const TODAY: i64 = 100 * DAY;

    fn at(ts: i64, used: f64, resets_at: i64) -> Reading {
        Reading { ts, used, resets_at: Some(resets_at) }
    }

    fn check(log: &[Reading]) -> AccountUsage {
        usage(log, TODAY, TODAY - 6 * DAY).unwrap()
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
        assert_eq!(u, AccountUsage { today: 5.0, week: 15.0, today_since: None });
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
        assert_eq!(usage(&[], TODAY, 0), None);
    }
}
