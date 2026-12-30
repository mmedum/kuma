"use strict";
// Draws a line from each card around a page to the place in the page that holds the link, and lets
// the page and its cards grow out of their stars. `item.js` calls both for each page that it shows.

/* exported drawTies, grow */
/** `ties` holds, for each line, its card, the side of the page where it stands, its place in the page
 * if it has one, and its two directions. Returns what puts the lines in their places again. */
function drawTies(around, article, ties) {
  const SPACE = "http://www.w3.org/2000/svg";
  const picture = document.createElementNS(SPACE, "svg");
  picture.setAttribute("class", "ties");
  picture.setAttribute("aria-hidden", "true");
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  for (const tie of ties) {
    tie.group = document.createElementNS(SPACE, "g");
    tie.line = document.createElementNS(SPACE, "path");
    tie.heads = document.createElementNS(SPACE, "path");
    tie.line.setAttribute("class", "line");
    tie.heads.setAttribute("class", "head");
    tie.group.append(tie.line, tie.heads);
    tie.group.style.color = tie.color;
    if (tie.card.classList.contains("waits")) tie.group.classList.add("waits");
    const both = [tie.card, ...(tie.spot ? [tie.spot] : [])];
    const light = (isOn) => {
      for (const one of [tie.group, ...both]) one.classList.toggle("lit", isOn);
      picture.classList.toggle("over", isOn);
      tie.run?.remove();
      if (!isOn || still.matches) return;
      // A light runs the way that the link points, and from the page when both point to each other.
      tie.run = tie.line.cloneNode();
      tie.run.setAttribute("class", tie.isOut ? "run out" : "run");
      tie.run.setAttribute("pathLength", "1");
      tie.group.append(tie.run);
    };
    for (const one of both) {
      one.addEventListener("pointerenter", () => light(true));
      one.addEventListener("pointerleave", () => light(false));
      one.addEventListener("focus", () => light(true));
      one.addEventListener("blur", () => light(false));
    }
  }
  around.prepend(picture);

  const clamp = (value, least, most) => Math.max(least, Math.min(most, value));

  /** An arrow head with its point at x, y, that looks to the right, left, bottom or top. */
  const head = (x, y, dx, dy) =>
    `M${x} ${y}L${x - dx * 7 - dy * 4} ${y - dy * 7 - dx * 4}L${x - dx * 7 + dy * 4} ${y - dy * 7 + dx * 4}z`;

  function place() {
    const whole = around.getBoundingClientRect();
    const page = article.getBoundingClientRect();
    for (const tie of ties) {
      // A card that has no room is not on the page, and its line neither.
      if (!tie.card.isConnected) {
        tie.group.remove();
        continue;
      }
      picture.append(tie.group);
      const card = tie.card.getBoundingClientRect();
      // A link that the page itself does not hold comes from the card, so it goes to the title.
      const spot = (tie.spot || tie.title).getClientRects()[0] || page;
      const [dx, dy] = { left: [1, 0], right: [-1, 0], top: [0, 1], below: [0, -1] }[tie.side];
      let from, to;
      if (dx) {
        from = [dx > 0 ? card.right : card.left, card.top + card.height / 2];
        // A place that is scrolled away stands at the edge of what shows.
        to = [dx > 0 ? page.left : page.right, clamp(spot.top + spot.height / 2, page.top + 24, page.bottom - 24)];
      } else {
        from = [card.left + card.width / 2, dy > 0 ? card.bottom : card.top];
        to = [clamp(from[0], page.left + 40, page.right - 40), dy > 0 ? page.top : page.bottom];
      }
      const [x, y, toX, toY] = [from[0] - whole.left, from[1] - whole.top, to[0] - whole.left, to[1] - whole.top];
      const [bendX, bendY] = [((toX - x) / 2) * Math.abs(dx), ((toY - y) / 2) * Math.abs(dy)];
      tie.line.setAttribute("d", `M${x} ${y}C${x + bendX} ${y + bendY} ${toX - bendX} ${toY - bendY} ${toX} ${toY}`);
      tie.run?.setAttribute("d", tie.line.getAttribute("d"));
      tie.heads.setAttribute("d", (tie.isIn ? head(toX, toY, dx, dy) : "") + (tie.isOut ? head(x, y, -dx, -dy) : ""));
    }
  }
  const watch = new ResizeObserver(place);
  for (const one of [around, article]) watch.observe(one);
  // The text scrolls, and in a very low window also a column of cards.
  around.addEventListener("scroll", place, { capture: true, passive: true });
  place();
  return place;
}

/** Moves each element from the box where it was before to its place. A box is null when the element
 * comes from nowhere, and then it only appears. The lines come at the end, from the page to the cards, and `placeTies` first puts
 * them where the cards then are. */
function grow(around, starts, placeTies) {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const EASE = "cubic-bezier(0.2, 0, 0, 1)";
  const LONG = 320;
  const moves = [];
  for (const { element, from } of starts) {
    const to = element.getBoundingClientRect();
    if (to.width === 0) continue;
    const first = { opacity: 0 };
    if (from) {
      const [dx, dy] = [from.left + from.width / 2 - to.left - to.width / 2, from.top + from.height / 2 - to.top - to.height / 2];
      first.transform = `translate(${dx}px, ${dy}px) scale(${Math.min(1, Math.max(0.06, from.width / to.width))})`;
    }
    moves.push(element.animate([first, { opacity: 1, offset: 0.6 }, { opacity: 1, transform: "none" }], { duration: LONG, easing: EASE }));
  }
  // While the cards move, a line has no place yet.
  for (const one of around.querySelectorAll(".ties")) {
    one.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 60, delay: LONG, fill: "backwards" });
  }
  // A dashed line cannot draw itself, so it only appears.
  for (const one of around.querySelectorAll("aside h2, .more, .head, .waits .line")) {
    one.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 200, delay: LONG, fill: "backwards" });
  }
  for (const line of around.querySelectorAll("g:not(.waits) > .line")) {
    const long = line.getTotalLength();
    const drawn = { strokeDasharray: `${long} ${long}` };
    // The line starts at its card, so a negative offset leaves its end at the page.
    line.animate([{ ...drawn, strokeDashoffset: -long }, { ...drawn, strokeDashoffset: 0 }], { duration: 420, delay: LONG, easing: EASE, fill: "backwards" });
  }
  Promise.allSettled(moves.map((move) => move.finished)).then(placeTies);
}
