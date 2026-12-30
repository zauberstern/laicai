//! Accounts that belong together, and those that hold others together.
//!
//! Two plain questions about who deals with whom, whichever way the money
//! went. Which accounts deal with each other so much that each has at least
//! so many others *of the same group* on the other side? And whose accounts
//! are the only way from one part to another: take one away and those who
//! dealt through it are apart? A bank finds the first in a ring of accounts
//! that keep each other busy, and the second where one person passes on
//! what two circles send.
//!
//! Neither is a score. A group is a set anybody can check by counting, the
//! *k-core* of Seidman (1983), found by taking away whoever has too few
//! until nobody has. A go-between is a *cut point* (Jungnickel, *Graphs,
//! Networks and Algorithms*, section 8.3). Both take time in proportion to
//! the payments.

/// Who deals with whom, each pair once.
#[derive(Clone, Debug)]
pub struct Dealings {
    first: Vec<usize>,
    others: Vec<u32>,
}

/// An account that is the only way between others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Between {
    /// The account.
    pub account: u32,
    /// How many accounts are in each part that is left without it, the
    /// largest first.
    pub parts: Vec<usize>,
}

impl Dealings {
    /// Reads who dealt with whom out of `pairs`. The accounts are numbered
    /// from nought to `accounts`; a pair that names another, or one account
    /// twice, is left out.
    pub fn new(accounts: u32, pairs: impl IntoIterator<Item = (u32, u32)>) -> Dealings {
        let known = |p: &(u32, u32)| p.0 != p.1 && p.0 < accounts && p.1 < accounts;
        let pairs = pairs.into_iter().filter(known);
        let mut both: Vec<(u32, u32)> = pairs.flat_map(|(a, b)| [(a, b), (b, a)]).collect();
        both.sort_unstable();
        both.dedup();
        let mut first = vec![0; accounts as usize + 1];
        for (a, _) in &both {
            first[*a as usize + 1] += 1;
        }
        for at in 0..accounts as usize {
            first[at + 1] += first[at];
        }
        let others = both.into_iter().map(|(_, b)| b).collect();
        Dealings { first, others }
    }

    /// Whom `account` dealt with, by number.
    pub fn with(&self, account: u32) -> &[u32] {
        let account = account as usize;
        &self.others[self.first[account]..self.first[account + 1]]
    }

    fn accounts(&self) -> u32 {
        // Made from a `u32`, so it is one.
        u32::try_from(self.first.len() - 1).unwrap_or(u32::MAX)
    }

    /// By account, the largest number such that the account is in a group
    /// whose every member deals with at least so many others in it.
    pub fn depths(&self) -> Vec<u32> {
        let n = self.first.len() - 1;
        let mut left: Vec<usize> = (0..n).map(|a| self.first[a + 1] - self.first[a]).collect();
        // Accounts by how many others they have left, a list for each count.
        let most = left.iter().copied().max().unwrap_or(0);
        let mut by_count = vec![Vec::new(); most + 1];
        for (account, count) in (0u32..).zip(&left) {
            by_count[*count].push(account);
        }
        let mut depth = vec![u32::MAX; n];
        let mut count = 0;
        while count <= most {
            let Some(account) = by_count[count].pop() else {
                count += 1;
                continue;
            };
            let here = account as usize;
            if depth[here] != u32::MAX || left[here] != count {
                // It has fewer by now and was dealt with, or is on that list.
                continue;
            }
            depth[here] = u32::try_from(count).unwrap_or(u32::MAX);
            for other in self.with(account) {
                let there = *other as usize;
                if depth[there] == u32::MAX && left[there] > count {
                    left[there] -= 1;
                    by_count[left[there]].push(*other);
                }
            }
        }
        depth
    }

    /// The groups in which everybody deals with at least `least` others of
    /// the group, the largest first, each in the sequence of its numbers.
    pub fn groups(&self, least: u32) -> Vec<Vec<u32>> {
        let depth = self.depths();
        let least = least.max(1);
        let mut seen: Vec<bool> = depth.iter().map(|d| *d < least).collect();
        let mut groups = Vec::new();
        for account in 0..self.accounts() {
            if seen[account as usize] {
                continue;
            }
            seen[account as usize] = true;
            let mut group = vec![account];
            let mut at = 0;
            while let Some(here) = group.get(at).copied() {
                at += 1;
                for other in self.with(here) {
                    if !std::mem::replace(&mut seen[*other as usize], true) {
                        group.push(*other);
                    }
                }
            }
            group.sort_unstable();
            groups.push(group);
        }
        groups.sort_by_key(|g| (std::cmp::Reverse(g.len()), g.first().copied()));
        groups
    }

    /// The accounts without which others who dealt through them would be
    /// apart. First the one that keeps the most from everybody else.
    pub fn go_betweens(&self) -> Vec<Between> {
        let n = self.first.len() - 1;
        let mut next = self.first.clone();
        let (mut met, mut low, mut size) = (vec![0u32; n], vec![0u32; n], vec![1usize; n]);
        let mut cut: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut clock = 0;
        let mut found = Vec::new();
        for root in 0..self.accounts() {
            if met[root as usize] != 0 {
                continue;
            }
            clock += 1;
            (met[root as usize], low[root as usize]) = (clock, clock);
            let mut path = vec![root];
            let mut all = vec![root];
            while let Some(here) = path.last().map(|h| *h as usize) {
                if next[here] < self.first[here + 1] {
                    let there = self.others[next[here]] as usize;
                    next[here] += 1;
                    if met[there] == 0 {
                        clock += 1;
                        (met[there], low[there]) = (clock, clock);
                        path.push(self.others[next[here] - 1]);
                        all.push(self.others[next[here] - 1]);
                    } else {
                        low[here] = low[here].min(met[there]);
                    }
                    continue;
                }
                path.pop();
                let Some(parent) = path.last().map(|p| *p as usize) else {
                    break;
                };
                size[parent] += size[here];
                low[parent] = low[parent].min(low[here]);
                // Nobody below here gets past the parent.
                if low[here] >= met[parent] {
                    cut[parent].push(size[here]);
                }
            }
            for account in &all {
                let mut parts = std::mem::take(&mut cut[*account as usize]);
                let rest = all.len() - 1 - parts.iter().sum::<usize>();
                if rest > 0 {
                    parts.push(rest);
                }
                if parts.len() > 1 {
                    parts.sort_unstable_by(|a, b| b.cmp(a));
                    found.push(Between {
                        account: *account,
                        parts,
                    });
                }
            }
        }
        let kept_apart = |b: &Between| b.parts[1..].iter().sum::<usize>();
        found.sort_by_key(|b| (std::cmp::Reverse(kept_apart(b)), b.account));
        found
    }
}
