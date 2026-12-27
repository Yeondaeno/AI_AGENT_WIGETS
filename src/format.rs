//! 숫자와 시간을 한국어로 읽기 쉽게 바꾼다.

/// 1234567 → "123만", 1234567890 → "12.3억", 140000 → "14만"
pub fn tokens(n: u64) -> String {
    const MAN: u64 = 10_000;
    const EOK: u64 = 100_000_000;
    const JO: u64 = 1_000_000_000_000;
    let scaled = |unit: u64, name: &str| {
        // 반올림 대신 버림: "실제보다 많이 썼다"고 보이지 않게 한다.
        let tenths = n / (unit / 10);
        if tenths < 1000 && !tenths.is_multiple_of(10) {
            format!("{}.{}{name}", tenths / 10, tenths % 10)
        } else {
            format!("{}{name}", commas(tenths / 10))
        }
    };
    match n {
        0..MAN => commas(n),
        MAN..EOK => scaled(MAN, "만"),
        EOK..JO => scaled(EOK, "억"),
        _ => scaled(JO, "조"),
    }
}

/// 남은 비율. 0.4%가 "0%"로 보이지 않도록 올림한다.
pub fn percent_left(p: f64) -> String {
    format!("{:.0}%", p.ceil())
}

/// 추정한 비율. 작은 값의 변화도 보이도록 소수 첫째 자리까지 쓴다.
pub fn percent_estimated(p: f64) -> String {
    let tenths = (p * 10.0).round();
    match tenths {
        t if p <= 0.0 && t == 0.0 => "0%".into(),
        t if t < 1.0 => "0.1% 미만".into(),
        t if t < 100.0 => format!("약 {}%", t / 10.0),
        _ => format!("약 {p:.0}%"),
    }
}

/// 쓴 비율. 조금이라도 썼으면 "0%"로 보이지 않게 한다.
pub fn percent_used(p: f64) -> String {
    match p {
        p if p <= 0.0 => "0%".into(),
        p if p < 1.0 => "1% 미만".into(),
        p => format!("{p:.0}%"),
    }
}

pub fn commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 초 단위 시간을 "2일 3시간", "45분"처럼 큰 단위 두 개까지 표시한다.
pub fn duration(secs: i64) -> String {
    let m = secs.max(0) / 60;
    let (d, h, m) = (m / 1440, m / 60 % 24, m % 60);
    match (d, h, m) {
        (0, 0, 0) => "1분 미만".into(),
        (0, 0, m) => format!("{m}분"),
        (0, h, 0) => format!("{h}시간"),
        (0, h, m) => format!("{h}시간 {m}분"),
        (d, 0, _) => format!("{d}일"),
        (d, h, _) => format!("{d}일 {h}시간"),
    }
}

pub fn ago(secs: i64) -> String {
    if secs < 60 {
        "방금 전".into()
    } else {
        let full = duration(secs);
        format!("{} 전", full.split(' ').next().unwrap_or(&full))
    }
}

/// 한도 기간(분) → 이름
pub fn window_label(minutes: i64) -> String {
    match minutes {
        10080 => "주간".into(),
        40320..=44640 => "월간".into(),
        m if m > 0 && m % 1440 == 0 => format!("{}일", m / 1440),
        m if m > 0 && m % 60 == 0 => format!("{}시간", m / 60),
        m => format!("{m}분"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn korean_units() {
        assert_eq!(tokens(0), "0");
        assert_eq!(tokens(9_999), "9,999");
        assert_eq!(tokens(12_345), "1.2만");
        assert_eq!(tokens(140_000), "14만");
        assert_eq!(tokens(12_345_678), "1,234만");
        assert_eq!(tokens(99_999_999), "9,999만");
        assert_eq!(tokens(1_234_567_890), "12.3억");
        assert_eq!(tokens(2_500_000_000_000), "2.5조");
    }

    #[test]
    fn percents() {
        assert_eq!([0.0, 0.3, 1.0, 12.5, 104.0].map(percent_used), ["0%", "1% 미만", "1%", "12%", "104%"]);
        assert_eq!(
            [0.0, 0.02, 0.43, 3.0, 12.6].map(percent_estimated),
            ["0%", "0.1% 미만", "약 0.4%", "약 3%", "약 13%"]
        );
    }

    #[test]
    fn durations() {
        assert_eq!(duration(59), "1분 미만");
        assert_eq!(duration(2 * 3600 + 13 * 60), "2시간 13분");
        assert_eq!(duration(3 * 86400 + 3600), "3일 1시간");
        assert_eq!(ago(2 * 3600 + 13 * 60), "2시간 전");
        assert_eq!(window_label(300), "5시간");
        assert_eq!(window_label(10080), "주간");
        assert_eq!(window_label(1440), "1일");
    }
}
