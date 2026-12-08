# Themes

Tersh ships with 55 built-in themes, selectable in the Themes screen (F7) or from Settings (F8) with ←/→. Press Enter to apply.

- **Dark classics**: nord, dracula, gruvbox-dark, gruvbox-material, solarized-dark, monokai, one-dark, tokyo-night, tokyo-night-storm, catppuccin-mocha/macchiato/frappe, rose-pine, everforest-dark, kanagawa, ayu-dark, ayu-mirage, night-owl, material-palenight, material-ocean, synthwave-84, cobalt2, zenburn, tomorrow-night, github-dark, github-dimmed, oceanic-next, horizon
- **Original dark palettes**: tersh-dark, midnight-blue, forest, sunset, desert, ice, coffee
- **Neon and retro**: amber-terminal, green-phosphor, cyberpunk, vaporwave
- **Light**: tersh-light, gruvbox-light, solarized-light, one-light, catppuccin-latte, rose-pine-dawn, everforest-light, ayu-light, paper, sepia, mint-light, lavender-light
- **Accessibility**: high-contrast-dark, high-contrast-light, colorblind-dark, colorblind-light (Okabe-Ito based palette: status colors stay distinguishable)

Many palettes follow well-known open color schemes; the author field credits the original authors. Colors are mapped onto Tersh's nine roles and may differ slightly from the originals.

## Your own theme

A theme is a TOML file in the `themes` folder (see `examples/themes/nord.toml`). All nine colors are required as `#rrggbb`: background, foreground, accent, muted, success, warning, error, border, selection. `version` is `X.Y.Z`; `tersh` is the supported Tersh range. Invalid themes are ignored instead of breaking the UI. In the Themes screen: `i` imports a file, `e` exports the current theme, `x` removes an installed theme, `c` opens the online catalog.

Built-in themes can also be switched by plugins: *Theme rotator* (next, previous, random) and *Day/night theme*.
