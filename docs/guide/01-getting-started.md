# Getting started with Tersh

Tersh is a terminal control center for your servers. Everything is on screen: servers, live monitoring, files, a shell, administration tools and plugins.

## The screens (F1 to F8)

  F1 Servers    your list of servers. Start here.
  F2 Dashboard  live monitoring of the servers you are connected to.
  F3 SFTP       file explorer of a connected server.
  F4 Terminal   a real shell on a connected server.
  F5 Admin      services, processes, logs, Docker, users, packages...
  F6 Plugins    extra features, plus an online catalog.
  F7 Themes     55 themes and a theme maker with live preview.
  F8 Settings   every setting, key bindings, repositories.

## Your first connection

  1. In Servers (F1) press `a` to add a server, or `i` to import ~/.ssh/config.
  2. Choose how to authenticate (the wizard explains each choice).
  3. Select the server and press Enter. The first time, check the fingerprint shown and press `y`.
  4. You land on the Dashboard. Press `s` there to disconnect.

## The two keys to remember

  Ctrl+P   the command palette: search anything (servers, screens, plugin commands, documentation).
  ?        help for the screen you are on.

## Reading this documentation

Press Ctrl+P, type "docs" and pick a topic (entries start with "Docs:"). Everything here is also in the docs/ folder of the project.
