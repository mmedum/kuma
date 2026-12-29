"use strict";
// Shows the list of the store and the page of one item. `kuma view` calculates everything and writes
// it into the page; this script only finds, filters and draws. The part after "#" of the address
// says what shows, so that the Back button works.
// It never turns a text into HTML: the rule at the top of the page forbids it.
(() => {
  const data = JSON.parse(document.getElementById("data").textContent);
  const { items, asks, links } = data;
  const bodies = document.getElementById("bodies").children;
  const main = document.getElementById("main");
  const words = document.getElementById("words");
  const said = document.getElementById("said");
  const at = new Map(items.map((item, place) => [item.path, place]));

  // How many rows and cards show at first.
  const ROWS = 200;
  const CARDS = 4;
  // The most characters of a text beside a found word.
  const AROUND = 160;

  const STATUS = {
    draft: "waits for your yes",
    "set-aside": "waits, and nobody answered",
    deprecated: "replaced",
    rejected: "you said no",
  };
  const MARK = {
    proposed: "waits for your yes",
    "set-aside": "waits, and nobody answered",
    claimed: "only its source says so",
  };
  const PLACE = { page: "Earlier lines of this page", superseded_by: "Replaced by", source: "Source" };

  /** An element with its properties and what it holds. A text goes in as text. */
  function make(tag, properties, ...content) {
    const element = Object.assign(document.createElement(tag), properties);
    element.append(...content.filter((part) => part !== null && part !== ""));
    return element;
  }

  // The letters that Unicode does not take apart into a letter and an accent.
  const LETTERS = { ø: "o", ł: "l", đ: "d", ħ: "h", ŧ: "t", ı: "i", æ: "ae", œ: "oe", ß: "ss" };

  /** The text as the search compares it: without case and accents. */
  function plain(text) {
    const small = text.normalize("NFD").replace(/[\u{300}-\u{36f}]/gu, "").toLowerCase();
    return small.replace(/[øłđħŧıæœß]/g, (letter) => LETTERS[letter]);
  }

  function day(time) {
    const date = new Date(time.slice(0, 10) + "T00:00:00");
    if (Number.isNaN(date.getTime())) return time;
    return date.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
  }

  const changed = (item) => item.changed || item.created;
  const titleOf = (item) => item.title || item.path;
  const pageOf = (item) => "#/page/" + item.path.split("/").map(encodeURIComponent).join("/");
  const listOf = (filters) => "#/?" + new URLSearchParams(filters);
  /** Whether the list leaves an item out until its own filter asks for it. */
  const isApart = (item) => item.outside || item.status === "rejected";

  function sign(kind) {
    const place = data.kinds.indexOf(kind);
    return make("i", { className: "sign s" + (place < 0 ? 9 : place % 9), ariaHidden: "true" });
  }

  /** The words of a page, without its headings and the labels that Kuma adds. */
  function ownText(body) {
    const copy = body.cloneNode(true);
    for (const label of copy.querySelectorAll("h2, .label")) label.remove();
    return copy.textContent;
  }

  // What the search reads, made at the first search.
  let texts = null;

  function readTexts() {
    texts ??= items.map((item, place) => ({
      names: plain([item.title, ...item.names].join("\n")),
      about: plain([item.description, ...item.tags].join("\n")),
      body: plain(ownText(bodies[place].content)),
    }));
    return texts;
  }

  /** How well an item fits: 0 when a word is only in its text, 2 when a name holds all of them, and
   * -1 when a word is missing. */
  function fit(place, wanted) {
    const text = readTexts()[place];
    if (wanted.every((word) => text.names.includes(word))) return 2;
    if (wanted.every((word) => text.names.includes(word) || text.about.includes(word))) return 1;
    const all = [text.names, text.about, text.body];
    return wanted.every((word) => all.some((part) => part.includes(word))) ? 0 : -1;
  }

  /** Where in `text` the character at `found` of its plain form stands. */
  function placeOf(found, text) {
    let [place, passed] = [0, 0];
    for (const letter of text) {
      if (passed >= found) break;
      place += letter.length;
      passed += plain(letter).length;
    }
    return place;
  }

  /** The line of the page that holds a wanted word, cut around the word. */
  function lineWith(place, wanted) {
    for (const block of bodies[place].content.querySelectorAll(".text, p, li:not(:has(.text)), td, th, h3, pre")) {
      const text = block.textContent;
      const found = wanted.map((word) => plain(text).indexOf(word)).find((start) => start >= 0);
      if (found === undefined) continue;
      if (text.length <= AROUND) return text;
      const start = Math.max(0, placeOf(found, text) - AROUND / 2);
      return (start > 0 ? "…" : "") + text.slice(start, start + AROUND).trim() + "…";
    }
    return "";
  }

  function button(label, isOn, filters) {
    const link = make("a", { href: listOf(filters) }, label);
    if (isOn) link.setAttribute("aria-current", "true");
    return link;
  }

  function choice(label, value, options, choose) {
    const select = make("select", {}, ...options.map(([name, text]) => make("option", { value: name }, text)));
    select.value = value;
    select.addEventListener("change", () => choose(select.value));
    return make("label", {}, label + " ", select);
  }

  /** One row of the list. An item from outside shows only its title until the owner confirms it. */
  function row(item, text, extra) {
    const about = item.outside ? "" : text;
    return make(
      "li",
      {},
      make(
        "a",
        { href: pageOf(item) },
        sign(item.kind),
        make("strong", { dir: "auto" }, titleOf(item)),
        make("span", { className: "kind" }, item.kind),
        STATUS[item.status] ? make("mark", {}, STATUS[item.status]) : "",
        item.outside ? make("mark", {}, "from outside, not confirmed") : "",
        make("time", {}, day(extra || changed(item))),
        about ? make("span", { className: "about", dir: "auto" }, about) : "",
      ),
    );
  }

  /** The places of the items that fit the filters, in their order, and whether each can show. */
  function chosen(filters, wanted) {
    const near = at.get(filters.get("near"));
    const beside = near === undefined ? null : new Set(neighbors(near).map((found) => found.item));
    const status = filters.get("status") || "";
    let places = items.map((_, place) => place).filter((place) => {
      const item = items[place];
      if (filters.get("kind") && item.kind !== filters.get("kind")) return false;
      if (beside && !beside.has(place)) return false;
      if (status === "outside") return item.outside;
      if (status) return item.status === status && !item.outside;
      return beside !== null || !isApart(item);
    });
    const fits = new Map();
    if (wanted.length > 0) {
      places = places.filter((place) => {
        fits.set(place, fit(place, wanted));
        return fits.get(place) >= 0;
      });
    }
    const byTitle = (a, b) => titleOf(items[a]).localeCompare(titleOf(items[b]));
    const byChange = (a, b) => changed(items[b]).localeCompare(changed(items[a])) || byTitle(a, b);
    const order = filters.get("order") === "title" ? byTitle : byChange;
    return places.sort((a, b) => (fits.get(b) ?? 0) - (fits.get(a) ?? 0) || order(a, b));
  }

  /** The rows of what waits: one for each note, so that the number is the one of `kuma start`. */
  function askRows(what, kind) {
    const found = asks.filter((ask) => ask.what === what && (!kind || items[ask.item].kind === kind));
    return found.map((ask) => () => {
      const item = items[ask.item];
      return row(item, ask.text || item.description, ask.date);
    });
  }

  // How many rows each address showed, so that Back finds its place again.
  const counts = new Map();

  function showList(filters) {
    const query = filters.get("q") || "";
    const wanted = plain(query).split(/\s+/).filter(Boolean);
    const show = filters.get("show") || "";
    const change = (name, value) => {
      const next = new URLSearchParams(filters);
      if (value) next.set(name, value);
      else next.delete(name);
      location.hash = listOf(next);
    };
    const count = (what) => asks.filter((ask) => ask.what === what).length;
    const near = at.get(filters.get("near"));
    const rows = show
      ? askRows(show, filters.get("kind"))
      : chosen(filters, wanted).map((place) => () => {
          const item = items[place];
          const isInText = wanted.length > 0 && fit(place, wanted) === 0;
          return row(item, (isInText && lineWith(place, wanted)) || item.description);
        });
    const kinds = [...new Set(items.map((item) => item.kind))].sort();
    const statuses = [...new Set(items.map((item) => item.status))].filter(Boolean).sort();
    const outside = items.some((item) => item.outside) ? [["outside", "from outside, not confirmed"]] : [];
    const isPlain = !show && near === undefined;
    const top = make(
      "nav",
      { className: "filters", ariaLabel: "What the list shows" },
      button(`Everything ${items.filter((item) => !isApart(item)).length}`, isPlain, {}),
      button(`Waits for your yes ${count("proposal")}`, show === "proposal", { show: "proposal" }),
      button(`To check again ${count("check")}`, show === "check", { show: "check" }),
      choice("Kind", filters.get("kind") || "", [["", "all"], ...kinds.map((kind) => [kind, kind])], (kind) =>
        change("kind", kind),
      ),
      show
        ? ""
        : choice(
            "Status",
            filters.get("status") || "",
            [["", "all but rejected"], ...statuses.map((status) => [status, status]), ...outside],
            (status) => change("status", status),
          ),
      show
        ? ""
        : choice("Order", filters.get("order") || "", [["", "last changed"], ["title", "title"]], (order) =>
            change("order", order),
          ),
    );
    const list = make("ul", { className: "rows" });
    const more = make("button", { type: "button" });
    const add = () => {
      const start = list.children.length;
      const end = Math.max(start + ROWS, counts.get(location.hash) || 0);
      list.append(...rows.slice(start, end).map((build) => build()));
      counts.set(location.hash, end);
      more.hidden = list.children.length >= rows.length;
      more.textContent = `Show more of the ${rows.length - list.children.length} others`;
    };
    more.addEventListener("click", add);
    add();
    const number = `${rows.length} ${show ? "" : "item"}${show || rows.length === 1 ? "" : "s"}`.trim();
    const heading = near === undefined ? number : `${number} beside ${titleOf(items[near])}`;
    const parts = [top, make("p", { className: "count" }, wanted.length > 0 ? `${heading} with “${query}”` : heading)];
    if (items.every((item) => item.kind === "core")) {
      parts.push(make("p", { className: "notice" }, "Nothing is saved yet. Tell Claude something worth keeping."));
    } else if (rows.length === 0 && wanted.length > 0) {
      parts.push(
        make("p", { className: "notice" }, "No page holds these words. The search does not read the raw files of sources. Claude can look there, and for other words. ",
          copier("Copy a question for Claude", `What does Kuma know about “${query}”?`)),
      );
    }
    if (data.unreadable.length > 0) {
      parts.push(make("p", { className: "notice" }, "Not shown, because Kuma cannot read it: " + data.unreadable.join(", ")));
    }
    main.replaceChildren(...parts, list, more);
    document.title = "Kuma";
  }

  /** Puts a text on the clipboard. Not every browser gives a local file the newer way. */
  async function copy(text) {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      const field = make("textarea", { value: text, className: "hidden" });
      document.body.append(field);
      field.select();
      const isDone = document.execCommand("copy");
      field.remove();
      if (!isDone) return window.prompt("Copy this for Claude:", text);
    }
    said.textContent = "Copied. Paste it into the conversation with Claude.";
  }

  /** Makes a button copy its value. */
  function copies(element) {
    element.addEventListener("click", async () => {
      await copy(element.value);
      element.textContent = "Copied, paste it to Claude";
    });
    return element;
  }

  const copier = (label, value) => copies(make("button", { type: "button", value }, label));

  /** Each item that a link joins with this one, with every reason, the ones of this page first. */
  function neighbors(place) {
    const found = new Map();
    const add = (item, link, isHere) => {
      if (!found.has(item)) found.set(item, { item, reasons: [] });
      found.get(item).reasons.push({ ...link, isHere });
    };
    for (const link of links) if (link.from === place) add(link.to, link, true);
    for (const link of links) if (link.to === place) add(link.from, link, false);
    return [...found.values()];
  }

  function card(found) {
    const item = items[found.item];
    const reason = found.reasons.find((one) => one.text) || found.reasons[0];
    const about = item.outside ? "" : reason.text || PLACE[reason.place] || item.description;
    return make(
      "a",
      { className: "card", href: pageOf(item) },
      make("strong", { dir: "auto" }, titleOf(item)),
      about ? make("span", { dir: "auto" }, about) : "",
      MARK[reason.mark] ? make("mark", {}, MARK[reason.mark]) : "",
      reason.text && !reason.isHere ? make("small", {}, "says that page") : "",
    );
  }

  /** The cards on both sides of a page, one group for each kind. */
  function sides(place) {
    const groups = new Map();
    for (const found of neighbors(place)) {
      const kind = items[found.item].kind;
      groups.set(kind, [...(groups.get(kind) || []), found]);
    }
    const both = [make("aside", { ariaLabel: "Connected" }), make("aside", { ariaLabel: "Also connected" })];
    const size = [0, 0];
    for (const [kind, found] of [...groups].sort((a, b) => b[1].length - a[1].length)) {
      const side = size[0] <= size[1] ? 0 : 1;
      size[side] += Math.min(found.length, CARDS) + 1;
      const rest = found.length - CARDS;
      const more = { near: items[place].path, kind };
      both[side].append(
        make("h2", {}, sign(kind), kind),
        ...found.slice(0, CARDS).map(card),
        rest > 0 ? make("a", { className: "more", href: listOf(more) }, `and ${rest} more`) : "",
      );
    }
    return both;
  }

  function showPage(path) {
    const place = at.get(path);
    if (place === undefined) {
      main.replaceChildren(make("p", { className: "notice" }, "The store holds no such page."));
      return;
    }
    const item = items[place];
    const body = document.importNode(bodies[place].content, true);
    for (const link of body.querySelectorAll('a[href^="http"]')) {
      link.target = "_blank";
      link.rel = "noopener noreferrer";
    }
    body.querySelectorAll("button").forEach(copies);
    const successor = items[at.get(item.successor)];
    const inward = neighbors(place).filter((found) => found.reasons.some((reason) => !reason.isHere));
    const title = make("h1", { tabIndex: -1, dir: "auto" }, titleOf(item));
    const article = make(
      "article",
      {},
      make("p", { className: "facts" }, sign(item.kind), item.kind, changed(item) ? " · changed " + day(changed(item)) : ""),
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
      make("footer", {}, item.path, item.confirmed ? " · confirmed " + day(item.confirmed) : ""),
    );
    const [left, right] = sides(place);
    main.replaceChildren(make("div", { className: "around" }, left, article, right));
    document.title = titleOf(item) + " · Kuma";
    title.focus({ preventScroll: true });
  }

  // Where each address was scrolled to, and whether a click leads to the next one.
  const places = new Map();
  let shown = location.hash;
  let isClick = false;

  function show(isTyping) {
    const page = "#/page/";
    if (location.hash.startsWith(page)) {
      let path = location.hash.slice(page.length);
      try {
        path = decodeURIComponent(path);
      } catch {
        // A path that is not coded stands for itself.
      }
      showPage(path);
    } else {
      const filters = new URLSearchParams(location.hash.split("?")[1] || "");
      // While the owner types, the box is ahead of the address.
      if (!isTyping) words.value = filters.get("q") || "";
      showList(filters);
    }
    scrollTo(0, isClick ? 0 : places.get(location.hash) || 0);
    isClick = false;
    shown = location.hash;
  }

  addEventListener("scroll", () => places.set(shown, scrollY), { passive: true });
  addEventListener("click", (event) => {
    isClick = event.target.closest?.('a[href^="#"]') !== null;
  });
  addEventListener("hashchange", () => show(false));
  let timer = 0;
  words.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      // The search keeps the filters of the list. The rows of what waits have no search.
      const isPage = location.hash.startsWith("#/page/");
      // Escape empties the box, which is no wish to leave a page.
      if (isPage && !words.value.trim()) return;
      const filters = new URLSearchParams(isPage ? "" : location.hash.split("?")[1] || "");
      const isSearch = filters.has("q");
      filters.delete("show");
      if (words.value.trim()) filters.set("q", words.value.trim());
      else filters.delete("q");
      // One search is one step back, not one for each letter.
      if (isSearch) history.replaceState(null, "", listOf(filters));
      else history.pushState(null, "", listOf(filters));
      show(true);
    }, 120);
  });
  addEventListener("keydown", (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      words.focus();
      words.select();
    } else if (event.key === "Escape" && event.target !== words && location.hash.startsWith("#/page/")) {
      if (history.length > 1) history.back();
      else location.hash = "#/";
    }
  });
  if (data.problem) {
    const problem = document.getElementById("problem");
    problem.textContent = data.problem;
    problem.hidden = false;
  }
  show(false);
})();
