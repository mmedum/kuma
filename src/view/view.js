"use strict";
// Shows the list of the store, finds words in it, and leads to the page of an item and to the stars.
// `kuma view` calculates everything and writes it into the page; the scripts only find, filter and
// draw. The part after "#" of the address says what shows, so that the Back button works.
// It never turns a text into HTML: the rule at the top of the page forbids it.
(() => {
  const data = JSON.parse(document.getElementById("data").textContent);
  const { items, asks, links } = data;
  const bodies = document.getElementById("bodies").children;
  const main = document.getElementById("main");
  const words = document.getElementById("words");
  const said = document.getElementById("said");
  const core = items.findIndex((item) => item.kind === "core");
  const at = new Map(items.map((item, place) => [item.path, place]));

  // How many rows show at first.
  const ROWS = 200;
  // The most characters of a text beside a found word.
  const AROUND = 160;

  const STATUS = {
    draft: "waits for your yes",
    "set-aside": "waits, and nobody answered",
    deprecated: "replaced",
    rejected: "you said no",
  };
  // What the page calls the kinds that Kuma brings, for one item and for more, in the order of the
  // list, and where the cards of a kind stand around a page. A kind of the owner keeps its name and
  // stands below.
  const KINDS = {
    core: ["The owner", "People", "left"],
    person: ["Person", "People", "left"],
    project: ["Project", "Projects", "top"],
    concept: ["Topic", "Topics", "top"],
    decision: ["Decision", "Decisions", "right"],
    fact: ["Fact", "Facts", "below"],
    source: ["Source", "Sources", "below"],
    history: ["Earlier lines", "Earlier lines", "below"],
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

  /** The time in the time zone of the reader. A date without a time is that day everywhere. */
  const dateOf = (time = "") => new Date(time.includes("T") ? time : time + "T00:00:00");
  function day(time) {
    const date = dateOf(time);
    if (Number.isNaN(date.getTime())) return time;
    return date.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
  }

  /** Whether an item changed on a later day than the one that made it, as the reader sees both. */
  const isChanged = (item) => dateOf(item.changed).setHours(0, 0, 0, 0) > dateOf(item.created);
  const changed = (item) => item.changed || item.created;
  const titleOf = (item) => item.title || item.path;
  const pageOf = (item) => "#/page/" + item.path.split("/").map(encodeURIComponent).join("/");
  const listOf = (filters) => "#/list?" + new URLSearchParams(filters);
  /** Whether the list leaves an item out until its own filter asks for it. */
  const isApart = (item) => item.outside || item.status === "rejected";

  function kindOf(kind) {
    const name = kind[0].toUpperCase() + kind.slice(1);
    return KINDS[kind] || [name, name, "below"];
  }

  /** The number of the sign of a kind, which the style and the stars give a shape and a color. */
  function signOf(kind) {
    const place = data.kinds.indexOf(kind);
    return place < 0 ? 9 : place % 9;
  }

  const sign = (kind) => make("i", { className: "sign s" + signOf(kind), ariaHidden: "true" });

  // What a line says that is no fact yet, or is over.
  const MARK = {
    proposed: "waits for your yes",
    "set-aside": "waits, and nobody answered",
    claimed: "only its source says so",
    done: "done",
    dropped: "dropped",
  };
  const OVER = [STATUS.deprecated, STATUS.rejected, MARK.done, MARK.dropped];
  /** What a card says about its item and about the line that links it: each thing once. Of an item from
   * outside only the title shows. */
  function marksOf(item, reason) {
    const words = item.outside ? [] : [STATUS[item.status], MARK[reason.mark]].filter(Boolean);
    return [...new Set(words)].map((text) => make("mark", { className: OVER.includes(text) ? "over" : "" }, text));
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

  /** The line of the page that holds a wanted word, cut around the word, and the mark of the line. */
  function lineWith(place, wanted) {
    for (const block of bodies[place].content.querySelectorAll(".text, p, li:not(:has(.text)), td, th, h3, pre")) {
      const text = ownText(block);
      const found = wanted.map((word) => plain(text).indexOf(word)).find((start) => start >= 0);
      if (found === undefined) continue;
      const mark = block.closest("li")?.querySelector("mark.label")?.textContent || "";
      if (text.length <= AROUND) return [text, mark];
      const start = Math.max(0, placeOf(found, text) - AROUND / 2);
      // A character can take two units, and the cuts leave no half of one.
      const around = text.slice(start, start + AROUND).replace(/^\p{Cs}|\p{Cs}$/gu, "");
      return [(start > 0 ? "…" : "") + around.trim() + "…", mark];
    }
    return [];
  }

  function tab(label, isOn, filters) {
    const link = make("a", { href: listOf(filters) }, label);
    if (isOn) link.setAttribute("aria-current", "true");
    return link;
  }

  function choice(label, value, options, choose) {
    const select = make("select", { ariaLabel: label }, ...options.map(([name, text]) => make("option", { value: name }, text)));
    select.value = value;
    select.addEventListener("change", () => choose(select.value));
    return select;
  }

  /** One row of the list. An item from outside shows only its title until the owner confirms it.
   * `mark` says that the text is no fact yet. */
  function row(item, text, mark, extra) {
    const about = item.outside ? "" : text;
    return make(
      "li",
      {},
      make(
        "a",
        { href: pageOf(item) },
        sign(item.kind),
        make("strong", { dir: "auto" }, titleOf(item)),
        make("span", { className: "hidden" }, item.kind ? kindOf(item.kind)[0] : ""),
        make("time", {}, day(extra || changed(item))),
        about ? make("span", { className: "about", dir: "auto" }, about, mark ? " " : "", mark ? make("mark", {}, mark) : "") : "",
        STATUS[item.status] || item.outside
          ? make("span", { className: "about" }, make("mark", {}, item.outside ? "from outside, not confirmed" : STATUS[item.status]))
          : "",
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
      if (beside && !beside.has(place)) return false;
      if (filters.get("cluster") && String(item.place?.cluster) !== filters.get("cluster")) return false;
      if (filters.get("new") && !item.fresh) return false;
      if (filters.get("from") && item.created < filters.get("from")) return false;
      if (filters.get("to") && item.created > filters.get("to")) return false;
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
  function askRows(what) {
    return asks.filter((ask) => ask.what === what).map((ask) => () => {
      const item = items[ask.item];
      return row(item, ask.text || item.description, "", ask.date);
    });
  }

  // How many rows each address showed, so that Back finds its place again.
  const counts = new Map();

  function showList(filters) {
    const query = filters.get("q") || "";
    const wanted = plain(query).split(/\s+/).filter(Boolean);
    const [show, kind, isNew] = [filters.get("show") || "", filters.get("kind") || "", filters.has("new")];
    // A tab shows one part of what the search and the other filters leave.
    const base = new URLSearchParams(filters);
    for (const name of ["show", "kind", "new"]) base.delete(name);
    const all = chosen(base, wanted);
    // The owner stands with the people beside a page, and so in the list of what is linked with it.
    const kindAt = (place) => (place === core && filters.has("near") ? "person" : items[place].kind);
    const found = show ? [] : all.filter((place) => (!kind || kindAt(place) === kind) && (!isNew || items[place].fresh));
    const rows = show
      ? askRows(show)
      : found.map((place) => () => {
          const item = items[place];
          const isInText = wanted.length > 0 && fit(place, wanted) === 0;
          const [text, mark] = isInText ? lineWith(place, wanted) : [];
          return text ? row(item, text, mark) : row(item, item.description);
        });
    const count = (what) => asks.filter((ask) => ask.what === what).length;
    const fresh = all.filter((place) => items[place].fresh).length;
    const numbers = new Map(items.map((item) => [item.kind, 0]));
    for (const place of all) numbers.set(kindAt(place), (numbers.get(kindAt(place)) || 0) + 1);
    numbers.delete("core");
    numbers.delete("");
    const order = Object.keys(KINDS);
    const rank = (one) => (order.indexOf(one) + 1 || order.length + 1);
    const kinds = [...numbers.keys()].sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
    const change = (name) => (value) => {
      const next = new URLSearchParams(filters);
      if (value) next.set(name, value);
      else next.delete(name);
      location.hash = listOf(next);
    };
    const statuses = [...new Set(items.map((item) => item.status))].filter(Boolean).sort();
    const outside = items.some((item) => item.outside) ? [["outside", "from outside, not confirmed"]] : [];
    const top = make(
      "nav",
      { className: "filters", ariaLabel: "What the list shows" },
      tab(`Everything ${all.length}`, !show && !kind && !isNew, base),
      ...kinds.map((one) => tab(`${kindOf(one)[1]} ${numbers.get(one)}`, one === kind, [...base, ["kind", one]])),
      fresh > 0 || isNew ? tab(`New ${fresh}`, isNew, [...base, ["new", 1]]) : "",
      tab(`Waits for your yes ${count("proposal")}`, show === "proposal", { show: "proposal" }),
      tab(`To check again ${count("check")}`, show === "check", { show: "check" }),
      show || data.clusters.length === 0
        ? ""
        : choice("Cluster", filters.get("cluster") || "", [
            ["", "All clusters"], ...data.clusters.map((cluster, place) => [String(place), cluster.name]),
          ], change("cluster")),
      show
        ? ""
        : choice("Status", filters.get("status") || "", [
            ["", "All but rejected"], ...statuses.map((status) => [status, STATUS[status] || status]), ...outside,
          ], change("status")),
      show ? "" : choice("Order", filters.get("order") || "", [["", "Newest change"], ["title", "By title"]], change("order")),
    );
    const near = at.get(filters.get("near"));
    const period = [filters.get("from"), filters.get("to")].filter(Boolean);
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
    const where = near === undefined ? number : `${number} beside ${titleOf(items[near])}`;
    const heading = period.length > 0 ? `${where} saved from ${period.map(day).join(" to ")}` : where;
    const isPart = near !== undefined || period.length > 0;
    const parts = [
      // The tabs already count what they hold.
      !isPart && wanted.length === 0 ? "" : make("p", { className: "count" }, wanted.length > 0 ? `${heading} with “${query}”` : heading, isPart ? " · " : "", isPart ? make("a", { href: "#/list" }, "show everything") : ""),
    ];
    if (items.every((item) => item.kind === "core")) {
      parts.push(make("p", { className: "notice" }, "Nothing is saved yet. Tell Claude something worth keeping."));
    } else if (rows.length === 0 && wanted.length > 0) {
      parts.push(
        make("p", { className: "notice" }, "No page holds these words. The search does not read the raw files of sources. Claude can look there, and for other words. ",
          copier("Copy a question for Claude", `What does Kuma know about “${query}”?`)),
      );
    } else if (rows.length === 0) parts.push(make("p", { className: "count" }, "Nothing here."));
    if (data.unreadable.length > 0) {
      parts.push(make("p", { className: "notice" }, "Not shown, because Kuma cannot read it: " + data.unreadable.join(", ")));
    }
    main.replaceChildren(top, make("div", { className: "found" }, ...parts, list, more));
    document.title = "Kuma";
    const isAll = !show && found.length === items.filter((item) => !isApart(item)).length;
    home.besideList(isAll ? null : show ? asks.filter((ask) => ask.what === show).map((ask) => ask.item) : found);
  }

  /** Puts a text on the clipboard and says whether that worked. Not every browser gives a local file the
   * newer way. */
  async function copy(text, next) {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      const field = make("textarea", { value: text, className: "hidden" });
      document.body.append(field);
      field.select();
      const isDone = document.execCommand("copy");
      field.remove();
      if (!isDone) {
        window.prompt("Copy this:", text);
        return false;
      }
    }
    said.textContent = "Copied. " + next;
    return true;
  }

  /** Makes a button copy its value. */
  function copies(element) {
    element.addEventListener("click", async () => {
      // The path of a file is for the browser or any other program.
      const isPath = element.classList.contains("path");
      const isCopied = await copy(element.value, isPath ? "" : "Paste it into the conversation with Claude.");
      if (isCopied) element.textContent = isPath ? "Copied" : "Copied, paste it to Claude";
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
    // The page of a person or a project near the owner holds no link to the owner. A person has a word
    // that says why, and a project is near by its kind alone, so nothing on its page points.
    const why = (item) => ({ text: item.word || "", isByKind: !item.word });
    if (core >= 0 && items[place].near) add(core, why(items[place]), true);
    if (place === core) items.forEach((item, other) => item.near && add(other, why(item), false));
    for (const link of links) if (link.from === place) add(link.to, link, true);
    for (const link of links) if (link.to === place) add(link.from, link, false);
    return [...found.values()];
  }

  /** The reason that a card shows. What is settled gives way to what still holds. */
  function bestOf(found) {
    const said = found.reasons.filter((one) => one.text);
    return said.find((one) => !OVER.includes(MARK[one.mark])) || said[0] || found.reasons[0];
  }

  /** Why an item stands beside another one, in the words of the store when it has some. */
  function reasonOf(found) {
    const reason = bestOf(found);
    // Of an item from outside only the title shows until the owner confirms it.
    if (items[found.item].outside) return "";
    return reason.text || PLACE[reason.place] || items[found.item].description;
  }

  /** Goes back to where the page was opened. */
  function leave() {
    if (history.length > 1) history.back();
    else location.hash = "#/";
  }

  const home = homeScreen({
    data, main, make, sign, signOf, titleOf, pageOf, listOf, chosen, changed, day, neighbors, bestOf, reasonOf, marksOf,
  });
  const showItem = itemScreen({
    data, main, bodies, at, core, make, sign, titleOf, pageOf, listOf, day, isChanged, neighbors, bestOf, reasonOf, marksOf, kindOf, STATUS,
    copies, copier, starBox: home.starBox, leave,
  });

  // Where each address was scrolled to, and what had the focus there.
  const places = new Map();
  const focused = new Map();
  let shown = location.hash;

  /** The path of the item whose page the address names, if it names one. */
  function pagePath() {
    const page = "#/page/";
    if (!location.hash.startsWith(page)) return null;
    const path = location.hash.slice(page.length);
    try {
      return decodeURIComponent(path);
    } catch {
      // A path that is not coded stands for itself.
      return path;
    }
  }

  /** Shows the home, also when the address names it already and only the camera is elsewhere. */
  function goHome() {
    if (["", "#/"].includes(location.hash)) show(false);
    else location.hash = "#/";
  }

  function show(isTyping) {
    const path = pagePath();
    const screen = path === null ? /^#\/(list|history)/.exec(location.hash)?.[1] || "home" : "page";
    const filters = new URLSearchParams(location.hash.split("?")[1] || "");
    // While the owner types, the box is ahead of the address.
    if (!isTyping && screen !== "page") words.value = filters.get("q") || "";
    // In a wide window a page and the list scroll on their own, and Back finds the place where it was.
    const scroller = () => [...main.querySelectorAll("article, .found")].find((one) => one.scrollHeight > one.clientHeight);
    const open = scroller();
    if (open) places.set(shown, open.scrollTop);
    const keyOf = (one) => one.getAttribute("href") || one.ariaLabel;
    const held = main.contains(document.activeElement) && keyOf(document.activeElement);
    if (held) focused.set(shown, held);
    // Only an entry of the browser's history that showed before has a state: Back leads to it.
    const isBack = history.state !== null;
    if (!isBack) history.replaceState({ isShown: true }, "");
    // The style places each screen, and the stars need its size.
    document.body.dataset.screen = screen;
    const down = isBack ? places.get(location.hash) || 0 : 0;
    const place = at.get(path);
    if (place !== undefined) {
      showItem(place, down);
      home.behindPage(place);
    } else if (screen === "page") main.replaceChildren(make("p", { className: "notice" }, "The store holds no such page."));
    else if (screen === "list" || !(screen === "home" ? home.showHome(filters) : home.showHistory(filters))) {
      // Without stars, the list is the home.
      document.body.dataset.screen = "list";
      showList(screen === "list" ? filters : new URLSearchParams());
    }
    for (const link of document.querySelectorAll("#menu a")) {
      const isHere = link.hash === "#/" + (screen === "home" ? "" : screen);
      if (isHere) link.setAttribute("aria-current", "page");
      else link.removeAttribute("aria-current");
    }
    const now = scroller();
    if (now) now.scrollTop = down;
    scrollTo(0, now ? 0 : down);
    // The list is made anew, and somebody who uses the keyboard goes on from the same place.
    const key = held || (isBack ? focused.get(location.hash) : undefined);
    if (document.body.dataset.screen === "list" && !isTyping && key) {
      [...main.querySelectorAll("a, select")].find((one) => keyOf(one) === key)?.focus({ preventScroll: true });
    }
    shown = location.hash;
  }

  addEventListener("scroll", () => places.set(shown, scrollY), { passive: true });
  addEventListener("click", (event) => {
    const link = event.target.closest?.('a[href^="#"]');
    // The address stays the same, so the browser says nothing.
    if (link && link.hash === location.hash) show(false);
  });
  addEventListener("hashchange", () => show(false));
  let timer = 0;
  words.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      // The search keeps the filters of the list. The rows of what waits have no search.
      const isList = location.hash.startsWith("#/list");
      // Escape empties the box, which is no wish to leave the page or the home.
      if (!isList && !words.value.trim()) return;
      const filters = new URLSearchParams(isList ? location.hash.split("?")[1] || "" : "");
      const isSearch = filters.has("q");
      filters.delete("show");
      if (words.value.trim()) filters.set("q", words.value.trim());
      else filters.delete("q");
      // One search is one step back, not one for each letter.
      if (isSearch) history.replaceState(history.state, "", listOf(filters));
      else history.pushState(null, "", listOf(filters));
      show(true);
    }, 120);
  });
  addEventListener("keydown", (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      words.focus();
      words.select();
    } else if (event.key === "Escape" && event.target !== words) {
      if (pagePath() !== null) leave();
      else goHome();
    }
  });
  document.getElementById("wander").addEventListener("click", () => home.wander(at.get(pagePath())));
  // A row or a card lights its star.
  main.addEventListener("pointerover", (event) => {
    const link = document.body.dataset.screen === "list" && event.target.closest('a[href^="#/page/"]');
    home.point(link ? at.get(decodeURIComponent(link.hash.slice("#/page/".length))) ?? null : null);
  });
  // A window that gets wide or narrow gains or loses the stars.
  home.isWide.addEventListener("change", () => show(false));
  if (data.problem) {
    const problem = document.getElementById("problem");
    problem.querySelector("p").textContent = data.problem;
    problem.querySelector("button").addEventListener("click", () => (problem.hidden = true));
    problem.hidden = false;
  }
  show(false);
})();
