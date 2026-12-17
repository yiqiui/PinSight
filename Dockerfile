# PinSight — headless MCP server image.
#
# Why this image is the MCP server and not the GUI: PinSight's main path is
# desktop-only by design (screen capture, pins, recording, global hotkeys, a
# tray icon). None of that exists inside a container, so shipping a "web GUI"
# would be a different product wearing the same name — and the whole point of
# the app is that it is native, with no WebView. What *does* work without a
# window, and works well, is the MCP server plus the offline OCR engine and the
# vision-model client: `pinsight mcp-http` serves OCR, AI analysis and long
# capture over JSON-RPC with no display server at all.
#
# Build:
#   docker build -t pinsight-mcp .
# Run:
#   docker run -d --name pinsight-mcp \
#     -p 127.0.0.1:8712:8712 \
#     -v pinsight-config:/root/.config/PinSight \
#     -v pinsight-shots:/data/shots \
#     pinsight-mcp
#
# Then point any MCP client at http://127.0.0.1:8712/mcp (streamable HTTP).

# ---- build stage --------------------------------------------------------
# rust:bookworm matches the toolchain CI uses; the packages are the ones the
# Linux build links against (see .cnb.yml's `.ci-deps`), minus the GUI-only
# ones: the headless server never opens a window, so GTK, Wayland, the tray
# and the capture stack are not needed at run time.
FROM rust:1-bookworm AS build

RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends \
      gcc libclang-dev libssl-dev pkg-config libtesseract-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src
# Cargo.toml/Cargo.lock first so the dependency layer is cached.
COPY Cargo.toml Cargo.lock ./
COPY build.rs ./
COPY assets/ assets/
# A throwaway main lets `cargo build` warm the dependency cache before the real
# sources are copied in.
RUN mkdir -p src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release \
    && rm -rf src target/release/pinsight target/release/deps/pinsight*

COPY src/ src/
RUN cargo build --release && strip target/release/pinsight

# ---- runtime stage ------------------------------------------------------
FROM debian:bookworm-slim

# Tesseract runtime plus the language packs the offline OCR path needs. The
# English pack is required; the others are small and make the default useful
# for a non-English screenshot.
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends \
      ca-certificates libtesseract5 tesseract-ocr \
      tesseract-ocr-eng tesseract-ocr-chi-sim tesseract-ocr-jpn \
    && rm -rf /var/lib/apt/lists/* \
    && (fc-cache -f >/dev/null 2>&1 || true)

COPY --from=build /src/target/release/pinsight /usr/local/bin/pinsight

# Config lives on a volume so the AI settings and the save folder survive a
# container rebuild. PINSIGHT_CONFIG_DIR is the app's own override (see
# config.rs `custom_root`).
ENV PINSIGHT_CONFIG_DIR=/root/.config/PinSight
RUN mkdir -p /root/.config/PinSight /data/shots

COPY docker/entrypoint.sh /usr/local/bin/pinsight-entrypoint
RUN chmod +x /usr/local/bin/pinsight-entrypoint

# The MCP HTTP listener binds 127.0.0.1 by design; inside a container that is
# only reachable from the container itself. The entrypoint starts the server
# and the container publishes the port — the listener stays loopback-only, and
# reaching it from the host is an explicit `-p 127.0.0.1:8712:8712`.
EXPOSE 8712

HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
  CMD /usr/local/bin/pinsight healthcheck || exit 1

ENTRYPOINT ["/usr/local/bin/pinsight-entrypoint"]
CMD ["mcp-http", "--port", "8712"]
