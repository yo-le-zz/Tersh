# Plugin API for developers

A plugin is a program that talks JSON lines on stdin/stdout. First send hello, then requests; every request is checked against the permissions the user granted.

  {"id":1,"type":"hello","plugin":"my-plugin","api":">=1.0.0,<2.0.0"}

## Permissions

  ui, metrics, servers_read, ssh_exec*, sftp*, events, inter_plugin, servers_write*, connections*, config, themes, vault, network*      (* sensitive)

## Requests (type : permission)

  UI          add_command, add_view, add_panel, add_sftp_action, add_admin_tool, notify, goto, list_themes, set_theme, ask_user, show_text : ui
              ask_user {title, default, secret} returns {text} (null if cancelled); show_text returns when the user closes the window.
  Themes      get_theme, preview_theme {colors|null} (live), save_theme {name, colors} : themes
  Settings    get_config, set_config {key, value} : config   (theme, mouse, notifications, system_notifications, graph_history_points, list_split_pct)
  Servers     list_servers, active_server : servers_read ; add_server, update_server, remove_server : servers_write
  Connections connect, disconnect : connections
  Commands    exec {server_id, command} : ssh_exec (destructive commands refused)
  Files       sftp_list, sftp_read, sftp_write : sftp
  Metrics     get_metrics : metrics
  Vault       vault_get, vault_set, vault_delete, vault_list : vault. Your own encrypted store: its key is derived from the Tersh vault and your plugin id, so no other plugin can read it.
  Network     http_request {method GET|POST, url, headers, body, timeout_secs} : network. https, or http to localhost and private addresses.
  Plugins     expose, call : inter_plugin

## Events you receive

  command {name, server_id, server_name} · sftp_action {name, server_id, path, file} · server_connected · server_disconnected · alert (with the events permission) · call.

The full reference with examples is docs/plugins.md; the built-in plugins in crates/tersh-plugins are small, readable examples (a tiny Rust SDK is in sdk.rs).
