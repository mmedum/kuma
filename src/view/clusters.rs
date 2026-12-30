//! Finds the groups of items that are linked more to each other than to the rest.
//!
//! This is the Leiden method (Traag, Waltman and van Eck, 2019, <https://doi.org/10.1038/s41598-019-41695-z>)
//! for links without a weight, written after the code of its inventors
//! (<https://github.com/CWTSLeiden/networkanalysis>, MIT license). Two things are simpler: a split
//! always takes the best gain instead of a random one, and leaves an item alone when nothing gains.
//! It counts in whole numbers only, so that every machine gives the same groups.

use std::collections::VecDeque;

/// How often the search starts again. The best result counts, because one start can end in a poor one.
const STARTS: u64 = 20;
/// How often one start repeats its three steps at most, as in the program of the inventors.
const ROUNDS: usize = 10;

/// The group of each of `n` items, numbered from 0 in the order of the items. Each link joins two
/// different items.
pub(crate) fn groups(n: usize, links: &[(usize, usize)]) -> Vec<usize> {
    let graph = Graph::new(n, links);
    let mut best: Vec<usize> = (0..n).collect();
    let mut best_quality = graph.quality(&best);
    for start in 0..STARTS {
        let found = search(&graph, &mut Random(start));
        let quality = graph.quality(&found);
        if quality > best_quality {
            (best, best_quality) = (found, quality);
        }
    }
    renumber(&best)
}

/// Repeats the three steps of Leiden, move, split and join, until nothing changes or [`ROUNDS`] ends.
fn search(graph: &Graph, random: &mut Random) -> Vec<usize> {
    let mut result: Vec<usize> = (0..graph.len()).collect();
    for _ in 0..ROUNDS {
        let before = graph.quality(&result);
        let mut level = graph.clone();
        let mut group = result.clone();
        let mut place: Vec<usize> = (0..graph.len()).collect();
        loop {
            level.move_nodes(&mut group, random);
            group = renumber(&group);
            if count(&group) == level.len() {
                break;
            }
            let mut part = renumber(&level.split(&group, random));
            if count(&part) == level.len() {
                part.clone_from(&group);
            }
            let mut joined = vec![0; count(&part)];
            for (node, &p) in part.iter().enumerate() {
                joined[p] = group[node];
            }
            level = level.join(&part);
            group = joined;
            for p in &mut place {
                *p = part[*p];
            }
        }
        result = place.iter().map(|&p| group[p]).collect();
        if graph.quality(&result) <= before {
            break;
        }
    }
    result
}

#[derive(Clone)]
struct Graph {
    /// The neighbors of each node, with the number of links to each.
    near: Vec<Vec<(usize, i64)>>,
    /// The number of link ends in each node.
    ends: Vec<i64>,
    /// The number of all link ends.
    total: i64,
}

impl Graph {
    fn new(n: usize, links: &[(usize, usize)]) -> Self {
        let mut near = vec![Vec::new(); n];
        for &(a, b) in links {
            near[a].push((b, 1));
            near[b].push((a, 1));
        }
        for list in &mut near {
            list.sort_unstable();
            list.dedup();
        }
        let ends: Vec<i64> = near
            .iter()
            .map(|list| list.iter().map(|l| l.1).sum())
            .collect();
        Self {
            total: ends.iter().sum(),
            near,
            ends,
        }
    }

    fn len(&self) -> usize {
        self.near.len()
    }

    /// The modularity of a grouping, multiplied by the square of `total`.
    fn quality(&self, group: &[usize]) -> i128 {
        let mut inner = 0;
        let mut ends = vec![0_i128; self.len()];
        for (node, list) in self.near.iter().enumerate() {
            ends[group[node]] += i128::from(self.ends[node]);
            inner += list
                .iter()
                .filter(|l| group[l.0] == group[node])
                .map(|l| i128::from(l.1))
                .sum::<i128>();
        }
        inner * i128::from(self.total) - ends.iter().map(|e| e * e).sum::<i128>()
    }

    /// Moves each node to the neighboring group that gains most, and looks at its neighbors again after a move.
    fn move_nodes(&self, group: &mut [usize], random: &mut Random) {
        let mut ends = vec![0; self.len()];
        let mut size = vec![0_usize; self.len()];
        for (node, &g) in group.iter().enumerate() {
            ends[g] += self.ends[node];
            size[g] += 1;
        }
        let mut empty: Vec<usize> = (0..self.len()).filter(|&g| size[g] == 0).collect();
        let mut queue = VecDeque::from(random.order(self.len()));
        let mut waits = vec![true; self.len()];
        let mut shared = vec![0; self.len()];
        while let Some(node) = queue.pop_front() {
            waits[node] = false;
            let old = group[node];
            ends[old] -= self.ends[node];
            size[old] -= 1;
            if size[old] == 0 {
                empty.push(old);
            }
            for &(other, links) in &self.near[node] {
                shared[group[other]] += links;
            }
            let gain =
                |g: usize, shared: &[i64]| shared[g] * self.total - self.ends[node] * ends[g];
            let (mut new, mut most) = (old, gain(old, &shared));
            for g in empty
                .last()
                .copied()
                .into_iter()
                .chain(self.near[node].iter().map(|l| group[l.0]))
            {
                if gain(g, &shared) > most {
                    (new, most) = (g, gain(g, &shared));
                }
            }
            for l in &self.near[node] {
                shared[group[l.0]] = 0;
            }
            if empty.last() == Some(&new) {
                empty.pop();
            }
            ends[new] += self.ends[node];
            size[new] += 1;
            group[node] = new;
            if new != old {
                for &(other, _) in &self.near[node] {
                    if !waits[other] && group[other] != new {
                        waits[other] = true;
                        queue.push_back(other);
                    }
                }
            }
        }
    }

    /// Splits each group into parts that hold together well, so that no group stays in one piece by accident.
    fn split(&self, group: &[usize], random: &mut Random) -> Vec<usize> {
        let mut whole = vec![0; self.len()];
        for (node, &g) in group.iter().enumerate() {
            whole[g] += self.ends[node];
        }
        let inside = |node: usize| {
            self.near[node]
                .iter()
                .filter(move |l| group[l.0] == group[node])
        };
        let mut part: Vec<usize> = (0..self.len()).collect();
        let mut ends = self.ends.clone();
        let mut alone = vec![true; self.len()];
        let mut out: Vec<i64> = (0..self.len())
            .map(|node| inside(node).map(|l| l.1).sum())
            .collect();
        let mut shared = vec![0; self.len()];
        for node in random.order(self.len()) {
            let holds = |p: usize, ends: &[i64], out: &[i64]| {
                out[p] * self.total >= ends[p] * (whole[group[node]] - ends[p])
            };
            if !alone[node] || !holds(node, &ends, &out) {
                continue;
            }
            for l in inside(node) {
                shared[part[l.0]] += l.1;
            }
            let (mut new, mut most) = (node, 0);
            for p in inside(node).map(|l| part[l.0]) {
                let gain = shared[p] * self.total - self.ends[node] * ends[p];
                if gain > most && holds(p, &ends, &out) {
                    (new, most) = (p, gain);
                }
            }
            if new != node {
                out[new] += out[node] - 2 * shared[new];
                ends[new] += ends[node];
                (part[node], alone[new]) = (new, false);
            }
            for l in inside(node) {
                shared[part[l.0]] = 0;
            }
            shared[node] = 0;
            if new != node {
                shared[new] = 0;
            }
        }
        part
    }

    /// Makes one node of each part.
    fn join(&self, part: &[usize]) -> Self {
        let n = count(part);
        let mut near = vec![Vec::new(); n];
        let mut ends = vec![0; n];
        for (node, list) in self.near.iter().enumerate() {
            ends[part[node]] += self.ends[node];
            near[part[node]].extend(
                list.iter()
                    .map(|l| (part[l.0], l.1))
                    .filter(|l| l.0 != part[node]),
            );
        }
        for list in &mut near {
            list.sort_unstable();
            list.dedup_by(|b, a| {
                let same = a.0 == b.0;
                if same {
                    a.1 += b.1;
                }
                same
            });
        }
        Self {
            near,
            ends,
            total: self.total,
        }
    }
}

fn count(group: &[usize]) -> usize {
    group.iter().max().map_or(0, |g| g + 1)
}

fn renumber(group: &[usize]) -> Vec<usize> {
    let mut new = vec![usize::MAX; count(group)];
    let mut next = 0;
    group
        .iter()
        .map(|&g| {
            if new[g] == usize::MAX {
                new[g] = next;
                next += 1;
            }
            new[g]
        })
        .collect()
}

/// `SplitMix64`, so that the same start gives the same order on every machine.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn order(&mut self, n: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let j = usize::try_from(self.next() % (i as u64 + 1)).unwrap_or(0);
            order.swap(i, j);
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::{Graph, Random, count, groups};

    /// Tries every grouping of a small graph.
    fn best_of_all(graph: &Graph) -> i128 {
        fn go(graph: &Graph, group: &mut Vec<usize>, used: usize, best: &mut i128) {
            if group.len() == graph.len() {
                *best = (*best).max(graph.quality(group));
                return;
            }
            for next in 0..=used {
                group.push(next);
                go(graph, group, used.max(next + 1), best);
                group.pop();
            }
        }
        let mut best = i128::MIN;
        go(graph, &mut Vec::new(), 0, &mut best);
        best
    }

    /// Whether the links inside each group join all of it.
    fn is_connected(graph: &Graph, group: &[usize]) -> bool {
        (0..count(group)).all(|which| {
            let all: Vec<usize> = (0..graph.len())
                .filter(|&node| group[node] == which)
                .collect();
            let mut seen = vec![all[0]];
            let mut next = 0;
            while next < seen.len() {
                for link in &graph.near[seen[next]] {
                    if group[link.0] == which && !seen.contains(&link.0) {
                        seen.push(link.0);
                    }
                }
                next += 1;
            }
            seen.len() == all.len()
        })
    }

    // The method promises groups that hang together, and not the best grouping of all. So a network
    // of six items or more may miss the best. Here only some of seven do, and a search that starts
    // only once misses more.
    #[test]
    fn a_small_network_gets_the_best_of_all_groupings_or_nearly_always() {
        let mut random = Random(99);
        let mut missed = Vec::new();
        for case in 0..700_u64 {
            let n = if case < 400 {
                3 + usize::try_from(case % 4).unwrap()
            } else {
                7
            };
            let mut links = Vec::new();
            for a in 0..n {
                for b in 0..a {
                    if random.next() % 100 < 20 + (case % 5) * 12 {
                        links.push((a, b));
                    }
                }
            }
            let graph = Graph::new(n, &links);
            let found = groups(n, &links);
            if graph.quality(&found) != best_of_all(&graph) {
                assert_eq!(n, 7, "{links:?} {found:?}");
                missed.push(links);
            }
        }
        assert!(missed.len() <= 9, "{} of 300: {missed:?}", missed.len());
    }

    #[test]
    fn a_group_always_hangs_together() {
        for seed in 0..60 {
            let mut random = Random(seed);
            let links = random.order(200).into_iter().zip(random.order(200));
            let more = random.order(200).into_iter().zip(random.order(200));
            let links: Vec<_> = links.chain(more.take(60)).collect();
            let found = groups(200, &links);
            assert!(is_connected(&Graph::new(200, &links), &found), "{seed}");
        }
    }

    // The network of Zachary (1977). Its best modularity is 0.419790, proven by Brandes and others
    // (2008), <https://doi.org/10.1109/TKDE.2007.190689>.
    #[test]
    fn the_karate_club_gets_its_proven_best() {
        let friends: [(usize, &[usize]); 26] = [
            (0, &[1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 17, 19, 21, 31]),
            (1, &[2, 3, 7, 13, 17, 19, 21, 30]),
            (2, &[3, 7, 8, 9, 13, 27, 28, 32]),
            (3, &[7, 12, 13]),
            (4, &[6, 10]),
            (5, &[6, 10, 16]),
            (6, &[16]),
            (8, &[30, 32, 33]),
            (9, &[33]),
            (13, &[33]),
            (14, &[32, 33]),
            (15, &[32, 33]),
            (18, &[32, 33]),
            (19, &[33]),
            (20, &[32, 33]),
            (22, &[32, 33]),
            (23, &[25, 27, 29, 32, 33]),
            (24, &[25, 27, 31]),
            (25, &[31]),
            (26, &[29, 33]),
            (27, &[33]),
            (28, &[31, 33]),
            (29, &[32, 33]),
            (30, &[32, 33]),
            (31, &[32, 33]),
            (32, &[33]),
        ];
        let links: Vec<_> = friends
            .iter()
            .flat_map(|(a, others)| others.iter().map(|b| (*a, *b)))
            .collect();
        assert_eq!(links.len(), 78);
        let found = groups(34, &links);
        // The quality is the modularity times the square of the 156 link ends: 0.419790 * 24336.
        assert_eq!(Graph::new(34, &links).quality(&found), 10_216);
        assert_eq!(count(&found), 4);
    }

    #[test]
    fn a_store_can_have_no_links_or_one_item_that_all_link_to() {
        for (n, links, expected) in [
            (0, vec![], vec![]),
            (1, vec![], vec![0]),
            (3, vec![], vec![0, 1, 2]),
            // The same link in both directions counts once.
            (4, vec![(0, 1), (1, 0), (2, 3)], vec![0, 0, 1, 1]),
            (5, vec![(0, 1), (0, 2), (0, 3), (0, 4)], vec![0; 5]),
            (
                6,
                vec![(0, 1), (1, 2), (0, 2), (3, 4), (4, 5), (3, 5), (2, 3)],
                vec![0, 0, 0, 1, 1, 1],
            ),
        ] {
            assert_eq!(groups(n, &links), expected, "{links:?}");
        }
    }
}
