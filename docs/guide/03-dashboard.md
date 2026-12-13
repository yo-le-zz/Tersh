# Dashboard and monitoring

Connect to one or more servers; the Dashboard (F2) opens.

## What you see

  Overview table  one line per server: CPU, RAM and disk bars, load, network speed, uptime. A warning sign means an alert is active.
  Detail          for the selected server: gauges, key figures, and charts of CPU, RAM and network over time.

A value shown as "n/a" means the server cannot provide it. Tersh never invents a metric.

## Keys

  Up/Down choose a server · + / - change the refresh interval · c comparison matrix of all servers · s disconnect
  x extended view (only with the Tersh agent installed): per core usage, top processes, disks, network interfaces, temperatures, GPU.

## Alerts

Thresholds (CPU, memory, disk, temperature) are in Settings. When one is crossed you get a notification, and a system notification if you enabled them.

## Better statistics

Install the Tersh agent on a server (Admin > Agent tab) for per-process and per-core data, a persistent history and cheaper polling. See "Tersh agent and discovery".
