//! Built-in color schemes. Order of the colors:
//! background, foreground, accent, muted, success, warning, error, border, selection.
//! Many follow well-known open palettes (credited in the author field).

pub const EXTRA: &[(&str, &str, [&str; 9])] = &[
    // ---- dark classics
    (
        "nord",
        "Arctic Ice Studio",
        [
            "#2e3440", "#d8dee9", "#88c0d0", "#7b88a1", "#a3be8c", "#ebcb8b", "#bf616a", "#434c5e",
            "#3b4252",
        ],
    ),
    (
        "dracula",
        "Zeno Rocha",
        [
            "#282a36", "#f8f8f2", "#bd93f9", "#6272a4", "#50fa7b", "#f1fa8c", "#ff5555", "#44475a",
            "#343746",
        ],
    ),
    (
        "gruvbox-dark",
        "Pavel Pertsev",
        [
            "#282828", "#ebdbb2", "#83a598", "#928374", "#b8bb26", "#fabd2f", "#fb4934", "#504945",
            "#3c3836",
        ],
    ),
    (
        "gruvbox-material",
        "sainnhe",
        [
            "#292828", "#d4be98", "#7daea3", "#928374", "#a9b665", "#d8a657", "#ea6962", "#45403d",
            "#3c3836",
        ],
    ),
    (
        "solarized-dark",
        "Ethan Schoonover",
        [
            "#002b36", "#93a1a1", "#268bd2", "#586e75", "#859900", "#b58900", "#dc322f", "#0b3a47",
            "#073642",
        ],
    ),
    (
        "monokai",
        "Wimer Hazenberg",
        [
            "#272822", "#f8f8f2", "#66d9ef", "#75715e", "#a6e22e", "#e6db74", "#f92672", "#49483e",
            "#3e3d32",
        ],
    ),
    (
        "one-dark",
        "Atom",
        [
            "#282c34", "#abb2bf", "#61afef", "#5c6370", "#98c379", "#e5c07b", "#e06c75", "#3e4451",
            "#2c313a",
        ],
    ),
    (
        "tokyo-night",
        "enkia",
        [
            "#1a1b26", "#c0caf5", "#7aa2f7", "#565f89", "#9ece6a", "#e0af68", "#f7768e", "#292e42",
            "#283457",
        ],
    ),
    (
        "tokyo-night-storm",
        "enkia",
        [
            "#24283b", "#c0caf5", "#7aa2f7", "#565f89", "#9ece6a", "#e0af68", "#f7768e", "#3b4261",
            "#2e3c64",
        ],
    ),
    (
        "catppuccin-mocha",
        "Catppuccin",
        [
            "#1e1e2e", "#cdd6f4", "#89b4fa", "#6c7086", "#a6e3a1", "#f9e2af", "#f38ba8", "#313244",
            "#45475a",
        ],
    ),
    (
        "catppuccin-macchiato",
        "Catppuccin",
        [
            "#24273a", "#cad3f5", "#8aadf4", "#6e738d", "#a6da95", "#eed49f", "#ed8796", "#363a4f",
            "#494d64",
        ],
    ),
    (
        "catppuccin-frappe",
        "Catppuccin",
        [
            "#303446", "#c6d0f5", "#8caaee", "#737994", "#a6d189", "#e5c890", "#e78284", "#414559",
            "#51576d",
        ],
    ),
    (
        "rose-pine",
        "Rosé Pine",
        [
            "#191724", "#e0def4", "#c4a7e7", "#6e6a86", "#9ccfd8", "#f6c177", "#eb6f92", "#26233a",
            "#403d52",
        ],
    ),
    (
        "everforest-dark",
        "sainnhe",
        [
            "#2d353b", "#d3c6aa", "#7fbbb3", "#859289", "#a7c080", "#dbbc7f", "#e67e80", "#475258",
            "#3d484d",
        ],
    ),
    (
        "kanagawa",
        "rebelot",
        [
            "#1f1f28", "#dcd7ba", "#7e9cd8", "#727169", "#98bb6c", "#e6c384", "#e82424", "#2a2a37",
            "#2d4f67",
        ],
    ),
    (
        "ayu-dark",
        "dempfi",
        [
            "#0b0e14", "#bfbdb6", "#39bae6", "#565b66", "#aad94c", "#ffb454", "#f26d78", "#1b1f27",
            "#1c2733",
        ],
    ),
    (
        "ayu-mirage",
        "dempfi",
        [
            "#1f2430", "#cccac2", "#73d0ff", "#707a8c", "#d5ff80", "#ffcc66", "#f28779", "#2d3441",
            "#33415e",
        ],
    ),
    (
        "night-owl",
        "Sarah Drasner",
        [
            "#011627", "#d6deeb", "#82aaff", "#637777", "#addb67", "#ecc48d", "#ef5350", "#1d3b53",
            "#0b2942",
        ],
    ),
    (
        "material-palenight",
        "Material Theme",
        [
            "#292d3e", "#a6accd", "#82aaff", "#676e95", "#c3e88d", "#ffcb6b", "#f07178", "#3a3f58",
            "#343b51",
        ],
    ),
    (
        "material-ocean",
        "Material Theme",
        [
            "#0f111a", "#8f93a2", "#84ffff", "#464b5d", "#c3e88d", "#ffcb6b", "#ff5370", "#1a1c25",
            "#1f2233",
        ],
    ),
    (
        "synthwave-84",
        "Robb Owen",
        [
            "#262335", "#ffffff", "#ff7edb", "#848bbd", "#72f1b8", "#fede5d", "#fe4450", "#34294f",
            "#3b3359",
        ],
    ),
    (
        "cobalt2",
        "Wes Bos",
        [
            "#193549", "#ffffff", "#ffc600", "#7f9bb0", "#3ad900", "#ffc600", "#ff628c", "#1f4662",
            "#0d3a58",
        ],
    ),
    (
        "zenburn",
        "Jani Nurminen",
        [
            "#3f3f3f", "#dcdccc", "#8cd0d3", "#7f9f7f", "#7f9f7f", "#f0dfaf", "#cc9393", "#4f4f4f",
            "#494949",
        ],
    ),
    (
        "tomorrow-night",
        "Chris Kempson",
        [
            "#1d1f21", "#c5c8c6", "#81a2be", "#969896", "#b5bd68", "#f0c674", "#cc6666", "#373b41",
            "#282a2e",
        ],
    ),
    (
        "github-dark",
        "GitHub",
        [
            "#0d1117", "#c9d1d9", "#58a6ff", "#8b949e", "#3fb950", "#d29922", "#f85149", "#30363d",
            "#161b22",
        ],
    ),
    (
        "github-dimmed",
        "GitHub",
        [
            "#22272e", "#adbac7", "#539bf5", "#768390", "#57ab5a", "#c69026", "#e5534b", "#444c56",
            "#2d333b",
        ],
    ),
    (
        "oceanic-next",
        "Dmitri Voronianski",
        [
            "#1b2b34", "#cdd3de", "#6699cc", "#65737e", "#99c794", "#fac863", "#ec5f67", "#343d46",
            "#2c3d48",
        ],
    ),
    (
        "horizon",
        "Jonathan Olaleye",
        [
            "#1c1e26", "#d5d8da", "#26bbd9", "#6c6f93", "#29d398", "#fab795", "#e95678", "#2e303e",
            "#2a2d3a",
        ],
    ),
    // ---- original dark palettes
    (
        "midnight-blue",
        "yolezz",
        [
            "#0a1128", "#dbe4ff", "#4cc9f0", "#7280a8", "#5de2a5", "#ffd166", "#ff5d73", "#1c2a52",
            "#16234a",
        ],
    ),
    (
        "forest",
        "yolezz",
        [
            "#14201a", "#d5e5d0", "#7fd1a0", "#6f8f7a", "#8fd694", "#e6c87a", "#e07a6e", "#24382d",
            "#1d3026",
        ],
    ),
    (
        "sunset",
        "yolezz",
        [
            "#2b1b2e", "#f6e3d4", "#ff8c5a", "#a58a9b", "#9bd68a", "#ffcf6b", "#ff5f7e", "#432c47",
            "#3a2540",
        ],
    ),
    (
        "desert",
        "yolezz",
        [
            "#2e2418", "#ecdcc0", "#e0a458", "#a08d6e", "#a8c07a", "#f0c75e", "#d9694f", "#4a3a26",
            "#3b2e1d",
        ],
    ),
    (
        "ice",
        "yolezz",
        [
            "#0e1a24", "#e6f4ff", "#9ad7ff", "#6f8ba0", "#7de3c1", "#ffe08a", "#ff8a8a", "#1f3345",
            "#17293a",
        ],
    ),
    (
        "coffee",
        "yolezz",
        [
            "#1f1611", "#e8d8c4", "#d49a6a", "#9a8470", "#9fb87a", "#e3b25d", "#d9674f", "#3a2a20",
            "#30231a",
        ],
    ),
    // ---- neon and retro
    (
        "amber-terminal",
        "yolezz",
        [
            "#120c00", "#ffb000", "#ffcc33", "#a06c00", "#ffc83d", "#ffdf80", "#ff6a3d", "#3a2800",
            "#2a1c00",
        ],
    ),
    (
        "green-phosphor",
        "yolezz",
        [
            "#020f06", "#33ff66", "#7dffa0", "#1f9940", "#66ff99", "#d4ff4d", "#ff5555", "#0d3a1a",
            "#0a2a14",
        ],
    ),
    (
        "cyberpunk",
        "yolezz",
        [
            "#0d0221", "#f0e6ff", "#00f0ff", "#8a6fb0", "#05ffa1", "#fff200", "#ff2a6d", "#261447",
            "#2a1055",
        ],
    ),
    (
        "vaporwave",
        "yolezz",
        [
            "#1a1038", "#f5e9ff", "#ff71ce", "#9a86c8", "#01cdfe", "#fffb96", "#ff6c8f", "#34255f",
            "#3a2a70",
        ],
    ),
    // ---- light
    (
        "gruvbox-light",
        "Pavel Pertsev",
        [
            "#fbf1c7", "#3c3836", "#076678", "#7c6f64", "#79740e", "#b57614", "#9d0006", "#d5c4a1",
            "#ebdbb2",
        ],
    ),
    (
        "solarized-light",
        "Ethan Schoonover",
        [
            "#fdf6e3", "#586e75", "#268bd2", "#93a1a1", "#859900", "#b58900", "#dc322f", "#d9d2bd",
            "#eee8d5",
        ],
    ),
    (
        "one-light",
        "Atom",
        [
            "#fafafa", "#383a42", "#4078f2", "#a0a1a7", "#50a14f", "#c18401", "#e45649", "#dbdbdc",
            "#e5e5e6",
        ],
    ),
    (
        "catppuccin-latte",
        "Catppuccin",
        [
            "#eff1f5", "#4c4f69", "#1e66f5", "#8c8fa1", "#40a02b", "#df8e1d", "#d20f39", "#ccd0da",
            "#dce0e8",
        ],
    ),
    (
        "rose-pine-dawn",
        "Rosé Pine",
        [
            "#faf4ed", "#575279", "#907aa9", "#9893a5", "#56949f", "#ea9d34", "#b4637a", "#dfdad9",
            "#f2e9e1",
        ],
    ),
    (
        "everforest-light",
        "sainnhe",
        [
            "#fdf6e3", "#5c6a72", "#3a94c5", "#939f91", "#8da101", "#dfa000", "#f85552", "#e6e2cc",
            "#efebd4",
        ],
    ),
    (
        "ayu-light",
        "dempfi",
        [
            "#fafafa", "#5c6166", "#399ee6", "#8a9199", "#86b300", "#f2ae49", "#f07171", "#e6e6e6",
            "#e7eaed",
        ],
    ),
    (
        "paper",
        "yolezz",
        [
            "#f5f0e6", "#2b2b2b", "#1d5fa8", "#8a8478", "#3f7d3f", "#a66a00", "#b3342b", "#d9d1be",
            "#e8e0cd",
        ],
    ),
    (
        "sepia",
        "yolezz",
        [
            "#f4ecd8", "#5b4636", "#a0522d", "#9c8a72", "#5f7f3f", "#b8860b", "#a63d2f", "#dccfb0",
            "#e9dcc0",
        ],
    ),
    (
        "mint-light",
        "yolezz",
        [
            "#f2faf6", "#1f3a2e", "#1a9f78", "#6a8f7e", "#2f9e5e", "#b7791f", "#c0392b", "#cfe8da",
            "#dff3e8",
        ],
    ),
    (
        "lavender-light",
        "yolezz",
        [
            "#f7f4fd", "#2e2a45", "#6c4fd6", "#8d86ad", "#2f9d6f", "#b7791f", "#c2415d", "#ddd6f3",
            "#ebe5fa",
        ],
    ),
    // ---- accessibility
    (
        "high-contrast-dark",
        "yolezz",
        [
            "#000000", "#ffffff", "#00e5ff", "#b3b3b3", "#00ff66", "#ffeb3b", "#ff3b3b", "#ffffff",
            "#1a1a1a",
        ],
    ),
    (
        "high-contrast-light",
        "yolezz",
        [
            "#ffffff", "#000000", "#0033cc", "#4d4d4d", "#006400", "#8a5a00", "#b00000", "#000000",
            "#d9e6ff",
        ],
    ),
    (
        "colorblind-dark",
        "Okabe-Ito based",
        [
            "#14171c", "#e8eaed", "#56b4e9", "#8b93a1", "#009e73", "#e69f00", "#d55e00", "#2a303a",
            "#232a35",
        ],
    ),
    (
        "colorblind-light",
        "Okabe-Ito based",
        [
            "#fbfbf8", "#1f2328", "#0072b2", "#6b7280", "#009e73", "#e69f00", "#d55e00", "#d7d9d4",
            "#e6eef5",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_are_unique_and_colors_valid() {
        let mut seen: HashSet<&str> = ["tersh-dark", "tersh-light"].into_iter().collect();
        for (name, _, colors) in EXTRA {
            assert!(seen.insert(name), "duplicate theme {name}");
            for c in colors {
                assert!(crate::theme::parse_hex(c).is_ok(), "{name}: bad color {c}");
            }
        }
        assert!(EXTRA.len() >= 50);
    }
}
