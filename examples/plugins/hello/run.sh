#!/bin/sh
# Minimal Tersh plugin: JSON lines on stdin/stdout.
echo '{"id":1,"type":"hello","plugin":"hello","api":">=1.0.0,<2.0.0"}'
read -r _reply
echo '{"id":2,"type":"add_command","name":"say_hi","title":"Say hi"}'
while read -r line; do
  case "$line" in
    *'"name":"say_hi"'*) echo '{"id":3,"type":"notify","text":"Hello from a plugin!"}' ;;
  esac
done
