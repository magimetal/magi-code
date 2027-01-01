(() => {
  "use strict";

  const THEME_STORAGE_KEY = "magi-code-site-theme";
  const DEFAULT_THEME_ID = "catppuccin-mocha";
  const fields = ["id", "name", "variant", "background", "panel", "code", "highlight", "selection", "primary", "secondary", "muted", "dim", "accent", "accentSecondary", "accentTertiary", "success", "error", "warning", "info", "border", "function", "lineNumber"];
  const rows = [
    "blood|Blood|dark|#0f0507|#260a0e|#0f0507|#260a0e|#3f1117|#eadcc8|#b89f96|#b89f96|#b89f96|#ff616b|#c9a24b|#dca984|#9bb53e|#f45b2f|#c9a24b|#dba0b1|#5a1219|#dca984|#b89f96",
    "matrix-green|Matrix Green|dark|#001a12|#00271b|#00150f|#063b28|#0b5a3c|#d8ffe9|#8de0ae|#4c9f70|#2f704d|#39ff88|#20d6a0|#b7ff4a|#39ff88|#ff5c7a|#ffd166|#57c7ff|#4c9f70|#20d6a0|#2f704d",
    "ayu-dark|Ayu Dark|dark|#0b0e14|#0d1017|#10141c|#161a24|#1b1f29|#bfbdb6|#5a6378|#454b5c|#454b5c|#e6b450|#59c2ff|#39bae6|#70bf56|#d95757|#e6b450|#59c2ff|#1b1f29|#ffb454|#454b5c",
    "ayu-light|Ayu Light|light|#ffffff|#fcfcfc|#ebeef0|#e8eaed|#e8eaed|#5c6166|#828e9f|#abb0b6|#abb0b6|#f29718|#399ee6|#55b4d4|#6cbf43|#e65050|#f29718|#399ee6|#e8eaed|#f2ae49|#abb0b6",
    "ayu-mirage|Ayu Mirage|dark|#171b24|#1f2430|#181c26|#1a1f29|#282e3b|#cccac2|#707a8c|#565e6e|#565e6e|#ffcc66|#73d0ff|#5ccfe6|#87d96c|#ff6666|#ffcc66|#73d0ff|#282e3b|#ffd580|#565e6e",
    "catppuccin-frappe|Catppuccin Frappé|dark|#232634|#303446|#292c3c|#414559|#51576d|#c6d0f5|#b5bfe2|#a5adce|#838ba7|#ca9ee6|#85c1dc|#f4b8e4|#a6d189|#e78284|#e5c890|#99d1db|#626880|#8caaee|#737994",
    "catppuccin-latte|Catppuccin Latte|light|#eff1f5|#e6e9ef|#dce0e8|#ccd0da|#bcc0cc|#4c4f69|#5c5f77|#6c6f85|#8c8fa1|#8839ef|#209fb5|#ea76cb|#40a02b|#d20f39|#df8e1d|#04a5e5|#acb0be|#1e66f5|#9ca0b0",
    "catppuccin-macchiato|Catppuccin Macchiato|dark|#181926|#24273a|#1e2030|#363a4f|#494d64|#cad3f5|#b8c0e0|#a5adcb|#8087a2|#c6a0f6|#7dc4e4|#f5bde6|#a6da95|#ed8796|#eed49f|#91d7e3|#5b6078|#8aadf4|#6e738d",
    "catppuccin-mocha|Catppuccin Mocha|dark|#11111b|#1e1e2e|#181825|#313244|#45475a|#cdd6f4|#bac2de|#a6adc8|#7f849c|#cba6f7|#74c7ec|#f5c2e7|#a6e3a1|#f38ba8|#f9e2af|#89dceb|#585b70|#89b4fa|#6c7086",
    "dracula|Dracula|dark|#1e1f29|#282a36|#21222c|#44475a|#44475a|#f8f8f2|#a4a6b3|#7c7f8f|#6272a4|#bd93f9|#8be9fd|#ff79c6|#50fa7b|#ff5555|#f1fa8c|#8be9fd|#6272a4|#50fa7b|#6272a4",
    "everforest-dark|Everforest Dark|dark|#232a2e|#2d353b|#343f44|#343f44|#3d484d|#d3c6aa|#9da9a0|#859289|#7a8478|#a7c080|#7fbbb3|#83c092|#a7c080|#e67e80|#dbbc7f|#7fbbb3|#4f585e|#7fbbb3|#7a8478",
    "everforest-light|Everforest Light|light|#fdf6e3|#f4f0d9|#efebd4|#efebd4|#e6e2cc|#5c6a72|#617161|#758573|#8b9684|#6b7d00|#2f80ae|#268a62|#6b7d00|#d14545|#a88300|#2f80ae|#758573|#2f80ae|#8b9684",
    "flexoki-dark|Flexoki Dark|dark|#100f0f|#1c1b1a|#1c1b1a|#282726|#343331|#cecdc3|#b7b5ac|#878580|#6f6e69|#da702c|#4385be|#ce5d97|#879a39|#d14d41|#d0a215|#3aa99f|#575653|#da702c|#6f6e69",
    "flexoki-light|Flexoki Light|light|#fffcf0|#fffcf0|#f2f0e5|#f2f0e5|#e6e4d9|#100f0f|#575653|#6f6e69|#878580|#bc5215|#205ea6|#a02f6f|#66800b|#af3029|#ad8301|#24837b|#cecdc3|#bc5215|#878580",
    "github-dark-dimmed|GitHub Dark Dimmed|dark|#1c2128|#22272e|#1c2128|#2d333b|#2d333b|#adbac7|#768390|#636e7b|#444c56|#539bf5|#dcbdfb|#f79981|#57ab5a|#e5534b|#c69026|#6cb6ff|#373e47|#dcbdfb|#636e7b",
    "github-light|GitHub Light|light|#ffffff|#ffffff|#f6f8fa|#f6f8fa|#f6f8fa|#1f2328|#656d76|#6e7781|#8c959f|#0969da|#8250df|#bf3989|#1a7f37|#cf222e|#9a6700|#0969da|#d0d7de|#6639ba|#8c959f",
    "gruvbox-dark|Gruvbox Dark|dark|#1d2021|#282828|#282828|#3c3836|#504945|#ebdbb2|#d5c4a1|#bdae93|#a89984|#fe8019|#8ec07c|#d3869b|#b8bb26|#fb4934|#fabd2f|#8ec07c|#7c6f64|#b8bb26|#7c6f64",
    "gruvbox-light|Gruvbox Light|light|#f9f5d7|#fbf1c7|#fbf1c7|#ebdbb2|#d5c4a1|#3c3836|#504945|#665c54|#7c6f64|#d65d0e|#689d6a|#b16286|#98971a|#cc241d|#d79921|#689d6a|#a89984|#98971a|#a89984",
    "kanagawa-dragon|Kanagawa Dragon|dark|#181616|#12120f|#0d0c0c|#282727|#282727|#c5c9c5|#a6a69c|#737c73|#625e5a|#8992a7|#8ba4b0|#a292a3|#87a987|#ff5d62|#ff9e3b|#8ba4b0|#625e5a|#8ba4b0|#625e5a",
    "kanagawa-lotus|Kanagawa Lotus|light|#f2ecbc|#dcd5ac|#d5cea3|#e7dba0|#e7dba0|#545464|#716e61|#8a8980|#8a8980|#624c83|#4d699b|#b35b79|#6f894e|#d7474b|#de9800|#5d57a3|#8a8980|#4d699b|#8a8980",
    "kanagawa-wave|Kanagawa Wave|dark|#1f1f28|#181820|#16161d|#2a2a37|#2a2a37|#dcd7ba|#c8c093|#727169|#54546d|#957fb8|#7e9cd8|#d27e99|#98bb6c|#ff5d62|#ff9e3b|#7fb4ca|#54546d|#7e9cd8|#54546d",
    "light-owl|Light Owl|light|#fbfbfb|#fbfbfb|#f0f0f0|#f0f0f0|#d3e8f8|#403f53|#5f6b80|#989fb1|#90a7b0|#994cc3|#4876d6|#0c969b|#2aa298|#e64d49|#daaa01|#4876d6|#e8eaed|#4876d6|#989fb1",
    "monokai-pro|Monokai Pro|dark|#19181a|#2d2a2e|#221f22|#403e41|#403e41|#fcfcfa|#c1c0c0|#939293|#727072|#ff6188|#78dce8|#ab9df2|#a9dc76|#ff6188|#fc9867|#78dce8|#5b595c|#a9dc76|#727072",
    "night-owl|Night Owl|dark|#010e1a|#011627|#011627|#0e293f|#1d3b53|#d6deeb|#a7bfc8|#7fdbca|#637777|#c792ea|#82aaff|#7fdbca|#addb67|#ef5350|#ffeb95|#7fdbca|#1d3b53|#82aaff|#637777",
    "nord|Nord|dark|#242933|#2e3440|#2e3440|#3b4252|#434c5e|#eceff4|#e5e9f0|#d8dee9|#4c566a|#88c0d0|#81a1c1|#b48ead|#a3be8c|#bf616a|#ebcb8b|#88c0d0|#4c566a|#88c0d0|#4c566a",
    "one-dark|One Dark|dark|#21252b|#282c34|#282c34|#2c323c|#3e4451|#abb2bf|#828997|#5c6370|#636d83|#61afef|#56b6c2|#c678dd|#98c379|#e06c75|#e5c07b|#56b6c2|#4b5363|#61afef|#636d83",
    "one-light|One Light|light|#fafafa|#f0f0f0|#f0f0f0|#e6e6e6|#dcdcdc|#383a42|#a0a1a7|#818387|#a0a1a7|#4078f2|#0184bc|#a626a4|#50a14f|#e45649|#986801|#0184bc|#c9c9c9|#4078f2|#a0a1a7",
    "palenight|Palenight|dark|#1b1e2b|#292d3e|#1b1e2b|#414863|#444267|#a6accd|#717cb4|#676e95|#515772|#c792ea|#82aaff|#89ddff|#c3e88d|#f07178|#ffcb6b|#89ddff|#364367|#82aaff|#676e95",
    "rose-pine|Rose Pine|dark|#191724|#1f1d2e|#26233a|#21202e|#403d52|#e0def4|#908caa|#6e6a86|#524f67|#c4a7e7|#9ccfd8|#ebbcba|#9ccfd8|#eb6f92|#f6c177|#31748f|#524f67|#9ccfd8|#6e6a86",
    "rose-pine-dawn|Rose Pine Dawn|light|#faf4ed|#fffaf3|#f2e9e1|#f4ede8|#dfdad9|#575279|#797593|#9893a5|#9893a5|#907aa9|#56949f|#d7827a|#56949f|#b4637a|#ea9d34|#286983|#9893a5|#56949f|#9893a5",
    "rose-pine-moon|Rose Pine Moon|dark|#232136|#2a273f|#393552|#2a283e|#44415a|#e0def4|#908caa|#6e6a86|#56526e|#c4a7e7|#9ccfd8|#ea9a97|#9ccfd8|#eb6f92|#f6c177|#3e8fb0|#56526e|#9ccfd8|#6e6a86",
    "silkcircuit-dawn|SilkCircuit Dawn|light|#faf8ff|#f1ecff|#efeaff|#e1daf7|#c5bce0|#2b2540|#3d3558|#5a4d78|#8b6ab8|#7e2bd5|#007f8e|#b40077|#1f8752|#c1272d|#a88600|#2952cc|#8b6ab8|#007f8e|#8b6ab8",
    "silkcircuit-glow|SilkCircuit Glow|dark|#0a0816|#0e0c18|#12101c|#1a0033|#330066|#ffffff|#eeeeff|#aa99cc|#cc66ff|#ff00ff|#00ffff|#ff0099|#00ff00|#ff0066|#ffff00|#00ffff|#aa99cc|#00ffff|#cc66ff",
    "silkcircuit-neon|SilkCircuit Neon|dark|#121218|#181820|#1e1e28|#37324b|#3c3c50|#f8f8f2|#bcbcca|#82879f|#6e7daf|#e135ff|#80ffea|#ff6ac1|#50fa7b|#ff6363|#f1fa8c|#80ffea|#82879f|#80ffea|#6e7daf",
    "silkcircuit-soft|SilkCircuit Soft|dark|#1a1626|#201c2a|#2a2636|#44475a|#524766|#f8f8f2|#d4d0e0|#9e96b2|#b199ff|#e892ff|#99ffee|#ff99dd|#66ff99|#ff6677|#ffe699|#99ffee|#9e96b2|#99ffee|#b199ff",
    "silkcircuit-vibrant|SilkCircuit Vibrant|dark|#0f0c1a|#140f22|#1a142a|#3a2e5a|#403355|#f8f8f2|#e0dce8|#9e8eb8|#b366ff|#ff00ff|#00ffcc|#ff00cc|#00ff66|#ff3366|#ffcc00|#00ffcc|#9e8eb8|#00ffcc|#b366ff",
    "solarized-dark|Solarized Dark|dark|#002b36|#073642|#073642|#073642|#073642|#839496|#93a1a1|#586e75|#657b83|#268bd2|#2aa198|#d33682|#859900|#dc322f|#b58900|#2aa198|#657b83|#268bd2|#586e75",
    "solarized-light|Solarized Light|light|#fdf6e3|#eee8d5|#eee8d5|#eee8d5|#eee8d5|#657b83|#586e75|#839496|#93a1a1|#268bd2|#2aa198|#d33682|#859900|#dc322f|#b58900|#2aa198|#93a1a1|#268bd2|#93a1a1",
    "tokyo-night|Tokyo Night|dark|#16161e|#1a1b26|#1a1b26|#292e42|#33467c|#c0caf5|#a9b1d6|#565f89|#3b4261|#bb9af7|#7aa2f7|#7dcfff|#9ece6a|#f7768e|#e0af68|#7dcfff|#414868|#7aa2f7|#3b4261",
    "tokyo-night-moon|Tokyo Night Moon|dark|#1e2030|#222436|#222436|#2f334d|#2d3f76|#c8d3f5|#828bb8|#636da6|#3b4261|#c099ff|#82aaff|#86e1fc|#c3e88d|#ff757f|#ffc777|#86e1fc|#444a73|#82aaff|#3b4261",
    "tokyo-night-storm|Tokyo Night Storm|dark|#1f2335|#24283b|#292e42|#292e42|#2e3c64|#c0caf5|#a9b1d6|#565f89|#565f89|#bb9af7|#7aa2f7|#7dcfff|#9ece6a|#f7768e|#ff9e64|#7dcfff|#565f89|#7aa2f7|#565f89"
  ];
  const themes = rows.map((row) => Object.fromEntries(row.split("|").map((value, index) => [fields[index], value])));
  const themesById = new Map(themes.map((theme) => [theme.id, theme]));

  function storedThemeId() {
    try { return localStorage.getItem(THEME_STORAGE_KEY); } catch { return null; }
  }

  function blendColors(start, end, amount) {
    const channels = (color) => color.match(/[a-f\d]{2}/gi).map((channel) => Number.parseInt(channel, 16));
    const from = channels(start);
    const to = channels(end);
    return `#${from.map((channel, index) => Math.round(channel + (to[index] - channel) * amount).toString(16).padStart(2, "0")).join("")}`;
  }

  function fastGradient(theme) {
    if (theme.id === "matrix-green" || theme.id === "blood") {
      return [
        theme.accent,
        blendColors(theme.accent, theme.accentSecondary, 1 / 3),
        blendColors(theme.accent, theme.accentSecondary, 2 / 3),
        theme.accentSecondary,
        blendColors(theme.accentSecondary, theme.accentTertiary, 1 / 3),
        blendColors(theme.accentSecondary, theme.accentTertiary, 2 / 3),
        theme.accentTertiary
      ];
    }
    return Array.from({ length: 7 }, (_, index) => blendColors(theme.accent, theme.primary, index / 6));
  }

  function luminance(color) {
    const channels = color.match(/[a-f\d]{2}/gi).map((channel) => {
      const value = Number.parseInt(channel, 16) / 255;
      return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
    });
    return channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
  }

  function readableColor(color, backgrounds, variant) {
    const backgroundLuminances = backgrounds.map(luminance);
    const target = variant === "light" ? "#000000" : "#ffffff";
    for (let step = 0; step <= 100; step += 1) {
      const candidate = blendColors(color, target, step / 100);
      const value = luminance(candidate);
      if (backgroundLuminances.every((background) =>
        (Math.max(value, background) + 0.05) / (Math.min(value, background) + 0.05) >= 4.6)) return candidate;
    }
    return target;
  }

  function applyTheme(theme) {
    const root = document.documentElement;
    const properties = {
      "color-scheme": theme.variant,
      "--background": theme.background,
      "--surface": theme.panel,
      "--surface-hover": theme.highlight,
      "--border": theme.border,
      "--text": theme.primary,
      "--muted": theme.secondary,
      "--subtle": theme.muted,
      "--accent": theme.accent,
      "--accent-bright": theme.accentTertiary,
      "--green": theme.success,
      "--cyan": theme.info,
      "--theme-code": theme.code,
      "--theme-highlight": theme.highlight,
      "--theme-selection": theme.selection,
      "--theme-dim": theme.dim,
      "--theme-accent-secondary": theme.accentSecondary,
      "--theme-accent-tertiary": theme.accentTertiary,
      "--theme-error": theme.error,
      "--theme-warning": theme.warning,
      "--theme-function": theme.function,
      "--theme-line-number": theme.lineNumber
    };
    // Website text must remain readable; terminal replicas retain the source palette.
    const backgrounds = [theme.background, theme.panel, theme.code, theme.highlight];
    for (const name of ["--text", "--muted", "--subtle", "--accent", "--accent-bright", "--green", "--cyan", "--theme-dim", "--theme-accent-secondary", "--theme-accent-tertiary", "--theme-error", "--theme-warning", "--theme-function"]) {
      properties[`--source${name.slice(1)}`] = properties[name];
      properties[name] = readableColor(properties[name], backgrounds, theme.variant);
    }
    fastGradient(theme).forEach((color, index) => { properties[`--tui-fast-${index}`] = color; });
    for (const [name, value] of Object.entries(properties)) root.style.setProperty(name, value);
    root.dataset.theme = theme.id;
    const meta = document.querySelector('meta[name="theme-color"]');
    if (meta) meta.content = theme.background;
    window.dispatchEvent(new CustomEvent("magi-theme-change", { detail: theme }));
  }

  const initialTheme = themesById.get(storedThemeId()) || themesById.get(DEFAULT_THEME_ID);
  applyTheme(initialTheme);

  function setupSelector() {
    const select = document.querySelector("#site-theme");
    if (!select) return;
    select.replaceChildren(...themes.map((theme) => {
      const option = document.createElement("option");
      option.value = theme.id;
      option.textContent = theme.name;
      return option;
    }));
    select.value = initialTheme.id;
    select.addEventListener("change", () => {
      const theme = themesById.get(select.value);
      if (!theme) return;
      applyTheme(theme);
      try { localStorage.setItem(THEME_STORAGE_KEY, theme.id); } catch { /* Theme still applies for this page. */ }
    });
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", setupSelector, { once: true });
  else setupSelector();
})();
