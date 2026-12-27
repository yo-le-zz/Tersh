# Plugins: how to use them

## Enable

  1. Press F6 (Plugins). Built-in plugins are listed, disabled.
  2. Press A to enable all built-in plugins (you confirm the permissions), or Enter on one to choose its permissions one by one. Sensitive permissions (run commands, SFTP, change servers, network) are off by default in the one-by-one dialog.
  3. Press u on a plugin for plain-language instructions.

## Use

Most plugins add entries to the command palette (Ctrl+P). Type a word, pick "Plugin <name>: <command>". Plugins that look at a server use the active one (the last one you selected while connected). Results open in a window: press any key to close it.

Some plugins add tools to the Admin shell (Ctrl+T there), actions to SFTP (key a), a panel at the bottom of the Dashboard, or views in their details.

## Built-in plugins

Diagnostics (logs, services, processes, memory, Docker, disks, network, updates, certificates, hardware, users, SSH keys, time sync), a security audit, SFTP tools, fleet summary and export, snippets and server notes (stored encrypted), fleet-wide commands, port and web checks, SSH config export, theme tools, and the AI chat.

## Safety

Plugins are separate programs. Every request is checked against the permissions you granted; destructive commands from plugins are refused. They are not sandboxed by the OS: install only plugins you trust. Third-party plugins from unofficial repositories show a red UNVERIFIED warning.

F10 (or `.`) lists the plugin actions of the current screen, F9 shows the views published by plugins, and plugin keys can be changed in Settings (F8).
