// The marketplace: a list and a detail view, both drawn from index.json. Everything in the index was
// written by plugin authors, so it only ever reaches the page as text, never as markup.

const KINDS = {
  monitor: "Monitor type",
  notifier: "Notification channel",
  provider: "Provider feed",
  widget: "Dashboard widget",
  status_component: "Status page component",
  data_source: "Data source",
  auth_provider: "Sign-in method",
  action: "Automation step",
};

const main = document.getElementById("content");
const words = (slug) => slug.replaceAll("-", " ").replace(/^./, (c) => c.toUpperCase());
const web = (url) => (typeof url === "string" && /^https?:\/\//i.test(url) ? url : null);

/** el("p", { class: "x" }, "text", child): creates an element. Falsy children are skipped. */
function el(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (value === null || value === undefined || value === false) continue;
    if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
    else node.setAttribute(name, value);
  }
  node.append(...children.flat().filter(Boolean));
  return node;
}

function compareVersions(a, b) {
  const parse = (v) => {
    const [core, pre] = v.split("+")[0].split(/-(.*)/s);
    return [...core.split(".").map(Number), pre];
  };
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] - y[i];
  if (x[3] === y[3]) return 0;
  if (!x[3] || !y[3]) return x[3] ? -1 : 1;
  return x[3].localeCompare(y[3], "en", { numeric: true });
}

function formatDate(iso) {
  const date = new Date(`${iso}T00:00:00Z`);
  return Number.isNaN(date.getTime())
    ? iso
    : date.toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
}

function icon(plugin) {
  const src = plugin.icon?.startsWith("data:image/") ? plugin.icon : web(plugin.icon);
  return src
    ? el("img", { class: "icon", src, alt: "", loading: "lazy" })
    : el("span", { class: "icon none", "aria-hidden": "true" }, plugin.name.slice(0, 1).toUpperCase());
}

/** ">=0.1.0" reads better as "0.1.0 or later"; other requirements are shown as they are. */
const requirement = (range) => range.replace(/^>=\s*([\w.+-]+)$/, "$1 or later");
const newest = (plugin) => plugin.versions[0];
const provides = (plugin) => (newest(plugin).capabilities ?? []).map((c) => KINDS[c] ?? words(c.replaceAll("_", "-")));

async function load() {
  // Published next to the page; one level up when the repository itself is served.
  for (const url of ["index.json", "../index.json"]) {
    const response = await fetch(url).catch(() => null);
    if (!response?.ok) continue;
    const index = await response.json();
    if (index.format !== 1) throw new Error("This catalogue uses a newer format. Reload the page to update it.");
    const plugins = index.plugins.filter((p) => p.id && p.name && p.versions?.length);
    for (const p of plugins) p.versions.sort((a, b) => compareVersions(b.version, a.version));
    return plugins;
  }
  throw new Error("The catalogue could not be loaded. Check your connection and try again.");
}

function listView(plugins, query) {
  const categories = [...new Set(plugins.flatMap((p) => p.categories ?? []))].sort();
  const search = el("input", { type: "search", id: "q", autocomplete: "off", spellcheck: "false" });
  const category = el(
    "select",
    { id: "category" },
    el("option", { value: "" }, "All categories"),
    categories.map((c) => el("option", { value: c }, words(c))),
  );
  search.value = query.get("q") ?? "";
  category.value = categories.includes(query.get("category")) ? query.get("category") : "";
  const count = el("p", { class: "count small muted", role: "status" });
  const results = el("div");

  const update = () => {
    const terms = search.value.toLowerCase().split(/\s+/).filter(Boolean);
    const found = plugins.filter((p) => {
      const text = [p.name, p.description, p.author, ...(p.categories ?? []), ...provides(p)].join(" ").toLowerCase();
      return (!category.value || p.categories?.includes(category.value)) && terms.every((t) => text.includes(t));
    });
    count.textContent = found.length === 1 ? "1 plugin" : `${found.length} plugins`;
    results.replaceChildren(
      found.length
        ? el("ul", { class: "plugins" }, found.map(listItem))
        : el(
            "div",
            { class: "empty" },
            el("p", {}, "No plugin matches these filters."),
            el(
              "button",
              {
                type: "button",
                onclick: () => {
                  search.value = category.value = "";
                  update();
                  search.focus();
                },
              },
              "Clear filters",
            ),
          ),
    );
    // Keeps filters when the visitor returns from a plugin, without a history entry per key press.
    const next = new URLSearchParams();
    if (search.value) next.set("q", search.value);
    if (category.value) next.set("category", category.value);
    history.replaceState(null, "", `#/${next.size ? `?${next}` : ""}`);
  };
  search.addEventListener("input", update);
  category.addEventListener("change", update);
  update();

  document.title = "Plugins for Monitorly";
  return [
    el(
      "div",
      { class: "intro" },
      el("h1", {}, "Plugins"),
      el("p", { class: "muted" }, "Add monitor types, notification channels, provider feeds and more. You can install everything listed here from the Plugins page of your own Monitorly."),
    ),
    el(
      "div",
      { class: "filters", role: "search" },
      el("label", { for: "q" }, "Search", search),
      el("label", { for: "category" }, "Category", category),
    ),
    count,
    results,
  ];
}

function listItem(p) {
  return el(
    "li",
    {},
    el(
      "a",
      { href: `#/${encodeURIComponent(p.id)}` },
      icon(p),
      el("div", {}, el("strong", {}, p.name), el("p", { class: "small muted" }, p.description)),
      el("div", { class: "side" }, el("div", {}, provides(p).join(", ")), el("div", {}, `By ${p.author}`)),
    ),
  );
}

function detailView(p) {
  const latest = newest(p);
  const homepage = web(p.homepage);
  const download = web(latest.url);
  const shots = (p.screenshots ?? []).map(web).filter(Boolean);
  const permissions = latest.permissions ?? [];
  const fact = (name, value) => value && el("div", {}, el("dt", {}, name), el("dd", {}, value));

  document.title = `${p.name}, a plugin for Monitorly`;
  return [
    el("a", { class: "back", href: "#/" }, "All plugins"),
    el(
      "div",
      { class: "title" },
      icon(p),
      el("div", {}, el("h1", {}, p.name), el("p", { class: "muted" }, `By ${p.author}`)),
    ),
    el(
      "div",
      { class: "columns" },
      el(
        "div",
        {},
        el("p", { class: "lead" }, p.description),
        shots.length > 0 &&
          el("div", { class: "shots" }, shots.map((src, i) => el("img", { src, alt: `Screenshot ${i + 1} of ${p.name}`, loading: "lazy" }))),
        el(
          "section",
          {},
          el("h2", {}, "What it may access"),
          permissions.length
            ? el(
                "ul",
                { class: "rows" },
                permissions.map((q) =>
                  el(
                    "li",
                    {},
                    el("strong", {}, q.title),
                    q.sensitive && el("span", { class: "flag" }, "Sensitive"),
                    el("p", { class: "small muted" }, q.detail),
                  ),
                ),
              )
            : el("p", { class: "muted" }, "Nothing. It cannot use the network, store data or read secrets."),
        ),
        el(
          "section",
          {},
          el("h2", {}, "Versions"),
          el(
            "ul",
            { class: "rows" },
            p.versions.map((v) =>
              el(
                "li",
                {},
                el(
                  "div",
                  { class: "version" },
                  el("strong", {}, v.version),
                  el("span", { class: "small muted" }, `${formatDate(v.published_at)}. Needs Monitorly ${requirement(v.min_monitorly)}`),
                ),
                v.changelog && el("p", { class: "small changelog" }, v.changelog),
                el("code", { class: "sum" }, `sha256 ${v.sha256}`),
              ),
            ),
          ),
        ),
      ),
      el(
        "aside",
        { class: "install", "aria-label": "Installation and details" },
        el("h2", {}, "Install"),
        el(
          "ol",
          { class: "small" },
          el("li", {}, "Open Plugins in Monitorly as an instance administrator."),
          el("li", {}, `Choose ${p.name} in the marketplace.`),
          el("li", {}, "Check the permissions and confirm."),
        ),
        download && el("a", { class: "button", href: download }, `Download version ${latest.version}`),
        el(
          "dl",
          {},
          fact("Adds", provides(p).join(", ")),
          fact("Package signature", p.verified ? "Signed by the marketplace publisher" : "Not verified"),
          fact("Size", latest.size && `${Math.ceil(latest.size / 1024)} KiB`),
          typeof p.downloads === "number" && fact("Downloads", p.downloads.toLocaleString("en-GB")),
          fact("Licence", p.license),
          fact("Identifier", el("code", {}, p.id)),
          fact("Documentation", homepage && el("a", { href: homepage, rel: "noopener" }, "Read the guide")),
        ),
      ),
    ),
  ];
}

function messageView(title, text, retry) {
  document.title = title;
  return el(
    "div",
    { class: "intro" },
    el("h1", {}, title),
    el("p", { class: "muted" }, text),
    el("p", {}, retry ? el("button", { type: "button", onclick: start }, "Try again") : el("a", { href: "#/" }, "All plugins")),
  );
}

let plugins = [];

function route(moveFocus) {
  const [path, query = ""] = location.hash.replace(/^#\/?/, "").split("?");
  // Any other fragment is the skip link's target.
  if (path === "content") return;
  let id = "";
  try {
    id = decodeURIComponent(path);
  } catch {
    // A malformed address is treated as unknown.
    id = path;
  }
  const plugin = plugins.find((p) => p.id === id);
  const view = !id
    ? listView(plugins, new URLSearchParams(query))
    : plugin
      ? detailView(plugin)
      : messageView("Plugin not found", `There is no plugin with the identifier ${id}.`);
  main.replaceChildren(...[view].flat());
  if (moveFocus) {
    scrollTo(0, 0);
    main.focus({ preventScroll: true });
  }
}

async function start() {
  try {
    plugins = await load();
    route(false);
  } catch (error) {
    main.replaceChildren(messageView("The catalogue is not available", error.message, true));
  }
}

const themeButton = document.getElementById("theme");
const root = document.documentElement;
const labelTheme = () => (themeButton.textContent = root.dataset.theme === "dark" ? "Light theme" : "Dark theme");
themeButton.addEventListener("click", () => {
  root.dataset.theme = root.dataset.theme === "dark" ? "light" : "dark";
  try {
    localStorage.setItem("monitorly.theme", root.dataset.theme);
  } catch {
    // Storage can be blocked; the choice then lasts until the page is closed.
  }
  labelTheme();
});
labelTheme();

addEventListener("hashchange", () => route(true));
start();
