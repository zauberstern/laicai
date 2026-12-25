"""The two tasks: what an agent sees, what it can do, and simple rules to beat.

The server speaks in whole numbers and knows no tasks. Here they become
features and choices, the same for every agent of the benchmark.
"""

import numpy as np

CAP = 1000  # What a share pays if it pays: a dollar.
TICK = 10  # Prices are in thousandths of a dollar, an agent's in cents, from one to 99.
SHARE = 100  # Sizes are in hundredths of a share.
DOLLAR = 100_000  # Cash is in price units times size units.
# Takers pay 0.07 x price x (1 - price) a share, makers nothing.
FEES = {"taker_fee": 70_000, "maker_fee": 0, "fee_curved": True}
DEPTH = 5


class Task:
    """A task: `flags` for the server, `heads` for the choices an agent
    makes each step, and how both sides are read."""

    name = ""
    flags = {}
    heads = ()
    after = 0  # A test game starts this many milliseconds after the opening.

    def goals(self, dice, games):
        """What each game's agent has to have bought by the end."""
        return np.zeros(games, np.int64)

    def moves(self, seen, at, choices):
        """The server's five numbers for each game, from the choices."""
        raise NotImplementedError

    def features(self, seen, at, past):
        """What a network is shown. `past` holds the middle price of one
        step and of ten steps ago."""
        # One conversion for the whole table; columns are then views of it.
        table = seen.astype(np.float32)
        see = lambda name: table[:, at[name]]
        middle = see("middle") / 2
        half = np.maximum(see("ask0_price") - see("bid0_price"), TICK) / 2
        if self.flags["depth"] < DEPTH:
            raise ValueError(f"the features are made of {DEPTH} prices a side; depth is {self.flags['depth']}")
        bid, ask = (at[side + "0_price"] for side in ("bid", "ask"))
        levels = np.concatenate([table[:, bid : bid + 2 * DEPTH], table[:, ask : ask + 2 * DEPTH]], 1)
        price, size = levels[:, 0::2], levels[:, 1::2]
        away = np.where(price > 0, np.abs(price - middle[:, None]) / 100, 1.0)
        bids, asks = size[:, 0], size[:, DEPTH]
        near_bids, near_asks = size[:, :DEPTH].sum(1), size[:, DEPTH:].sum(1)
        full = self.flags["hold"] + self.goal
        columns = [
            middle / 1000 - 0.5,
            half / 50,
            (bids - asks) / (bids + asks + 1),
            (near_bids - near_asks) / (near_bids + near_asks + 1),
            see("position") / full,
            (see("goal") - see("position")) / full,
            see("left") / self.flags["steps"],
            see("closes_in") / 900_000,
            np.log1p(see("all_bought")) / 10,
            np.log1p(see("all_sold")) / 10,
            (see("bought") - see("sold")) / 10_000,
            np.clip((middle - past[:, 0]) / 20, -5, 5),
            np.clip((middle - past[:, 1]) / 50, -5, 5),
        ]
        for side, best in (("bid", price[:, 0]), ("ask", price[:, DEPTH])):
            waits = see(side + "_left") > 0
            columns += [
                waits,
                np.where(waits, np.clip(np.abs(see(side + "_price") - best) / 50, 0, 2), 0),
                see(side + "_left") / 10_000,
                np.log1p(see(side + "_ahead")) / 10,
            ]
        return np.concatenate([np.stack(columns, 1), away, np.log1p(size) / 10], 1).astype(np.float32)

    goal = 0
    width = 21 + 4 * DEPTH


class Maker(Task):
    """Make a market for five minutes: up to 100 shares waiting on each
    side, at most 500 held either way, everything closed at the end."""

    name = "maker"
    flags = {"steps": 300, "step_ms": 1000, "hold": 500 * SHARE, "depth": DEPTH, **FEES}
    heads = (5, 5)
    after = 120_000
    size = 100 * SHARE

    def moves(self, seen, at, choices):
        """Each side: nothing, two cents behind the best, one behind, at the
        best, or one better. Orders only wait: a price that would trade at
        once is moved back."""
        out = np.zeros((len(choices), 1, 5), np.int64)
        out[:, 0, 0], out[:, 0, 2] = choices[:, 0] - 3, choices[:, 1] - 3
        out[:, 0, 1], out[:, 0, 3] = (choices[:, 0] > 0) * self.size, (choices[:, 1] > 0) * self.size
        return out


class Execution(Task):
    """Buy or sell 1,000 shares within two minutes. The score is against
    the middle price on arrival; what is missing at the end is taken."""

    name = "execution"
    flags = {"steps": 120, "step_ms": 1000, "hold": 0, "depth": DEPTH, **FEES}
    heads = (8,)
    after = 300_000
    goal = 1000 * SHARE
    takes = np.array([0, 0, 0, 0, 50, 100, 200, 400]) * SHARE

    def goals(self, dice, games):
        return dice.choice([-self.goal, self.goal], games)

    def features(self, seen, at, past):
        """A seller is shown the mirror image, so that there is one task to
        learn and not two: selling UP at a price is buying DOWN at a dollar
        less that price, and the bids for one are the offers of the other."""
        sells = seen[:, at["goal"]] < 0
        seen = seen.copy()
        own = seen[sells]
        for one, other in self.sides(at):
            seen[np.ix_(sells, one)] = own[:, other]
        for name in ("position", "goal"):
            seen[sells, at[name]] *= -1
        prices = [at[side + "_price"] for side in ("bid", "ask")] + [at[f"{side}{level}_price"] for side in ("bid", "ask") for level in range(DEPTH)]
        price = seen[np.ix_(sells, prices)]
        seen[np.ix_(sells, prices)] = np.where(price > 0, CAP - price, 0)
        seen[sells, at["middle"]] = 2 * CAP - seen[sells, at["middle"]]
        return super().features(seen, at, np.where(sells[:, None], CAP - past, past))

    @staticmethod
    def sides(at):
        """The columns of one side, and the same columns of the other."""
        pairs = [("bid" + rest, "ask" + rest) for rest in ("_price", "_left", "_ahead")] + [("bought", "sold"), ("all_bought", "all_sold")]
        pairs += [(f"bid{level}_{what}", f"ask{level}_{what}") for level in range(DEPTH) for what in ("price", "size")]
        ones, others = ([at[pair[i]] for pair in pairs] for i in (0, 1))
        return (ones + others, others + ones),

    @staticmethod
    def others(seen, at, side, on):
        """The best price of a side that is not the agent's own order alone;
        if there is none, one tick from the other side, as the server has it."""
        see = lambda name: seen[:, at[name]]
        alone = (see(side + "_left") > 0) & (see(side + "_price") == see(side + "0_price")) & (see(side + "_left") == see(side + "0_size"))
        price = np.where(alone, see(side + "1_price"), see(side + "0_price"))
        return np.where(price > 0, price, see(("ask" if side == "bid" else "bid") + "0_price") - on * TICK)

    def moves(self, seen, at, choices):
        """Nothing; wait with all of it one cent behind the best, at the
        best, or one better; or take 50, 100, 200 or 400 shares now, at the
        best price across or one cent beyond it."""
        choice = choices[:, 0]
        left = seen[:, at["goal"]] - seen[:, at["position"]]
        # The server counts from the best price of the others, so that is
        # what the way across is measured from.
        bid = np.where(left > 0, self.others(seen, at, "bid", 1), seen[:, at["bid0_price"]])
        ask = np.where(left < 0, self.others(seen, at, "ask", -1), seen[:, at["ask0_price"]])
        across = (ask - bid + TICK - 1) // TICK + 1
        take = choice >= 4
        better = np.where(take, np.maximum(across, 1), choice - 2)
        amount = np.where(take, np.minimum(self.takes[choice], np.abs(left)), np.abs(left)) * (choice > 0)
        out = np.zeros((len(choices), 1, 5), np.int64)
        buys = left > 0
        out[:, 0, 0], out[:, 0, 1] = better, np.where(buys, amount, 0)
        out[:, 0, 2], out[:, 0, 3] = better, np.where(buys, 0, amount)
        out[:, 0, 4] = take
        return out


TASKS = {task.name: task for task in (Maker(), Execution())}


class Nothing:
    """Does nothing. In the execution task the end then does it all."""

    def __call__(self, seen, at, features):
        return np.zeros((len(seen), 2), np.int64)


class Lean:
    """A market maker's simple rule: wait `behind` cents behind the best
    prices, and stop adding once more than `most` shares are held."""

    def __init__(self, behind=0, most=100):
        self.choice, self.most = 3 - behind, most * SHARE

    def __call__(self, seen, at, features):
        position = seen[:, at["position"]]
        bid = np.where(position > self.most, 0, self.choice)
        ask = np.where(position < -self.most, 0, self.choice)
        return np.stack([bid, ask], 1)


class Twap:
    """Takes a tenth of the goal every twelfth step."""

    def __call__(self, seen, at, features):
        now = seen[:, at["left"]] % 12 == 0
        return np.where(now, 5, 0)[:, None]


class Patient:
    """Waits at the best price, or `better` cents better, and takes what is
    left in 400s once `last` steps remain."""

    def __init__(self, better=0, last=10):
        self.choice, self.last = 2 + better, last

    def __call__(self, seen, at, features):
        return np.where(seen[:, at["left"]] <= self.last, 7, self.choice)[:, None]
