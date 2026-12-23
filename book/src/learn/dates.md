# Dates

This needs Flowt 0.3.0 or newer. `flowt --version` says which one you have.

```flowt
use time

due = time_from "2026-12-24" otherwise fail
print weekday of due
print date of (in_days 21 from due)
print date of (in_months 2 from due)
new_year = time_from "2027-01-01" otherwise fail
print "{days_from due to new_year} days"
```

```text
Thursday
2027-01-14
2027-02-24
8 days
```

`now` is the time on the clock here. A `Time` has a `year`, a `month`, a `day`, an `hour`, a
`minute` and a `second`.

| Call | Gives |
|---|---|
| `date of now` | `2026-12-24` |
| `clock of now` | `18:30:05` |
| `weekday of now`, `month_name of now` | `Thursday`, `December` |
| `in_days 7 from now` | the same time in a week. `-7` is a week ago |
| `in_months 1 from now` | the same day next month, or the last one if that month is shorter |
| `days_from now to due` | how many days are left. Below zero, it is over |

`time_from` reads what a person or another program wrote. It takes `2026-12-24`,
`2026-12-24 18:30` and `2026-12-24T18:30:05Z`, and fails for anything else. `Z` or `+02:00` at
the end belongs to another part of the world, and becomes the time here.

`seconds_running` measures how long something takes, and `pause_seconds 0.5` waits.
