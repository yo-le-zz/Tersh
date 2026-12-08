# Plugins and API (API version 1.0.0)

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

Plugin to host: `{"id":N,"type":"...", ...}`. Host reply: `{"id":N,"type":"ok","data":...}` or `{"id":N,"type":"error","message":"..."}`. Events use `id` 0: `{"id":0,"type":"event","name":"...","data":...}`.

The first message must be `hello` (`{"id":1,"type":"hello","plugin":"<id>","api":"<range>"}`), answered within 5 s or the plugin is stopped.

| Request `type` | Permission | Effect |
|---|---|---|
| `add_command` `{name,title}` | ui | entry in the command palette (Ctrl+P); invoking it sends event `command` |
| `add_view` `{view,title,text,series}` | ui | view and optional graph in the plugin details |
| `add_panel` `{panel,title,text}` | ui | line shown at the bottom of the Dashboard |
| `add_sftp_action` `{name,title}` | ui | SFTP palette entry; event `sftp_action` with server, folder and file |
| `add_admin_tool` `{name,title,command}` | ui | command proposed in the Admin shell (Ctrl+T); you still confirm each run |
| `set_theme` `{name}` | ui | change the theme |
| `notify` `{text}` | ui | in-app (and system) notification |
| `list_themes` | ui | names of the available themes and the current one |
| `show_text` `{title,text}` | ui | opens a text dialog (ignored while another dialog is open) |
| `list_servers` | servers_read | id, name, host, port, group, connected (never secrets) |
| `get_metrics` `{server_id}` | metrics | last snapshot and derived values |
| `exec` `{server_id,command}` | ssh_exec (sensitive) | runs a command; destructive or privileged commands are refused |
| `sftp_list` `{server_id,path}` | sftp (sensitive) | lists a remote folder |
| `expose` `{name}` / `call` `{plugin,name,args}` | inter_plugin | expose a function; callers reach it as event `call` |

Events delivered with the `events` permission: `server_connected`, `server_disconnected`, `alert`.

## Built-in plugins

Tersh ships with 17 plugins, see [bundled-plugins.md](bundled-plugins.md). Their manifest uses `entry = "@self"` and `args = ["--plugin", "<id>"]`: the plugin runs inside the Tersh executable itself. `@self` is only accepted with exactly those arguments.

The `command` event carries the active server: `{"name":..., "server_id":..., "server_name":...}` (null when none is connected).

## Lifecycle

Plugins live in the `plugins` folder of the data directory. In the Plugins screen: Enter enables (you choose the permissions, sensitive ones are off by default) or disables, `x` uninstalls (refused if another plugin depends on it), `r` restarts. A plugin whose API range or dependencies do not match is shown as blocked and cannot start. Install from the catalog, or with `i` from a `.tar.gz` whose root holds `plugin.toml` and the entry point. See `examples/plugins/hello`.

## Isolation: what it does and does not give you

Separate process, cleared environment, working directory inside the plugin folder, permission gate on every request, size-limited messages, hello timeout. It is **not** an OS sandbox: a plugin is still a program running with your user rights. Only install plugins you trust. Unofficial repositories are flagged UNVERIFIED and need an explicit capital `Y`.
