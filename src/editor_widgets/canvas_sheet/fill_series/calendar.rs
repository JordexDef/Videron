use super::Series;

fn month_days(y: i32, m: i32) -> i32 {
    match m {
        2 if y % 400 == 0 || (y % 4 == 0 && y % 100 != 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
struct Date(i32, i32, i32);
impl Date {
    fn parse(s: &str, separator: char, iso: bool, month_first: bool) -> Option<(Self, bool, bool)> {
        let mut parts = s.split(separator);
        let a = parts.next()?;
        let b = parts.next()?;
        let c = parts.next()?;
        let (y, m, d) = if iso {
            (a, b, c)
        } else if month_first {
            (c, a, b)
        } else {
            (c, b, a)
        };
        if y.len() != 4
            || m.len() > 2
            || ![y, m, d]
                .iter()
                .all(|v| v.bytes().all(|c| c.is_ascii_digit()))
            || d.len() > 2
            || parts.next().is_some()
        {
            return None;
        }
        let (pad_m, pad_d) = (m.len() == 2, d.len() == 2);
        let (y, m, d) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
        ((1..=12).contains(&m) && (1..=month_days(y, m)).contains(&d)).then_some((
            Self(y, m, d),
            pad_m,
            pad_d,
        ))
    }
    fn days(self) -> i32 {
        let Self(y, m, d) = self;
        let y = y - 1;
        365 * y + y.div_euclid(4) - y.div_euclid(100)
            + y.div_euclid(400)
            + (1..m).map(|i| month_days(y + 1, i)).sum::<i32>()
            + d
    }
    fn plus_days(n: i32) -> Option<Self> {
        if n < Self(0, 1, 1).days() || n > Self(9999, 12, 31).days() {
            return None;
        }
        let (mut lo, mut hi) = (0, 10000);
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if Self(mid, 1, 1).days() <= n {
                lo = mid
            } else {
                hi = mid
            }
        }
        let mut m = 1;
        let mut d = n - Self(lo, 1, 1).days() + 1;
        while d > month_days(lo, m) {
            d -= month_days(lo, m);
            m += 1
        }
        Some(Self(lo, m, d))
    }
}

pub(super) fn dates(raw: &[String]) -> Option<Series> {
    let s = &raw[0];
    let sep = s.chars().find(|c| matches!(c, '.' | '-' | '/'))?;
    let iso = s.find(sep) == Some(4);
    let parse = |month_first| {
        let (mut pad_m, mut pad_d) = (true, true);
        let mut dates = Vec::with_capacity(raw.len());
        for v in raw {
            let (date, m, d) = Date::parse(v, sep, iso, month_first)?;
            pad_m &= m;
            pad_d &= d;
            dates.push(date);
        }
        Some((
            dates,
            month_first,
            usize::from(pad_m) + 1,
            usize::from(pad_d) + 1,
        ))
    };
    // Default to the Russian layout. A date like 12/31/2024 unambiguously
    // selects month/day for the entire lane. Never swap day/month for dots.
    let (dates, month_first, mw, dw) =
        parse(false).or_else(|| if iso || sep == '.' { None } else { parse(true) })?;
    let a = dates[0];
    let month_step = dates.get(1).map_or(0, |t| 12 * (t.0 - a.0) + t.1 - a.1);
    let day = if dates.iter().all(|d| d.2 == month_days(d.0, d.1)) {
        31
    } else {
        dates.iter().map(|d| d.2).max()?
    };
    let month = move |i: i32| {
        let n = 12 * a.0 + a.1 - 1 + month_step * i;
        let m = n.rem_euclid(12) + 1;
        let y = n.div_euclid(12);
        Date(y, m, day.min(month_days(y, m)))
    };
    let monthly = month_step != 0 && dates.iter().enumerate().all(|(i, d)| month(i as i32) == *d);
    let step = dates.get(1).map_or(1, |b| b.days() - a.days());
    if !monthly
        && !dates
            .iter()
            .enumerate()
            .all(|(i, d)| d.days() == a.days() + step * i as i32)
    {
        return None;
    }
    Some(Box::new(move |i| {
        let Date(y, m, d) = if monthly {
            month(i)
        } else {
            Date::plus_days(a.days() + step * i)?
        };
        if !(0..=9999).contains(&y) {
            return None;
        }
        Some(if iso {
            format!("{y:04}{sep}{m:0mw$}{sep}{d:0dw$}")
        } else if month_first {
            format!("{m:0mw$}{sep}{d:0dw$}{sep}{y:04}")
        } else {
            format!("{d:0dw$}{sep}{m:0mw$}{sep}{y:04}")
        })
    }))
}

// Ordered like the desktop version. "May" or "май" alone implies the full
// name, while "Apr", "May" selects the abbreviated vocabulary for June.
const LISTS: &[&[&str]] = &[
    &[
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ],
    &["mon", "tue", "wed", "thu", "fri", "sat", "sun"],
    &[
        "понедельник",
        "вторник",
        "среда",
        "четверг",
        "пятница",
        "суббота",
        "воскресенье",
    ],
    &["пн", "вт", "ср", "чт", "пт", "сб", "вс"],
    &[
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ],
    &[
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ],
    &[
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sept", "oct", "nov", "dec",
    ],
    &[
        "январь",
        "февраль",
        "март",
        "апрель",
        "май",
        "июнь",
        "июль",
        "август",
        "сентябрь",
        "октябрь",
        "ноябрь",
        "декабрь",
    ],
    &[
        "янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
    ],
    &[
        "янв", "февр", "март", "апр", "май", "июнь", "июль", "авг", "сент", "окт", "нояб", "дек",
    ],
];
pub(super) fn named(raw: &[String]) -> Option<Series> {
    if raw.iter().any(|s| s.len() > 32) {
        return None;
    }
    let words = raw
        .iter()
        .map(|s| s.strip_suffix('.').unwrap_or(s).to_lowercase())
        .collect::<Vec<_>>();
    for &list in LISTS {
        let index = |s: &str| list.iter().position(|&w| s == w).map(|i| i as i32);
        let Some(start) = index(&words[0]) else {
            continue;
        };
        let step = match words.get(1) {
            Some(s) => {
                if let Some(next) = index(s) {
                    next - start
                } else {
                    continue;
                }
            }
            None => 1,
        };
        let at = move |i: i32| (start + step * i).rem_euclid(list.len() as i32) as usize;
        if !words
            .iter()
            .enumerate()
            .all(|(i, w)| list[at(i as i32)] == w)
        {
            continue;
        }
        let style = raw
            .iter()
            .map(|s| {
                (
                    s == &s.to_uppercase(),
                    s.chars().next().is_some_and(char::is_uppercase),
                    s.ends_with('.'),
                )
            })
            .collect::<Vec<_>>();
        return Some(Box::new(move |i| {
            let (upper, capital, period) = style[i.rem_euclid(style.len() as i32) as usize];
            let word = list[at(i)];
            let mut out = if upper {
                word.to_uppercase()
            } else if capital {
                let mut chars = word.chars();
                chars.next()?.to_uppercase().chain(chars).collect()
            } else {
                word.to_owned()
            };
            if period {
                out.push('.')
            }
            Some(out)
        }));
    }
    None
}
