# Themes

Tersh ships with 55 built-in themes, selectable in the Themes screen (F7) or from Settings (F8) with ←/→. Press Enter to apply.

- **Dark classics**: nord, dracula, gruvbox-dark, gruvbox-material, solarized-dark, monokai, one-dark, tokyo-night, tokyo-night-storm, catppuccin-mocha/macchiato/frappe, rose-pine, everforest-dark, kanagawa, ayu-dark, ayu-mirage, night-owl, material-palenight, material-ocean, synthwave-84, cobalt2, zenburn, tomorrow-night, github-dark, github-dimmed, oceanic-next, horizon
- **Original dark palettes**: tersh-dark, midnight-blue, forest, sunset, desert, ice, coffee
- **Neon and retro**: amber-terminal, green-phosphor, cyberpunk, vaporwave
- **Light**: tersh-light, gruvbox-light, solarized-light, one-light, catppuccin-latte, rose-pine-dawn, everforest-light, ayu-light, paper, sepia, mint-light, lavender-light
- **Accessibility**: high-contrast-dark, high-contrast-light, colorblind-dark, colorblind-light (Okabe-Ito based palette: status colors stay distinguishable)

Many palettes follow well-known open color schemes; the author field credits the original authors. Colors are mapped onto Tersh's nine roles and may differ slightly from the originals.

## Theme maker

Themes screen (F7): `n` starts a new theme from the current one, `m` edits the selected theme. Choose a color role with Up/Down, change the red, green or blue channel with Left/Right (Shift for steps of 16; Tab or r/g/b selects the channel), `H` types an exact `#rrggbb`, `s` saves with a name, Esc cancels. The whole interface is re-colored while you edit, and a panel shows WCAG contrast ratios. The "Theme forge" plugin builds a complete palette from one accent color with the same live preview.

## Your own theme

A theme is a TOML file in the `themes` folder (see `examples/themes/nord.toml`). All nine colors are required as `#rrggbb`: background, foreground, accent, muted, success, warning, error, border, selection. `version` is `X.Y.Z`; `tersh` is the supported Tersh range. Invalid themes are ignored instead of breaking the UI. In the Themes screen: `i` imports a file, `e` exports the current theme, `x` removes an installed theme, `c` opens the online catalog.

Built-in themes can also be switched by plugins: *Theme rotator* (next, previous, random) and *Day/night theme*.
