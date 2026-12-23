// Runs before first paint, so that a stored dark theme or custom colours never flash the default ones.
(function () {
  var choice = null;
  var look = null;
  try {
    choice = localStorage.getItem("monitorly.theme");
    look = JSON.parse(localStorage.getItem("monitorly.look"));
  } catch (e) {
    // Storage can be blocked; the system preference still applies.
  }
  var dark = choice === "dark" || (choice !== "light" && matchMedia("(prefers-color-scheme: dark)").matches);
  var root = document.documentElement;
  root.dataset.theme = dark ? "dark" : "light";
  var tokens = look && look[dark ? "dark" : "light"];
  for (var name in tokens) if (name.indexOf("--") === 0) root.style.setProperty(name, tokens[name]);
})();
