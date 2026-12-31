"""Whether an agent may take its rule's place (needs numpy alone).

An agent is let through for what it gained over its rule on days that were
used for nothing else. What pays differs from day to day, so a day is one
number, however many games were played on it. If an agent were no better
than its rule, each day's gain could as well have been its loss: `chances`
turns the days round every way there is, for all agents alike, and sees how
often the best of them looks as good as this one did. That counts everybody
who had a try (Westfall and Young, 1993, "Resampling-based multiple
testing"), and agents that win and lose on the same days count for less than
as many that do not.
"""

import numpy as np

LEVEL = 0.05
WAYS = 1 << 14  # Beyond as many ways to turn the days round, as many are drawn.


def _turned(days, seed):
    if 1 << days <= WAYS:
        return 1.0 - 2.0 * (np.arange(1 << days)[:, None] >> np.arange(days) & 1)
    ways = np.random.default_rng(seed).choice([-1.0, 1.0], (WAYS, days))
    ways[0] = 1  # As it was.
    return ways


def _looks(means, squares, days):
    """How far above nothing each mean is, in its own standard errors: a day
    turned round changes the mean and not the sum of the squares. Days that
    are all alike are as far above as can be, and no gain at all is nowhere."""
    error = np.sqrt(np.maximum(squares / days - means**2, 0) / (days - 1))
    flat = error <= 1e-7 * np.abs(means)
    return np.where(flat, np.sign(means) * 1e9, means / np.where(flat, 1.0, error))


def chances(gains, seed=0):
    """For each agent, how likely the best of so many looks this good if
    none is better than the rule. `gains` is [agent, day], every agent that
    was tried and not only those one likes. A chance is never less than one
    in as many ways as there are to turn the days, so with four days or
    fewer nobody passes."""
    gains = np.atleast_2d(np.asarray(gains, float))
    if gains.ndim != 2 or gains.shape[1] < 2 or not np.isfinite(gains).all():
        raise ValueError("gains are a row of days for each agent, two days at least, and every one a number")
    days, squares = gains.shape[1], (gains**2).sum(1)
    best = _looks(_turned(days, seed) @ gains.T / days, squares, days).max(1)
    return (best[:, None] >= _looks(gains.mean(1), squares, days) - 1e-6).mean(0)
