// Runs before first paint so a stored dark theme never flashes light.
(function () {
  var choice = null;
  try {
    choice = localStorage.getItem("monitorly.theme");
  } catch (e) {
    // Storage can be blocked; the system preference still applies.
  }
  var dark = choice === "dark" || (choice !== "light" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
})();
