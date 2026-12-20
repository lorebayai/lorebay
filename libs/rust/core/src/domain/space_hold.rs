use chrono::{DateTime, Duration, Utc};

pub(crate) type Episode = (DateTime<Utc>, Option<DateTime<Utc>>);

#[derive(Clone, Debug, Default)]
pub(crate) struct HoldEpisodes(Vec<Episode>);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EffectivePick {
    Frozen {
        remaining: Duration,
        display_deadline: DateTime<Utc>,
    },
    Unfrozen {
        effective_deadline: DateTime<Utc>,
        expired: bool,
    },
}

impl HoldEpisodes {
    pub fn new(mut intervals: Vec<Episode>) -> Self {
        intervals.retain(|(start, end)| end.is_none_or(|end| end > *start));
        intervals.sort_unstable_by_key(|(start, _)| *start);
        let mut union: Vec<Episode> = Vec::new();
        for (start, end) in intervals {
            if let Some((_, previous_end)) = union.last_mut() {
                match *previous_end {
                    None => break,
                    Some(previous) if previous >= start => {
                        *previous_end = end.map(|end| end.max(previous));
                        continue;
                    }
                    Some(_) => {}
                }
            }
            union.push((start, end));
        }
        Self(union)
    }

    pub fn is_held(&self) -> bool {
        self.0.last().is_some_and(|(_, end)| end.is_none())
    }
}

impl EffectivePick {
    pub fn expired_at(self) -> Option<DateTime<Utc>> {
        match self {
            Self::Unfrozen {
                effective_deadline,
                expired: true,
            } => Some(effective_deadline),
            _ => None,
        }
    }

    pub fn deadline(self) -> DateTime<Utc> {
        match self {
            Self::Frozen {
                display_deadline, ..
            } => display_deadline,
            Self::Unfrozen {
                effective_deadline, ..
            } => effective_deadline,
        }
    }
}

pub(crate) fn effective_pick_deadline(
    db_episodes: &HoldEpisodes,
    created_at: DateTime<Utc>,
    deadline_at: DateTime<Utc>,
    db_now: DateTime<Utc>,
) -> EffectivePick {
    let mut effective_deadline = deadline_at;
    for &(start, end) in &db_episodes.0 {
        if end.is_some_and(|end| end <= created_at) {
            continue;
        }
        if effective_deadline <= start {
            break;
        }
        let start = start.max(created_at);
        let Some(end) = end else {
            let remaining = effective_deadline - start;
            return EffectivePick::Frozen {
                remaining,
                display_deadline: db_now + remaining,
            };
        };
        effective_deadline += end - start;
    }
    EffectivePick::Unfrozen {
        effective_deadline,
        expired: effective_deadline <= db_now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(seconds, 0).unwrap()
    }

    fn episodes(spans: &[(i64, Option<i64>)]) -> HoldEpisodes {
        HoldEpisodes::new(
            spans
                .iter()
                .map(|(start, end)| (at(*start), end.map(at)))
                .collect(),
        )
    }

    #[test]
    fn pick_deadline_counts_only_active_time_since_creation() {
        let cases = [
            (vec![(0, None)], 5, 15, 30, None, 40),
            (vec![(0, Some(20))], 5, 15, 30, Some(30), 30),
            (
                vec![(3, Some(13)), (7, Some(16)), (17, Some(21))],
                1,
                11,
                40,
                Some(28),
                28,
            ),
            (vec![(1, Some(5)), (15, None)], 5, 15, 25, Some(15), 15),
        ];
        for (spans, created, deadline, now, expired, displayed) in cases {
            let pick =
                effective_pick_deadline(&episodes(&spans), at(created), at(deadline), at(now));
            assert_eq!(pick.expired_at(), expired.map(at));
            assert_eq!(pick.deadline(), at(displayed));
        }
    }
}
