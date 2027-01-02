"use strict";
// Turns the data of the page into the stars, the links and the clusters that the map draws.

/* exported starGraph, cut */
/** Every star and cluster also holds what changes while the map shows, such as how bright it is. */
function starGraph(data) {
  const stars = readStars(data.items);
  const starOf = new Map(stars.map((star) => [star.at, star]));
  const links = readLinks(data.links, stars, starOf);
  const neighbors = new Map(stars.map((star) => [star, new Set()]));
  for (const { a, b } of links) {
    a.links += 1;
    b.links += 1;
    neighbors.get(a).add(b);
    neighbors.get(b).add(a);
  }
  for (const star of stars) star.size = star.isOwner ? 17 : 6.2 + Math.min(8, Math.sqrt(star.links) * 1.5);
  shortenNames(stars);
  if (links.length > 600) chooseMainLinks(links);
  // The owner comes first, and then the stars with the most links.
  const ranked = [...stars].sort((a, b) => b.isOwner - a.isOwner || b.links - a.links);
  const clusters = readClusters(data.clusters);
  // How far the map reaches from its middle.
  const half = stars.concat(clusters).reduce(
    (most, one) => [
      Math.max(most[0], Math.abs(one.x) + (one.width || 60)),
      Math.max(most[1], Math.abs(one.y) + (one.height || 60)),
    ],
    [360, 240],
  );
  return { stars, starOf, links, neighbors, ranked, clusters, half };
}

/** A star for the owner, and for each item that has a place. */
function readStars(items) {
  const core = items.findIndex((item) => item.kind === "core");
  const stars = [];
  items.forEach((item, at) => {
    if (!item.place && at !== core) return;
    const isOwner = at === core;
    stars.push({
      at,
      item,
      isOwner,
      number: stars.length,
      name: item.title || item.path,
      word: item.word || "",
      isNear: isOwner || item.near,
      waits: item.status === "draft" || item.status === "set-aside",
      // Whether its name shows, where it stands beside the star, and how much of it is there.
      named: false,
      side: 0,
      ink: 0,
      x: isOwner ? 0 : item.place.x,
      y: isOwner ? 0 : item.place.y,
      cluster: item.place?.cluster ?? null,
      links: 0,
      // How bright it is.
      light: 1,
      // When it was born in the running history, in milliseconds.
      born: -Infinity,
    });
  });
  return stars;
}

/** One link for each two stars that belong together, and one from the owner to each star near by. */
function readLinks(links, stars, starOf) {
  const joined = new Map();
  for (const link of links) {
    const [a, b] = [starOf.get(link.from), starOf.get(link.to)];
    if (!a || !b || a === b) continue;
    const key = Math.min(a.number, b.number) * stars.length + Math.max(a.number, b.number);
    joined.set(key, [a, b]);
  }
  // A store without a page for its owner has a middle without a star.
  const owner = stars.find((star) => star.isOwner);
  if (owner) {
    for (const star of stars) {
      if (star.isNear && star !== owner) joined.set(owner.number * stars.length + star.number, [owner, star]);
    }
  }
  return [...joined.values()].map(([a, b]) => ({ a, b, ofOwner: a.isOwner || b.isOwner, isMain: true }));
}

/** A person with three names or more goes by the first one, unless somebody else has it too. */
function shortenNames(stars) {
  const firsts = stars.filter((star) => star.item.word).map((star) => star.name.split(" ")[0]);
  for (const star of stars) {
    const parts = star.name.split(" ");
    const isAlone = firsts.filter((first) => first === parts[0]).length === 1;
    star.short = star.item.word && parts.length > 2 && isAlone ? parts[0] : star.name;
  }
}

/** With many links, only the best one between two clusters shows until somebody comes closer. */
function chooseMainLinks(links) {
  const joined = new Set();
  for (const link of [...links].sort((p, q) => q.a.links + q.b.links - p.a.links - p.b.links)) {
    if (link.ofOwner) continue;
    const pair = [link.a.cluster ?? "", link.b.cluster ?? ""].sort().join(" ");
    link.isMain = link.a.cluster !== link.b.cluster && !joined.has(pair);
    joined.add(pair);
  }
}

function readClusters(clusters) {
  return clusters.map((cluster, at) => {
    const [x, y, width, height] = cluster.area;
    const lines = cluster.name.split(" · ").map((line) => cut(line, 28).toLocaleUpperCase());
    return { at, name: cluster.name, x, y, width, height, lines, nameAt: cluster.name_at, named: false, ink: 0, long: 0, from: 0 };
  });
}

/** The first words of a text, when it is longer than `most` characters, or its first characters when
 * the words leave less than half of them. */
function cut(text, most) {
  if (text.length <= most) return text;
  // A character can take two units, and the cut leaves no half of one.
  const start = text.slice(0, most).replace(/\p{Cs}$/u, "");
  const words = start.replace(/\s+\S*$/, "");
  return (words.length * 2 >= most ? words : start) + "…";
}
