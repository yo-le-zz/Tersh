# Repositories (themes and plugins)

Settings (F8) lists the repositories. The official one (`yo-le-zz/Tersh`, `repository/index.json`) is built in and cannot be removed or forged by editing the config file. You can add community repositories by https URL (plain http is accepted only for localhost while developing).

Catalog: Plugins screen, `c`. Enter downloads a preview (plugin permissions, theme content), shows the source link, and installs only after you confirm. Anything not from the official repository shows a red UNVERIFIED warning and requires a capital `Y`. Every artifact is checked against the SHA-256 of the catalog before anything is written; a mismatch installs nothing. Updates are flagged `update X -> Y`; incompatible entries are greyed out. A repository following the Tersh format is never treated as a guarantee of safety.

Format: see `examples/repository/index.json`. Theme artifacts are the `.toml` file, plugin artifacts are `.tar.gz`.
