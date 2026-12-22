// Download chooser: picks the right release file for the visitor's system.
(function () {
  "use strict";

  const BASE = "https://github.com/nelg/twin-karumba/releases/latest/download/";
  const RPM = "twin-karumba-linux-x86_64.rpm";
  const ARCH = "twin-karumba-arch-x86_64.pkg.tar.zst";
  const $ = (id) => document.getElementById(id);
  const code = (s) => "<pre><code>" + s + "</code></pre>";

  const MENU = "Start <em>Twin Karumba</em> from the games in your applications menu, or run <code>twin-karumba</code>.";
  const FOLDER = "In the folder you downloaded it to, install it:";
  const SCORES = "High scores are kept in <code>~/.local/share/twin-karumba/</code>.";
  const rpm = (name, command) => ({ title: name, file: RPM, steps: [FOLDER + code(command + " ./" + RPM), MENU], note: SCORES });

  const DOWNLOADS = {
    windows: { title: "Windows", file: "twin-karumba-windows-x86_64.zip", steps: [
      "Unzip the file: it holds just <code>twin-karumba.exe</code>.",
      "Run <code>twin-karumba.exe</code>.",
      "If Windows says \"Windows protected your PC\", choose <em>More info</em>, then <em>Run anyway</em>.",
    ] },
    macos: { title: "macOS", file: "twin-karumba-macos-universal.zip", steps: [
      "Unzip the file and move <em>Twin Karumba</em> to Applications if you like.",
      "The first time, right-click it and choose <em>Open</em>, then <em>Open</em> again.",
    ] },
    android: { title: "Android", file: "twin-karumba-android.apk", steps: [
      "Open the downloaded <code>twin-karumba-android.apk</code> and allow installing from your browser or files app when asked.",
      "Drag anywhere to fly, like a trackpad. FIRE and BOMB are in the bottom right corner.",
      "One player on touch; plug in a keyboard or game controller for two.",
      "If you tried an early test build, uninstall it first; after that, new versions install over the old one.",
    ] },
    arch: { title: "Arch Linux", file: ARCH, steps: [FOLDER + code("sudo pacman -U ./" + ARCH), MENU], note: SCORES },
    fedora: rpm("Fedora", "sudo dnf install"),
    openmandriva: rpm("OpenMandriva", "sudo dnf install --nogpgcheck"),
    opensuse: rpm("openSUSE", "sudo zypper install --allow-unsigned-rpm"),
    other: { title: "Linux", file: "twin-karumba-linux-x86_64.tar.gz", steps: [
      "Unpack it and start the game:" + code("tar xzf twin-karumba-linux-x86_64.tar.gz\n./twin-karumba"),
      "Sound plays through PulseAudio or PipeWire, or ALSA.",
    ] },
  };

  function detect() {
    const ua = navigator.userAgent || "";
    const plat = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
    const p = plat + " " + ua;
    if (/iPhone|iPad|iPod/i.test(p)) return { os: "" };
    if (/Android/i.test(p)) return { os: "android", name: "Android" };
    if (/Win/i.test(p)) return { os: "windows", name: "Windows" };
    if (/Mac/i.test(p)) return { os: "macos", name: "macOS" };
    if (/Linux|X11/i.test(p)) {
      // most browsers don't say which distribution
      const distro = /Fedora/i.test(ua) ? "fedora" : /Ubuntu|Debian/i.test(ua) ? "other" : "";
      return { os: "linux", name: "Linux", distro: distro };
    }
    return { os: "" };
  }

  function render() {
    const os = $("os").value;
    $("distro-step").hidden = os !== "linux";
    const d = DOWNLOADS[os === "linux" ? $("distro").value : os];
    const box = $("result");
    box.hidden = !d;
    if (!d) return;
    box.innerHTML = "<h3>Your download: " + d.title + "</h3>" +
      '<div class="files"><a class="file" href="' + BASE + d.file + '"><span>⬇ ' + d.file + "</span></a></div>" +
      "<ol>" + d.steps.map((s) => "<li>" + s + "</li>").join("") + "</ol>" +
      (d.note ? "<p>" + d.note + "</p>" : "");
  }

  function init() {
    const found = detect();
    $("os").value = found.os;
    if (found.distro) $("distro").value = found.distro;
    $("detected").textContent = found.os
      ? "We think you are using " + found.name + ". Change it below if that is wrong."
      : "We could not tell which system you use: please choose it below.";
    $("os").addEventListener("change", render);
    $("distro").addEventListener("change", render);
    render();
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();
})();
