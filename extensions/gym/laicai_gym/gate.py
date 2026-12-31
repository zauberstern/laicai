"""Whether an agent may take its rule's place (needs numpy alone).

An agent is let through for what it gained over its rule on days that were
used for nothing else. What pays differs from day to day, so a day is one
number, however many games were played on it. If an agent were no better
than its rule, each day's gain could as well have been its loss: `chances`
turns the days round every way there is, for all agents alike, and sees how
often the best of them looks as good as this one did. That counts everybody
who had a try (Westfall and Young, 1993, "Resampling-based multiple
testing"), and agents that win and lose on the same days count for less than
as many that do not. What it takes for granted is that a day's gain is
as likely as the same loss if there is no edge: an agent that wins a little
nearly always and loses a lot now and then is judged too kindly.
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


def chances(gains, seed=0):
    """For each agent, how likely the best of so many looks this good if
    none is better than the rule. `gains` is [agent, day], every agent that
    was tried and not only those one likes. A chance is never less than one
    in as many ways as there are to turn the days, so with four days or
    fewer nobody passes."""
    gains = np.atleast_2d(np.asarray(gains, float))
    if gains.ndim != 2 or gains.shape[1] < 2 or not np.isfinite(gains).all():
        raise ValueError("gains are a row of days for each agent, two days at least, and every one a number")
    # How good an agent looks: its mean gain against the size of its gains.
    # That puts agents in the same order as Student's t does, since turning
    # days round leaves the size as it is. No gain at all looks like nothing.
    size = np.sqrt((gains**2).mean(1))
    looks = gains / np.where(size > 0, size, 1.0)[:, None]
    best = (_turned(gains.shape[1], seed) @ looks.T / gains.shape[1]).max(1)
    return (best[:, None] >= looks.mean(1) - 1e-9).mean(0)
