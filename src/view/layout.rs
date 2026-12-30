//! Gives every item a place around the owner, who stands at 0, 0.
//!
//! Each group of items fills a round area, and the areas lie around the owner without touching.
//! A place depends only on the groups and their order, so that the same store gives the same picture.

use std::f64::consts::TAU;

/// The room around one item.
const ROOM: f64 = 64.0;
/// The empty room at the edge of each area.
const EDGE: f64 = 46.0;
/// The room of the owner.
const MIDDLE: f64 = 120.0;
/// How far below the top of its area the name of a cluster ends. The items start further down.
const NAME: f64 = 22.0;
/// The size of the picture, in pixels for one step, from which no name covers another one.
const SMALLEST: f64 = 0.6;
/// How much wider than high the picture is, because a window is.
const WIDE: f64 = 1.75;
/// How many directions the search for a free place tries at each distance.
const DIRECTIONS: u32 = 72;
/// The part of a full turn that spreads points evenly over a circle.
const GOLDEN: f64 = 0.381_966_011_250_105;
/// The largest area whose items move apart after they are placed, because each looks at each other.
const RELAXED: usize = 60;

/// A round area with items, before it stretches to [`WIDE`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Area {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) radius: f64,
    /// Half the width and the height of the room for its name, which stands at the top.
    name: (f64, f64),
}

/// A group of items that gets an area.
pub(crate) struct Group {
    pub(crate) items: usize,
    /// The direction from the owner that it takes when it is free, as a part of a full turn.
    pub(crate) turn: f64,
    /// The width and the height of its name in pixels, or zeros without a name.
    pub(crate) name: (f64, f64),
}

impl Area {
    /// The middle and the half of its width and height, as the page draws it.
    pub(crate) fn drawn(self) -> [i32; 4] {
        [self.x * WIDE, self.y, self.radius * WIDE, self.radius].map(whole)
    }

    /// The middle of the lower edge of its name, as the page draws it.
    pub(crate) fn name_at(self) -> [i32; 2] {
        [self.x * WIDE, self.y - self.radius + NAME].map(whole)
    }

    /// The left, upper, right and lower edge of the room for its name.
    fn name_box(self) -> [f64; 4] {
        let ((wide, high), low) = (self.name, self.y - self.radius + NAME);
        [self.x - wide, low - high, self.x + wide, low]
    }

    /// Whether two areas share room, with the names of both.
    fn meets(self, other: Area) -> bool {
        let covers = |name: [f64; 4], area: Area| {
            let (x, y) = (
                area.x.clamp(name[0], name[2]),
                area.y.clamp(name[1], name[3]),
            );
            (x - area.x).hypot(y - area.y) < area.radius - EDGE / 2.0
        };
        let (one, two) = (self.name_box(), other.name_box());
        (self.x - other.x).hypot(self.y - other.y) < self.radius + other.radius
            || covers(one, other)
            || covers(two, self)
            || (one[0] < two[2] && two[0] < one[2] && one[1] < two[3] && two[1] < one[3])
    }
}

/// The places of a number of items in an area around 0, 0, the first one in the middle, and the
/// radius of the area.
fn inside(items: usize) -> (Vec<(f64, f64)>, f64) {
    let mut places: Vec<(f64, f64)> = (0..items)
        .map(|at| {
            let away = ROOM * 0.62 * (float(at) * 1.35).sqrt();
            let (y, x) = (float(at) * GOLDEN * TAU).sin_cos();
            (x * away, y * away)
        })
        .collect();
    if items <= RELAXED {
        for _ in 0..60 {
            for one in 0..items {
                for other in one + 1..items {
                    let (dx, dy) = (
                        places[other].0 - places[one].0,
                        places[other].1 - places[one].1,
                    );
                    let push = (ROOM / dx.hypot(dy).max(1.0) - 1.0).clamp(0.0, 1.0) * 0.25;
                    places[one].0 -= dx * push;
                    places[one].1 -= dy * push;
                    places[other].0 += dx * push;
                    places[other].1 += dy * push;
                }
            }
        }
    }
    let far = places.iter().map(|(x, y)| x.hypot(*y));
    let radius = far.fold(0.0, f64::max) + EDGE;
    (places, radius)
}

/// The nearest free place to the owner for the area of a group, first in the direction of the group.
/// Areas are only added, so the search starts where the last area that was no larger found its place.
fn free(radius: f64, group: &Group, taken: &[Area]) -> Area {
    let name = (
        group.name.0 / 2.0 / SMALLEST / WIDE,
        group.name.1 / SMALLEST,
    );
    let smaller = taken
        .iter()
        .filter(|other| other.radius <= radius && other.name.0 <= name.0 && other.name.1 <= name.1);
    let mut away = smaller
        .map(|other| other.x.hypot(other.y))
        .fold(MIDDLE + radius, f64::max);
    loop {
        for step in 0..DIRECTIONS {
            // The directions lie on both sides of the first one, the nearest first.
            let side = if step % 2 == 0 { 0.5 } else { -0.5 };
            let angle = (group.turn
                + f64::from(step.div_ceil(2)) * side * 2.0 / f64::from(DIRECTIONS))
                * TAU;
            let (y, x) = angle.sin_cos();
            let area = Area {
                x: x * away,
                y: y * away,
                radius,
                name,
            };
            if !taken.iter().any(|other| area.meets(*other)) {
                return area;
            }
        }
        away += radius.min(ROOM) / 4.0;
    }
}

/// The area of each group, and the places of its items in their order. An earlier group gets the
/// nearer place.
pub(crate) fn places(groups: &[Group]) -> Vec<(Area, Vec<(i32, i32)>)> {
    let owner = Area {
        x: 0.0,
        y: 0.0,
        radius: MIDDLE,
        name: (0.0, 0.0),
    };
    let mut taken = vec![owner];
    let mut found = Vec::new();
    for group in groups {
        let (places, radius) = inside(group.items);
        let area = free(radius, group, &taken);
        taken.push(area);
        let places = places.into_iter();
        let places = places.map(|(x, y)| (whole((area.x + x) * WIDE), whole(area.y + y)));
        found.push((area, places.collect()));
    }
    found
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a store has far fewer items than a float can count"
)]
fn float(number: usize) -> f64 {
    number as f64
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a picture is far smaller than the largest whole number"
)]
fn whole(number: f64) -> i32 {
    number.round() as i32
}
