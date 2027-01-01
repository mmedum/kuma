"use strict";
// The page of one item: its text in the middle, and the items that it is linked with as cards around
// it. `ties.js` draws the lines between them. `view.js` gives it the parts that the list uses too.

/* exported itemScreen */
function itemScreen(parts) {
  const { data, main, bodies, at, core, make, sign, titleOf, pageOf, listOf, day, neighbors, bestOf, reasonOf, marksOf, kindOf, STATUS } = parts;
  const { copies, copier, starBox, leave } = parts;
  const { items } = data;
  const isWide = matchMedia("(min-width: 68.01rem)");

  // The most cards at each side of a page.
  const MOST = { top: 12, below: 12, left: 6, right: 6 };
  function card(found) {
    const item = items[found.item];
    const reason = bestOf(found);
    const about = reasonOf(found);
    const waits = item.status === "draft" || item.status === "set-aside" || reason.mark === "proposed" || reason.mark === "set-aside";
    const element = make(
      "a",
      { className: "card" + (waits ? " waits" : ""), href: pageOf(item) },
      make("strong", { dir: "auto" }, titleOf(item)),
      about ? make("span", { dir: "auto" }, about) : "",
      ...marksOf(item, reason),
      reason.text && !reason.isHere ? make("small", {}, "says that page") : "",
    );
    return element;
  }

  /** How many cards each group gets when there is room for `room` of them: one after the other. */
  function share(groups, room) {
    const parts = groups.map(() => 0);
    for (let left = room, isMore = true; left > 0 && isMore; ) {
      isMore = false;
      groups.forEach((group, at) => {
        if (left > 0 && parts[at] < group.length) {
          parts[at] += 1;
          left -= 1;
          isMore = true;
        }
      });
    }
    return parts.map((part) => Math.max(1, part));
  }

  /** The four sides of a page, each with one group of cards for each of its kinds. */
  function sides(place, ties) {
    const groups = new Map(data.kinds.map((kind) => [kind, []]));
    for (const found of neighbors(place)) {
      // The owner stands with the people.
      const kind = found.item === core ? "person" : items[found.item].kind;
      groups.set(kind, [...(groups.get(kind) || []), found]);
    }
    return Object.entries(MOST).map(([side, most]) => {
      const here = [...groups].filter(([kind, found]) => found.length > 0 && kindOf(kind || "item")[2] === side);
      const all = here.map(([kind, found]) => {
        const mark = sign(kind);
        const cards = found.slice(0, most).map((one) => {
          const element = card(one);
          ties.push({ card: element, sign: mark, side, item: one.item, reasons: one.reasons });
          return element;
        });
        const more = make("a", { className: "more", href: listOf({ near: items[place].path, kind }) }, "more");
        const row = make("div", { className: "cards" }, ...cards);
        return { found, cards, more, row, element: make("section", {}, make("h2", {}, mark, kindOf(kind || "item")[1]), row) };
      });
      const others = make("a", { className: "more", href: listOf({ near: items[place].path }) }, "more kinds");
      const element = make("aside", { className: side, ariaLabel: "Linked with this page" }, ...all.map((group) => group.element));
      return { element, most, all, others };
    });
  }

  /** Shows as many cards at each side as it has room for. The rows come first, because the columns get
   * the height that the rows leave. */
  function fill(sides) {
    for (const { element, most, all, others } of sides) {
      const parts = share(all.map((group) => group.found), most);
      const put = () => {
        all.forEach(({ found, cards, more, row }, at) => {
          row.replaceChildren(...cards.slice(0, parts[at]), ...(found.length > parts[at] ? [more] : []));
        });
        const isCut = parts.includes(0);
        element.replaceChildren(...all.filter((_, at) => parts[at] > 0).map((group) => group.element), ...(isCut ? [others] : []));
      };
      put();
      // A narrow window scrolls, so there everything has room.
      const isFull = () => element.scrollHeight > element.clientHeight + 1 || element.scrollWidth > element.clientWidth + 1;
      while (isWide.matches && isFull()) {
        const largest = Math.max(...parts);
        const shown = parts.filter((part) => part > 0).length;
        if (largest <= 1 && shown <= 1) break;
        // The group with the most cards gives one up, and then the last kind goes.
        parts[parts.lastIndexOf(largest)] -= 1;
        put();
      }
    }
  }

  /** Shows the page of the item at `place`, scrolled down by `down`. */
  function showItem(place, down) {
    const item = items[place];
    const body = document.importNode(bodies[place].content, true);
    for (const link of body.querySelectorAll('a[href^="http"]')) {
      link.target = "_blank";
      link.rel = "noopener noreferrer";
    }
    body.querySelectorAll("button").forEach(copies);
    for (const time of body.querySelectorAll(".lines time")) time.textContent = day(time.textContent);
    const successor = items[at.get(item.successor)];
    const pointsHere = (reason) => !reason.isHere && !reason.isByKind;
    const inward = neighbors(place).filter((found) => found.reasons.some(pointsHere));
    const title = make("h1", { tabIndex: -1, dir: "auto" }, titleOf(item));
    const mark = sign(item.kind);
    const close = make("button", { type: "button", className: "close", title: "Close this page (Esc)" }, "Close");
    close.addEventListener("click", leave);
    const article = make(
      "article",
      {},
      make(
        "p",
        { className: "facts" },
        mark,
        ...[
          item.kind ? kindOf(item.kind)[0] : "",
          item.created ? "since " + day(item.created) : "",
          item.changed > item.created && day(item.changed) !== day(item.created) ? "changed " + day(item.changed) : "",
        ].filter(Boolean).map((text) => make("span", {}, text)),
      ),
      close,
      title,
      item.names.length > 0 ? make("p", { className: "names", dir: "auto" }, "also " + item.names.join(", ")) : "",
      item.outside ? make("p", { className: "notice" }, "This came from outside, and you have not confirmed it.") : "",
      STATUS[item.status] && !item.outside
        ? make(
            "p",
            { className: "notice" },
            STATUS[item.status][0].toUpperCase() + STATUS[item.status].slice(1),
            successor ? " by " : "",
            successor ? make("a", { href: pageOf(successor) }, titleOf(successor)) : "",
            ". ",
            item.yes ? copier("Copy a yes for Claude", item.yes) : "",
          )
        : "",
      item.unsettled
        ? make("p", { className: "notice" }, "Two versions, not settled yet. Ask Claude to settle this page with you.")
        : "",
      item.description ? make("p", { className: "summary", dir: "auto" }, item.description) : "",
      body,
      inward.length > 0
        ? make(
            "section",
            {},
            make("h2", {}, "What points here"),
            make("ul", { className: "inward" },
              ...inward.map((found) =>
                make("li", {}, make("a", { href: pageOf(items[found.item]), dir: "auto" }, titleOf(items[found.item]))),
              )),
          )
        : "",
      make(
        "footer",
        {},
        item.path,
        item.confirmed ? " · confirmed " + day(item.confirmed) : "",
        // Kuma writes no source under a line of the owner.
        body.querySelector(".lines li:not(:has(small))") ? ` · lines without a source are from ${core < 0 ? "the owner" : titleOf(items[core])}` : "",
      ),
    );
    const ties = [];
    const all = sides(place, ties);
    const [top, below, left, right] = all.map((side) => side.element);
    const around = make("div", { className: "around" }, top, left, article, right, below);
    // A click beside the page closes it. A text that somebody selects with the mouse can end there.
    const isBeside = (event) => !event.target.closest("article, aside section, a");
    let isFromBeside = false;
    around.addEventListener("pointerdown", (event) => (isFromBeside = isBeside(event)));
    around.addEventListener("click", (event) => {
      if (isFromBeside && isBeside(event)) leave();
    });
    // Where the page and its cards come from: their boxes on the page before, or their stars.
    const before = new Map([...main.querySelectorAll("[data-path]")].map((one) => [one.dataset.path, one.getBoundingClientRect()]));
    const starts = [{ element: article, item: place }, ...ties.map((tie) => ({ element: tie.card, item: tie.item }))].map(
      ({ element, item: from }) => {
        element.dataset.path = items[from].path;
        return { element, from: before.get(items[from].path) || starBox(from) };
      },
    );
    main.replaceChildren(around);
    article.style.setProperty("--sign", getComputedStyle(mark).backgroundColor);
    const held = [...article.querySelectorAll('a[href^="#/page/"]')].filter((link) => !link.closest(".inward"));
    for (const tie of ties) {
      tie.title = title;
      tie.spot = held.find((link) => link.getAttribute("href") === pageOf(items[tie.item]));
      tie.isOut = tie.reasons.some((reason) => reason.isHere && !reason.isByKind);
      tie.isIn = tie.reasons.some(pointsHere);
      tie.color = getComputedStyle(tie.sign).backgroundColor;
      tie.card.style.setProperty("--sign", tie.color);
    }
    fill(all);
    article.scrollTop = down;
    // The cards are counted again when the window changes its size. A narrow one scrolls.
    const sizeOf = () => (isWide.matches ? around.clientWidth + "x" + around.clientHeight : "narrow");
    let size = sizeOf();
    new ResizeObserver(() => {
      if (size === sizeOf()) return;
      size = sizeOf();
      fill(all);
    }).observe(around);
    grow(around, starts, drawTies(around, article, ties));
    document.title = titleOf(item) + " · Kuma";
    title.focus({ preventScroll: true });
  }

  return showItem;
}
