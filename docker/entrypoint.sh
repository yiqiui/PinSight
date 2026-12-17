#!/bin/sh
# Entrypoint for the PinSight MCP container.
#
# The server binds 127.0.0.1 inside the container, so a published port from the
# host reaches it through the container's own loopback: `-p 127.0.0.1:8712:8712`
# works, and nothing is exposed to the network beyond that.
set -e

# First run: seed a config with a sane save folder so `mcp-http` has somewhere
# to write. A config that already exists (the volume is persisted) is left
# alone — that is where the user's AI key lives.
CFG_DIR="${PINSIGHT_CONFIG_DIR:-/root/.config/PinSight}"
mkdir -p "$CFG_DIR" /data/shots
if [ ! -f "$CFG_DIR/config.json" ]; then
  cat > "$CFG_DIR/config.json" <<'JSON'
{
  "save_dir": "/data/shots",
  "mcp_http_enabled": true,
  "mcp_http_port": 8712
}
JSON
fi

exec pinsight "$@"
