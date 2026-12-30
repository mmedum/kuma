//! The map of the store: which items stand together, what such a cluster is called, and where each
//! item stands around the owner. Everything comes from the links, so nobody has to name a cluster.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use sha2::{Digest as _, Sha256};

use crate::page::kinds::Kinds;
use crate::view::word::PERSON;
use crate::view::{Item, Link, clusters, layout};

/// The kind of a project, which the owner works on.
pub(crate) const PROJECT: &str = "project";
/// The fewest items of a cluster.
const FEWEST: usize = 3;
/// What stands between the two titles of a name, which the page writes on two lines.
const BETWEEN: &str = " · ";
/// The most characters of a line of a name. The page cuts a longer one.
const LONGEST: usize = 28;

/// How well the title of an item names a cluster, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Names {
    /// A topic page.
    Topic,
    /// A project.
    Project,
    /// Any other item.
    Other,
}

/// An item that has a place on the map.
struct Star<'a> {
    path: &'a str,
    title: &'a str,
    kind: &'a str,
    created: &'a str,
    names: Names,
    /// Whether it is a person, who stands near the owner when no cluster takes them.
    is_person: bool,
}

/// Where an item stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct Place {
    pub(crate) x: i32,
    pub(crate) y: i32,
    /// The place of its cluster in the list of clusters.
    pub(crate) cluster: Option<usize>,
}

/// A group of items that are linked more to each other than to the rest.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Cluster {
    pub(crate) name: String,
    /// The middle, and the half of the width and of the height.
    area: [i32; 4],
    /// The middle of the lower edge of its name.
    name_at: [i32; 2],
}

/// Gives each item that is a star its place, and returns the clusters.
pub(crate) fn place(items: &mut [Item], links: &[Link], kinds: &Kinds) -> Vec<Cluster> {
    let kind_of = |item: &Item| kinds.kinds.iter().find(|kind| kind.name == item.kind);
    let mut stars = Vec::new();
    let mut numbers = BTreeMap::new();
    for (at, item) in items.iter().enumerate() {
        let kind = kind_of(item);
        // An item without a star is only in the list and the search.
        let is_over = matches!(item.status.as_str(), "deprecated" | "rejected");
        let Some(kind) = kind.filter(|kind| !is_over && !item.outside && !kind.is_history()) else {
            continue;
        };
        numbers.insert(at, stars.len());
        stars.push(Star {
            path: &item.path,
            title: &item.title,
            kind: &item.kind,
            created: &item.created,
            names: match kind.name.as_str() {
                _ if kind.is_topic() => Names::Topic,
                PROJECT => Names::Project,
                _ => Names::Other,
            },
            is_person: kind.name == PERSON,
        });
    }
    let links: Vec<_> = links
        .iter()
        .filter_map(|link| Some((*numbers.get(&link.from)?, *numbers.get(&link.to)?)))
        .collect();
    let (clusters, places) = of(&stars, &links);
    for (at, place) in numbers.into_keys().zip(places) {
        items[at].place = Some(place);
    }
    clusters
}

/// The clusters, and the place of each star in its order. `links` joins two stars each.
fn of(stars: &[Star], links: &[(usize, usize)]) -> (Vec<Cluster>, Vec<Place>) {
    let mut near = vec![Vec::new(); stars.len()];
    for &(a, b) in links {
        near[a].push(b);
        near[b].push(a);
    }
    for list in &mut near {
        list.sort_unstable();
        list.dedup();
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (star, group) in clusters::groups(stars.len(), links).into_iter().enumerate() {
        groups.entry(group).or_default().push(star);
    }
    let (mut together, alone): (Vec<_>, Vec<_>) = groups
        .into_values()
        .partition(|group| group.len() >= FEWEST);
    // The largest cluster stands nearest to the owner. Its oldest item gives it a direction, because
    // that item stays when others come.
    together.sort_by_key(|group| (Reverse(group.len()), oldest(stars, group)));
    let mut loose: BTreeMap<(bool, &str), Vec<usize>> = BTreeMap::new();
    for star in alone.into_iter().flatten() {
        let about = &stars[star];
        let key = (!about.is_person, about.kind);
        loose.entry(key).or_default().push(star);
    }
    let people = loose.keys().filter(|(is_other, _)| !is_other).count();
    let mut loose = loose.into_values();
    let mut all: Vec<(Vec<usize>, Option<usize>)> = Vec::new();
    all.extend(loose.by_ref().take(people).map(|group| (group, None)));
    let numbered = together.into_iter().enumerate();
    all.extend(numbered.map(|(at, group)| (group, Some(at))));
    all.extend(loose.map(|group| (group, None)));

    let mut clusters = Vec::new();
    let mut places = vec![None; stars.len()];
    let mut names = Vec::new();
    let mut sizes = Vec::new();
    for (group, cluster) in &mut all {
        let turn = direction(oldest(stars, group).1);
        let inner = sort(stars, group, &near);
        let name = cluster.map(|_| name(stars, group, &inner));
        sizes.push(layout::Group {
            items: group.len(),
            turn,
            name: name.as_deref().map_or((0.0, 0.0), room),
        });
        names.push(name);
    }
    let areas = layout::places(&sizes);
    for (((group, cluster), name), (area, inside)) in all.into_iter().zip(names).zip(areas) {
        if let Some(name) = name {
            clusters.push(Cluster {
                name,
                area: area.drawn(),
                name_at: area.name_at(),
            });
        }
        for (star, (x, y)) in group.into_iter().zip(inside) {
            places[star] = Some(Place { x, y, cluster });
        }
    }
    (clusters, places.into_iter().flatten().collect())
}

/// Sorts a group by the number of links inside it, the most first, and returns these numbers.
fn sort(stars: &[Star], group: &mut [usize], near: &[Vec<usize>]) -> BTreeMap<usize, usize> {
    let all: BTreeSet<usize> = group.iter().copied().collect();
    let count = |star: usize| {
        near[star]
            .iter()
            .filter(|other| all.contains(other))
            .count()
    };
    let inner: BTreeMap<_, _> = group.iter().map(|star| (*star, count(*star))).collect();
    group.sort_by_key(|star| {
        (
            Reverse(inner[star]),
            stars[*star].created,
            stars[*star].path,
        )
    });
    inner
}

/// About the width and the height of a name on the page, in pixels. A character of Chinese, Japanese
/// or Korean is wider than a letter.
fn room(name: &str) -> (f64, f64) {
    let lines = name.split(BETWEEN).map(|line| {
        let wide = |sign: char| if sign >= '\u{1100}' { 19.0 } else { 14.0 };
        line.chars().take(LONGEST).map(wide).sum::<f64>()
    });
    lines.fold((0.0, 0.0), |(wide, high), line| {
        (line.max(wide), high + 20.0)
    })
}

/// The day and the path of the first item of a group.
fn oldest<'a>(stars: &[Star<'a>], group: &[usize]) -> (&'a str, &'a str) {
    let items = group
        .iter()
        .map(|star| (stars[*star].created, stars[*star].path));
    items.min().unwrap_or_default()
}

/// A direction for a path, as a part of a full turn.
fn direction(path: &str) -> f64 {
    let hash = Sha256::digest(path.as_bytes());
    f64::from(u16::from_be_bytes([hash[0], hash[1]])) / f64::from(u16::MAX)
}

/// The title of the item that at least half of the others link with, a topic page first and then a
/// project, or else the two titles with the most links. `group` starts with the most linked item.
fn name(stars: &[Star], group: &[usize], inner: &BTreeMap<usize, usize>) -> String {
    let leads = group
        .iter()
        .filter(|star| inner[star] * 2 + 1 >= group.len());
    // The first of the best ones has the most links.
    if let Some(lead) = leads.min_by_key(|star| stars[**star].names) {
        return stars[*lead].title.to_owned();
    }
    let titles: Vec<&str> = group
        .iter()
        .take(2)
        .map(|star| stars[*star].title)
        .collect();
    titles.join(BETWEEN)
}

#[cfg(test)]
mod tests {
    use super::{Names, Place, Star, of};

    fn star<'a>(path: &'a str, kind: &'a str) -> Star<'a> {
        Star {
            path,
            title: path,
            kind,
            created: "2026-12-01",
            names: match kind {
                "concept" => Names::Topic,
                "project" => Names::Project,
                _ => Names::Other,
            },
            is_person: kind == "person",
        }
    }

    /// How far a place is from the owner, on a map that is not stretched to the shape of a window.
    fn away(place: &Place) -> f64 {
        (f64::from(place.x) / 1.75).hypot(f64::from(place.y))
    }

    #[test]
    fn a_cluster_is_called_after_the_item_that_half_of_it_links_with() {
        // The second item links with two of the four others, and these link with each other.
        let dense = [
            (0, 1),
            (1, 2),
            (0, 2),
            (0, 3),
            (0, 4),
            (2, 3),
            (2, 4),
            (3, 4),
        ];
        for (kinds, links, expected) in [
            // A topic page comes before a project with more links.
            (
                ["project", "concept", "fact", "fact", "fact"],
                vec![(0, 1), (0, 2), (0, 3), (0, 4), (1, 2), (1, 3)],
                "b",
            ),
            // Two links of four are half.
            (
                ["project", "concept", "fact", "fact", "fact"],
                dense.to_vec(),
                "b",
            ),
            // A project comes before any other item with more links.
            (
                ["fact", "project", "fact", "fact", "fact"],
                dense.to_vec(),
                "b",
            ),
            // One link of four is less than half.
            (
                ["project", "concept", "fact", "fact", "fact"],
                vec![(0, 1), (0, 2), (0, 3), (0, 4)],
                "a",
            ),
            (
                ["fact", "fact", "fact", "fact", "fact"],
                vec![(0, 1), (0, 2), (0, 3), (0, 4)],
                "a",
            ),
        ] {
            let paths = ["a", "b", "c", "d", "e"];
            let stars: Vec<Star> = paths.iter().zip(kinds).map(|(p, k)| star(p, k)).collect();
            let (clusters, _) = of(&stars, &links);
            let names: Vec<&str> = clusters.iter().map(|one| one.name.as_str()).collect();
            assert_eq!(names, [expected], "{links:?}");
        }
        // In a ring of six, each item links with two of the five others.
        let paths = ["a", "b", "c", "d", "e", "f"];
        let stars: Vec<Star> = paths.iter().map(|path| star(path, "fact")).collect();
        let ring: Vec<_> = (0..6).map(|at| (at, (at + 1) % 6)).collect();
        let (clusters, _) = of(&stars, &ring);
        assert!(
            clusters.iter().all(|one| one.name.contains(" · ")),
            "{clusters:?}"
        );
    }

    #[test]
    fn two_linked_items_are_no_cluster_and_a_person_without_one_stands_nearest() {
        let three: Vec<Star> = ["a", "b", "c"].map(|path| star(path, "fact")).into();
        assert_eq!(of(&three, &[(0, 1), (1, 2)]).0.len(), 1);
        assert_eq!(of(&three[..2], &[(0, 1)]).0.len(), 0);
        // Twelve groups of four, a pair, and a person without a link.
        let paths: Vec<String> = (0..51).map(|at| format!("{at:02}")).collect();
        let stars: Vec<Star> = paths
            .iter()
            .enumerate()
            .map(|(at, path)| star(path, if at == 50 { "person" } else { "fact" }))
            .collect();
        let mut links = vec![(48, 49)];
        for group in 0..12 {
            for one in 0..4 {
                links.extend((0..one).map(|other| (group * 4 + one, group * 4 + other)));
            }
        }
        let (clusters, places) = of(&stars, &links);
        assert_eq!(clusters.len(), 12);
        assert_eq!((places[48].cluster, places[50].cluster), (None, None));
        for other in &places[..48] {
            assert!(other.cluster.is_some());
            assert!(away(&places[50]) < away(other), "{other:?}");
        }
    }

    #[test]
    fn the_name_of_a_cluster_covers_no_other_name_and_no_item() {
        // Twelve rings of six, each called after two titles of 28 letters.
        let titles: Vec<String> = (0..72)
            .map(|at| format!("{at:02}{}", "m".repeat(26)))
            .collect();
        let stars: Vec<Star> = titles.iter().map(|title| star(title, "fact")).collect();
        let links: Vec<_> = (0..72).map(|at| (at, at / 6 * 6 + (at + 1) % 6)).collect();
        let (clusters, places) = of(&stars, &links);
        assert_eq!(clusters.len(), 12);
        // Two lines of 28 letters take 392 by 40 pixels, when 0.6 pixels show one step of the map.
        let (wide, high) = (653, 66);
        for (at, one) in clusters.iter().enumerate() {
            assert!(one.name.contains(" · "), "{one:?}");
            let [x, y] = one.name_at;
            for other in &clusters[..at] {
                let [dx, dy] = [other.name_at[0] - x, other.name_at[1] - y];
                assert!(
                    dx.abs() >= wide - 2 || dy.abs() >= high - 2,
                    "{one:?} {other:?}"
                );
            }
            for star in &places {
                let is_beside = (star.x - x).abs() > wide / 2;
                assert!(
                    is_beside || star.y > y || star.y < y - high,
                    "{one:?} {star:?}"
                );
            }
        }
    }

    #[test]
    fn every_item_has_room_and_the_same_store_gives_the_same_map() {
        for size in [1, 30, 1000] {
            let paths: Vec<String> = (0..size).map(|at| format!("facts/{at}.md")).collect();
            let stars: Vec<Star> = paths.iter().map(|path| star(path, "fact")).collect();
            // One item has a hundred links, the others form groups, and every tenth has no link.
            let links: Vec<_> = (1..size)
                .filter(|at| at % 10 != 0)
                .map(|at| (at, if at <= 110 { 0 } else { at / 40 * 40 + 1 }))
                .filter(|(a, b)| a != b)
                .collect();
            let (clusters, places) = of(&stars, &links);
            assert_eq!(places.len(), size);
            for (at, one) in places.iter().enumerate() {
                assert!(away(one) > 100.0, "{one:?} stands on the owner");
                for other in &places[..at] {
                    let (dx, dy) = (one.x - other.x, one.y - other.y);
                    let apart = f64::from(dx).hypot(f64::from(dy));
                    assert!(apart > 30.0, "{one:?} {other:?}");
                }
            }
            assert_eq!(of(&stars, &links), (clusters, places));
        }
    }
}
