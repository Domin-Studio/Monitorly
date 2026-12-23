// Optional extras: styled tooltips, arrow keys on uptime bars and the visitor's local time.
(() => {
  const page = document.querySelector(".page");
  if (!page) return;
  // People leave the page open during an outage. Not while someone is typing or in the background.
  setInterval(() => {
    const typing = [...document.querySelectorAll("input")].some((i) => i.value !== i.defaultValue);
    if (!document.hidden && !typing) location.reload();
  }, 120000);
  const tip = document.createElement("div");
  tip.className = "tip";
  tip.hidden = true;
  tip.setAttribute("role", "status");
  page.append(tip);
  let current;
  const hide = () => {
    current?.classList.remove("on");
    current = null;
    tip.hidden = true;
  };
  const show = (cell) => {
    if (cell === current) return;
    hide();
    if (cell.title) {
      cell.dataset.t = cell.title;
      cell.removeAttribute("title");
    }
    current = cell;
    cell.classList.add("on");
    tip.textContent = cell.dataset.t;
    tip.hidden = false;
    const box = cell.getBoundingClientRect();
    const root = page.getBoundingClientRect();
    const middle = box.left - root.left + box.width / 2 - tip.offsetWidth / 2;
    tip.style.left = Math.max(8, Math.min(middle, root.width - tip.offsetWidth - 8)) + "px";
    tip.style.top = box.bottom - root.top - cell.parentNode.offsetHeight - tip.offsetHeight - 8 + "px";
  };
  const cellOf = (e) => e.target.closest?.(".bars i,.hits i");
  for (const type of ["pointerover", "pointerdown"])
    page.addEventListener(type, (e) => {
      const cell = cellOf(e);
      cell ? show(cell) : hide();
    });
  page.addEventListener("pointerleave", hide);
  page.addEventListener("focusout", hide);
  const strips = page.querySelectorAll(".bars,.hits");
  // Beyond this many strips an extra tab stop each would slow keyboard users down.
  if (strips.length <= 30)
    for (const strip of strips) {
      strip.tabIndex = 0;
      strip.addEventListener("keydown", (e) => {
        const cells = [...strip.children].filter((c) => c.offsetWidth);
        const at = cells.indexOf(current);
        const next = {
          ArrowLeft: at < 0 ? cells.length - 1 : at - 1,
          ArrowRight: at < 0 ? 0 : at + 1,
          Home: 0,
          End: cells.length - 1,
        }[e.key];
        if (e.key === "Escape") hide();
        if (next === undefined) return;
        e.preventDefault();
        show(cells[Math.max(0, Math.min(next, cells.length - 1))]);
      });
    }
  const local = new Intl.DateTimeFormat(document.documentElement.lang || undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });
  for (const time of page.querySelectorAll("time"))
    time.title = page.dataset.local.replace("{}", local.format(new Date(time.dateTime)));
})();
