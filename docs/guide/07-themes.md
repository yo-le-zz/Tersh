# Themes and the theme maker

## Choosing a theme

Themes screen (F7): 55 built-in themes (dark, light, retro, high contrast, colorblind-safe). Up/Down then Enter applies. In Settings (F8) you can also change theme with Left/Right.

## Theme maker (live preview)

  n  new theme starting from the current one · m  edit the selected theme
  Up/Down choose a color role · Left/Right change the current channel by 1 (hold Shift for 16)
  Tab, or r / g / b  choose red, green or blue · H or Enter type an exact #rrggbb
  s  save with a name · Esc  cancel

The whole interface is re-colored as you edit. A readability panel shows WCAG contrast ratios (AA needs 4.5:1 for text). Saved themes go to your themes folder and can be exported (e) and shared.

## From one color

The "Theme forge" plugin builds a full palette from a single accent color and previews it live: Ctrl+P > "Create a theme from an accent color".

## Your own file

A theme is a small TOML file with nine colors; see examples/themes/nord.toml and docs/themes.md.
