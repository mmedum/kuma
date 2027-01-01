"use strict";
// What stands above the stars: the line of the home, the card of a cluster, the card of the star
// under the mouse, the history and the button to wander. `view.js` gives it the parts that the list
// and the pages use too.

/* exported homeScreen */
function homeScreen(parts) {
  const { data, main, make, sign, titleOf, pageOf, listOf, chosen, changed, day, neighbors, bestOf, reasonOf, marksOf } = parts;
  const { items, asks, clusters } = data;
  const box = document.getElementById("sky");
  // On the home the box of the search hangs below the header.
  const search = document.querySelector(".search");
  const core = items.findIndex((item) => item.kind === "core");
  // The most connections on a card, and the most bars of the history.
  const REASONS = 6;
  const BARS = 60;
  // How long the history runs at most, in milliseconds.
  const LONGEST = 12000;

  const clusterAt = (place) => "#/?cluster=" + place;
  const number = (filters) => chosen(new URLSearchParams(filters), []).length;
  const count = (many, one, more) => `${many.toLocaleString("en-US")} ${many === 1 ? one : more}`;

  // ---- The card of the star under the mouse ----

  const card = make("aside", { id: "about", hidden: true, ariaHidden: "true" });

  /** Shows the card on the side of the window where the star is not. */
  function showCard(at, isLeft) {
    card.hidden = at === null;
    card.classList.toggle("right", isLeft);
    if (at === null) return;
    const item = items[at];
    const rows = neighbors(at).map((found) => [items[found.item], reasonOf(found), marksOf(items[found.item], bestOf(found))]);
    card.replaceChildren(
      make("strong", { dir: "auto" }, titleOf(item)),
      ...marksOf(item, {}),
      item.description && !item.outside ? make("p", { dir: "auto" }, item.description) : "",
      ...rows.slice(0, REASONS).map(([other, reason, marks]) =>
        make("p", { className: "tie" }, sign(other.kind), reason ? make("span", { dir: "auto" }, reason) : "", make("b", { dir: "auto" }, titleOf(other)), ...marks),
      ),
      rows.length > REASONS ? make("small", {}, `and ${rows.length - REASONS} more`) : "",
    );
  }

  // ---- The map ----

  const isWide = matchMedia("(min-width: 64rem)");
  let map = null;

  /** The boxes that no name may cover. */
  function controls() {
    const found = [document.querySelector("header"), search, ...document.querySelectorAll("[data-over]")];
    return found.map((one) => {
      const { left, top, right, bottom } = one.getBoundingClientRect();
      return [left - 6, top - 6, right + 6, bottom + 6];
    });
  }

  /** The map, made when a wide window first shows it. A browser without WebGL has none. */
  function mapOf() {
    if (!isWide.matches) return null;
    if (map === null) {
      box.hidden = false;
      map = starMap(data, {
        box,
        length: Math.min(LONGEST, 2500 + items.length * 150),
        signOf: parts.signOf,
        controls,
        over: showCard,
        open: (at) => (location.hash = pageOf(items[at])),
        openCluster: (at) => {
          if (at !== null && location.hash === clusterAt(at)) map.toCluster(at);
          else if (at !== null) location.hash = clusterAt(at);
          // A click beside the list closes it, as one beside a page does.
          else if (/^#\/(\?cluster=|list)/.test(location.hash)) location.hash = "#/";
        },
      });
      if (map) {
        document.body.append(card);
        // The tests of the page read it; nothing else does.
        box.state = map.state;
      } else box.hidden = true;
      map ??= false;
    }
    return map || null;
  }

  function buttons(sky) {
    const button = (label, title, click) => {
      const one = make("button", { type: "button", title, ariaLabel: title }, label);
      one.addEventListener("click", () => click(one));
      return one;
    };
    return make(
      "div",
      { className: "zoom" },
      button("+", "Closer", () => sky.zoomBy(1.5)),
      button("−", "Farther", () => sky.zoomBy(1 / 1.5)),
    );
  }

  function signs() {
    const kinds = [...new Set(items.filter((item) => item.place).map((item) => item.kind))].sort();
    return make(
      "details",
      { className: "signs" },
      make("summary", {}, "What do the signs mean?"),
      ...kinds.map((kind) => make("p", {}, sign(kind), kind)),
      make("p", {}, make("i", { className: "sign ring" }), "new since your last visit"),
      make("p", {}, make("i", { className: "sign dashed" }), "waits for your yes"),
      make("p", {}, "A cloud holds items that are linked with each other. Kuma finds it from the links."),
    );
  }

  /** The line of the home. Each number opens the list of what it counts. */
  function line() {
    const fresh = number({ new: 1 });
    const waits = asks.filter((ask) => ask.what === "proposal").length;
    const due = asks.filter((ask) => ask.what === "check").length;
    const said = [
      fresh > 0 ? make("a", { href: listOf({ new: 1 }) }, count(fresh, "item is", "items are") + " new since your last visit") : "",
      waits > 0 ? make("a", { href: listOf({ show: "proposal" }) }, count(waits, "note waits", "notes wait") + " for your yes") : "",
      due > 0 ? make("a", { href: listOf({ show: "check" }) }, count(due, "note is", "notes are") + " to be checked again") : "",
    ].filter(Boolean);
    return said.length > 0 ? make("p", { className: "news" }, ...said) : "";
  }

  /** The card of one cluster, with the ways to the clusters that it is linked with. */
  function clusterCard(at) {
    const ways = new Map();
    for (const link of data.links) {
      const [a, b] = [items[link.from].place?.cluster ?? null, items[link.to].place?.cluster ?? null];
      if (a === b || a === null || b === null || (a !== at && b !== at)) continue;
      const other = a === at ? b : a;
      ways.set(other, (ways.get(other) || 0) + 1);
    }
    const best = [...ways].sort((p, q) => q[1] - p[1] || p[0] - q[0]).slice(0, 5);
    return make(
      "nav",
      { className: "cluster", ariaLabel: "Cluster" },
      make("strong", { dir: "auto" }, clusters[at].name),
      make("a", { href: listOf({ cluster: at }) }, count(number({ cluster: at }), "item", "items") + " as a list"),
      best.length > 0 ? make("span", {}, "Linked with") : "",
      ...best.map(([other]) => make("a", { className: "way", href: clusterAt(other), dir: "auto" }, clusters[other].name)),
    );
  }

  /** Puts these things above the stars. */
  function over(sky, ...content) {
    main.replaceChildren(...content.filter(Boolean));
    for (const one of main.children) one.dataset.over = "";
    const lowest = main.querySelector(".news")?.getBoundingClientRect().bottom;
    const strip = main.querySelector(".strip")?.getBoundingClientRect().top;
    const head = search.getBoundingClientRect().bottom;
    sky.leave({ left: 0, right: 0, top: (lowest ?? head) + 14, bottom: (strip ? innerHeight - strip : 0) + 20 });
  }

  /** The home, or one cluster of it. Says false when the window or the browser has no stars. */
  function showHome(filters) {
    const sky = mapOf();
    if (!sky) return false;
    const cluster = Number(filters.get("cluster") ?? NaN);
    const isEmpty = items.every((item) => item.kind === "core");
    rest(sky);
    over(
      sky,
      isEmpty ? make("p", { className: "news" }, "Nothing is saved yet. Tell Claude something worth keeping.") : line(),
      clusters[cluster] ? clusterCard(cluster) : "",
      // From inside a cluster, the box would lie on the stars beside it.
      isEmpty || clusters[cluster] ? "" : signs(),
      buttons(sky),
    );
    if (clusters[cluster]) sky.toCluster(cluster);
    else sky.reset();
    document.title = "Kuma";
    return true;
  }

  /** Ends everything that belongs to another screen. */
  function rest(sky) {
    sky.finish();
    sky.point(null);
    sky.choose(null);
    sky.mark(null);
    sky.calm(false);
  }

  /** Keeps the map beside the list. The list slides in, so its box on the screen is not yet the one
   * that it gets. */
  function leaveList(sky) {
    sky.leave({ left: main.offsetLeft + main.offsetWidth, right: 0, top: document.querySelector("header").offsetHeight + 14, bottom: 20 });
  }
  addEventListener("resize", () => {
    if (map && isWide.matches && document.body.dataset.screen === "list") leaveList(map);
  });

  /** The stars beside the list: the items that it holds stay bright. */
  function besideList(places) {
    const sky = mapOf();
    if (!sky) return;
    rest(sky);
    leaveList(sky);
    sky.reset();
    sky.mark(places && new Set(places));
  }

  /** The stars behind the page of an item. */
  function behindPage(at) {
    const sky = mapOf();
    if (!sky) return;
    rest(sky);
    sky.leave({ left: 0, right: 0, top: document.querySelector("header").offsetHeight, bottom: 0 });
    sky.toItem(at);
    sky.calm(true);
  }

  // ---- The history ----

  /** The day on which a period starts: the day itself, its week or its month. */
  function startOf(date, size) {
    if (size === "day") return date;
    if (size === "month") return date.slice(0, 7) + "-01";
    if (size === "year") return date.slice(0, 4) + "-01-01";
    const time = new Date(date + "T00:00:00Z");
    time.setUTCDate(time.getUTCDate() - ((time.getUTCDay() + 6) % 7));
    return time.toISOString().slice(0, 10);
  }

  /** The periods in which something was saved, each with its items, in the smallest size that fits. */
  function periods() {
    const places = chosen(new URLSearchParams(), []).filter((at) => /^\d{4}-\d\d-\d\d$/.test(items[at].created));
    places.sort((a, b) => items[a].created.localeCompare(items[b].created) || a - b);
    for (const size of ["day", "week", "month", "year"]) {
      const found = new Map();
      for (const at of places) {
        const start = startOf(items[at].created, size);
        if (!found.has(start)) found.set(start, { start, items: [] });
        found.get(start).items.push(at);
      }
      if (found.size <= BARS || size === "year") return { size, list: [...found.values()] };
    }
  }

  /** The history: it runs from the first item to today, and the strip shows one period of it. The
   * address holds that period, so that Back finds it again. */
  function showHistory(filters) {
    const sky = mapOf();
    if (!sky) return false;
    rest(sky);
    const { size, list } = periods();
    const most = Math.max(1, ...list.map((one) => one.items.length));
    const said = make("p", { className: "when", role: "status" });
    const bars = list.map((one) => {
      const label = `${size === "day" ? "" : size + " of "}${day(one.start)}: ${count(one.items.length, "item", "items")}`;
      const bar = make("button", { type: "button", className: "bar", title: label, ariaLabel: label }, make("i"));
      bar.firstChild.style.height = 12 + (one.items.length / most) * 88 + "%";
      return bar;
    });
    const again = make("button", { type: "button" }, "Play");
    // The big date runs with the history, and a line shows how far it is.
    const date = make("p", { className: "date", ariaHidden: "true" });
    const head = make("i", { className: "head" });
    const strip = make("div", { className: "strip" }, again, said, make("div", { className: "bars" }, ...bars, head));
    over(sky, buttons(sky), strip, date);
    sky.reset();
    document.title = "History · Kuma";

    const paint = (from, to) => bars.forEach((bar, at) => bar.classList.toggle("on", at >= from && at <= to));
    const days = list.flatMap((one, at) => {
      const shown = one.items.filter((place) => items[place].place);
      // A long history lights several stars at once.
      const part = Math.max(1, Math.ceil(items.length / 400));
      const steps = [];
      for (let start = 0; start < shown.length; start += part) {
        const done = Math.min(1, (start + part) / shown.length);
        steps.push({ far: (at + done) / list.length, items: shown.slice(start, start + part) });
      }
      return steps;
    });
    const showAll = () => {
      strip.classList.remove("running");
      date.textContent = "";
      paint(0, bars.length);
      again.textContent = "Play again";
      const all = list.reduce((sum, one) => sum + one.items.length, 0);
      said.replaceChildren(list.length === 0 ? "Nothing is saved yet." : `${count(all, "item", "items")} since ${day(items[list[0].items[0]].created)}. Choose a bar, or drag over some, to see one period.`);
    };
    const play = () => {
      history.replaceState(history.state, "", "#/history");
      sky.choose(null);
      again.textContent = "Skip";
      strip.classList.add("running");
      head.style.left = "0";
      paint(0, bars.length);
      sky.play(days, (step) => {
        if (!step) return showAll();
        const newest = items[step.items[step.items.length - 1]];
        head.style.left = step.far * 100 + "%";
        date.textContent = day(newest.created);
        said.replaceChildren(make("span", { dir: "auto" }, titleOf(newest)));
      });
    };
    again.addEventListener("click", () => (sky.isPlaying() ? sky.finish() : play()));

    let first = null;
    const choose = (at) => {
      sky.finish();
      const [from, to] = [Math.min(first, at), Math.max(first, at)];
      const inside = list.slice(from, to + 1).flatMap((one) => one.items);
      const ends = [items[inside[0]].created, items[inside[inside.length - 1]].created];
      history.replaceState(history.state, "", "#/history?" + new URLSearchParams({ from: ends[0], to: ends[1] }));
      paint(from, to);
      sky.choose(new Set(inside));
      said.replaceChildren(
        ends[0] === ends[1] ? day(ends[0]) : day(ends[0]) + " to " + day(ends[1]),
        ": ",
        make("a", { href: listOf({ from: ends[0], to: ends[1] }) }, count(inside.length, "item", "items")),
      );
    };
    bars.forEach((bar, at) => {
      bar.addEventListener("pointerdown", (event) => {
        event.preventDefault();
        first = at;
        choose(at);
      });
      bar.addEventListener("pointerenter", (event) => {
        if (event.buttons > 0 && first !== null) choose(at);
      });
      // Only the keyboard gives a click without a pointer.
      bar.addEventListener("click", (event) => {
        if (event.detail > 0) return;
        first = at;
        choose(at);
      });
    });
    const barOf = (date) => list.findIndex((one) => one.items.some((place) => items[place].created === date));
    const [from, to] = [barOf(filters.get("from")), barOf(filters.get("to"))];
    if (from >= 0 && to >= 0) {
      first = from;
      choose(to);
      strip.classList.remove("running");
      again.textContent = "Play again";
    } else if (sky.isStill()) showAll();
    else play();
    return true;
  }

  // ---- Wander ----

  const seen = new Set();

  /** The next item to look at: one that is linked with this page when possible, and else one that has
   * not changed for a long time. None comes twice until all have come. */
  function wander(from) {
    if (from !== undefined) seen.add(from);
    const all = items.map((_, at) => at).filter((at) => items[at].place);
    if (all.every((at) => seen.has(at))) seen.clear();
    const oldest = (places) =>
      places.filter((at) => !seen.has(at) && at !== from).sort((a, b) => changed(items[a]).localeCompare(changed(items[b])));
    const beside = from === undefined ? [] : oldest(neighbors(from).map((found) => found.item).filter((at) => items[at].place));
    const rest_ = oldest(all);
    // Any of the older half, so that two visits do not start with the same item.
    const next = beside[0] ?? rest_[Math.floor(Math.random() * Math.ceil(rest_.length / 2))];
    if (next === undefined) return;
    seen.add(next);
    location.hash = pageOf(items[next]);
  }

  return { showHome, showHistory, besideList, behindPage, wander, isWide, point: (at) => map && map.point(at), starBox: (at) => (map && map.boxOf(at)) || null };
}
