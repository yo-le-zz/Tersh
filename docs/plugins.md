# Plugins and API (plugin API 1.0.0)

A plugin is an executable started by Tersh in its own process. It talks JSON lines on stdin/stdout, so it can be written in any language and cannot touch Tersh's memory or secrets. Every request is checked against the permissions you granted before it reaches the application.

## Manifest (`plugin.toml`)

```toml
id = "hello"                      # lowercase letters, digits, - and _ ; must equal the folder name
name = "Hello"
version = "1.0.0"
api = ">=1.0.0,<2.0.0"            # supported plugin API range
entry = "run.sh"                  # relative, cannot leave the plugin folder
permissions = ["ui", "metrics"]
dependencies = [{ id = "base", version = ">=1.2.0" }]
```

## Protocol

Plugin to host: `{"id":N,"type":"<name>", ...fields}`, one JSON object per line on stdout. Host reply: `{"id":N,"type":"ok","data":...}` or `{"id":N,"type":"error","message":"..."}`. Events use `id` 0: `{"id":0,"type":"event","name":"...","data":...}`.

The first message must be `hello` (`{"id":1,"type":"hello","plugin":"<id>","api":"<range>"}`), answered within 5 s or the plugin is stopped.

## Permissions

`ui`, `metrics`, `servers_read`, `events`, `inter_plugin`, `config`, `themes`, `vault`, and the sensitive ones: `ssh_exec`, `sftp`, `servers_write`, `connections`, `network`. Secrets are never exposed. Every request is checked against what the user granted.

## Requests

| Request | Permission | Fields and result |
|---|---|---|
| `add_command` | ui | `name`, `title`: palette entry; invoking it sends event `command` |
| `add_view`, `add_panel` | ui | `view`/`panel`, `title`, `text`, `series` (numbers for a graph) |
| `add_sftp_action` | ui | `name`, `title`: SFTP palette entry; event `sftp_action` |
| `add_admin_tool` | ui | `name`, `title`, `command`: proposed in the Admin shell, the user confirms |
| `notify` | ui | `text` |
| `show_text` | ui | `title`, `text`: opens a window; **replies when the user closes it** |
| `ask_user` | ui | `title`, `default`, `secret`: asks a line; result `{text}` (null if cancelled) |
| `goto` | ui | `screen`: servers, dashboard, sftp, terminal, admin, plugins, themes, settings |
| `list_themes` | ui | `{themes: [...], current}` |
| `set_theme` | ui | `name` |
| `get_theme` | themes | `name` (optional): `{name, author, version, colors}` |
| `preview_theme` | themes | `colors` (nine `#rrggbb`: background, foreground, accent, muted, success, warning, error, border, selection) applied live to the whole UI; `null` reverts |
| `save_theme` | themes | `name`, `colors`: saved in the themes folder |
| `get_config`, `set_config` | config | `key`, `value`: theme, mouse, notifications, system_notifications, graph_history_points, list_split_pct |
| `list_servers` | servers_read | id, name, host, port, user, group, connected (never secrets) |
| `active_server` | servers_read | `{server_id, server_name}` |
| `add_server` | servers_write | `name`, `host`, `user`, `port`, `group`, `key_path` (agent authentication when omitted) |
| `update_server` | servers_write | `server_id`, `changes` {name, host, user, port, group, favorite, auto_reconnect, refresh_secs}; secrets cannot be changed |
| `remove_server` | servers_write | `server_id` |
| `connect`, `disconnect` | connections | `server_id` |
| `get_metrics` | metrics | `server_id`: last snapshot and derived values |
| `exec` | ssh_exec | `server_id`, `command`: destructive or privileged commands are refused |
| `sftp_list`, `sftp_read`, `sftp_write` | sftp | `server_id`, `path` (+ `max_bytes` / `text`) |
| `vault_get`, `vault_set`, `vault_delete`, `vault_list` | vault | `key`, `value`: your own encrypted store |
| `http_request` | network | `method` (GET or POST), `url`, `headers`, `body`, `timeout_secs`: `{status, body}`. https, or http to localhost and private addresses; error statuses are returned, not raised |
| `expose`, `call` | inter_plugin | expose a function / call another plugin's (delivered as event `call`) |

### The plugin vault

Each plugin gets a private encrypted store. A random master secret lives inside the Tersh vault; the key for your plugin is `HMAC-SHA256(master, "tersh/plugin-vault/v1/<plugin id>")` and the file is authenticated with your plugin id. You never handle keys: Tersh does the encryption. Another plugin cannot read or decrypt your data, and the file is useless without the Tersh vault. The vault must be unlocked (Ctrl+P, "Unlock vault"): otherwise requests fail with an explicit message. Uninstalling the plugin deletes its store.

### Events

`command` `{name, server_id, server_name}`, `sftp_action` `{name, server_id, path, file}`, `call`, and with the `events` permission: `server_connected`, `server_disconnected`, `alert`.

### Timeouts

Normal requests: 30 s. `ask_user` and `show_text` wait for the user (15 min). `http_request`: its `timeout_secs` plus a margin.

### Writing a plugin quickly

The `tersh-plugins` crate contains a small synchronous SDK (`sdk.rs`: `connect`, `call`, `ask`, `http`, `vault_*`, `next_event`) and 29 working examples. A manifest may carry a `usage = """..."""` text shown with key `u` in the Plugins screen.

## Built-in plugins

Tersh ships with 17 plugins, see [bundled-plugins.md](bundled-plugins.md). Their manifest uses `entry = "@self"` and `args = ["--plugin", "<id>"]`: the plugin runs inside the Tersh executable itself. `@self` is only accepted with exactly those arguments.

The `command` event carries the active server: `{"name":..., "server_id":..., "server_name":...}` (null when none is connected).

## Lifecycle

Plugins live in the `plugins` folder of the data directory. In the Plugins screen: Enter enables (you choose the permissions, sensitive ones are off by default) or disables, `x` uninstalls (refused if another plugin depends on it), `r` restarts. A plugin whose API range or dependencies do not match is shown as blocked and cannot start. Install from the catalog, or with `i` from a `.tar.gz` whose root holds `plugin.toml` and the entry point. See `examples/plugins/hello`.

## Isolation: what it does and does not give you

Separate process, cleared environment, working directory inside the plugin folder, permission gate on every request, size-limited messages, hello timeout. It is **not** an OS sandbox: a plugin is still a program running with your user rights. Only install plugins you trust. Unofficial repositories are flagged UNVERIFIED and need an explicit capital `Y`.

## Usage text and interface contributions

See [the plugin API guide](guide/10-plugin-api.md): the `usage` field is required, and API 1.1 adds `add_action`, `set_status`, `add_panel` on any screen, `ui_override` and `set_keybinding`. The `examples/plugins/hello` plugin shows an action with a key.
