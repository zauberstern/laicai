"""The benchmark: which days, which episodes, which rules."""


def _days(month, first, last):
    return [f"2026-{month:02}-{day:02}" for day in range(first, last + 1)]


# In the order of time. 10 April is in none of them: earlier work on laicai
# had looked at it.
SPLITS = {
    "train": _days(3, 6, 11),
    "tune": _days(3, 15, 17),
    "test": _days(3, 18, 22) + _days(4, 3, 9) + _days(4, 14, 21),
}
