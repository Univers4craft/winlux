# Build environment of the Winlux kernel (core/kernel/build.sh).
# Debian, on purpose: the kernel must build without an Ubuntu host (CORE-1.7,
# CORE-5.6). The base image is pinned by digest when the build is promoted
# from experimental (core/main) to the factory (phase 5).
FROM debian:trixie
ENV DEBIAN_FRONTEND=noninteractive LANG=C.UTF-8
RUN apt-get update -q && apt-get install -y -q --no-install-recommends \
  ca-certificates curl gnupg dirmngr xz-utils zstd cpio kmod rsync bc bison flex gawk \
  build-essential libssl-dev libelf-dev libdw-dev openssl python3 dpkg-dev debhelper fakeroot \
  cmake pkg-config zlib1g-dev bpftool \
  && rm -rf /var/lib/apt/lists/*
# pahole 1.31 instead of trixie's 1.30: the libbpf bundled with 1.30 does not
# dedup module BTF against vmlinux, so every module repeats task_struct and
# the rest and the modules end up twice as big (Forgejo #1156). The release
# tarball is pinned by SHA-256; it is the same file as Debian's
# dwarves_1.31.orig.tar.xz (sid, forky).
ARG PAHOLE_VERSION=1.31
ARG PAHOLE_SHA256=0a7f255ccacf8cc7f8cd119099eb327179b4b3c67cb015af646af6d0cb03054d
RUN set -eu; cd /tmp; \
  curl -fsSL --retry 3 -o dwarves.tar.xz https://fedorapeople.org/~acme/dwarves/dwarves-$PAHOLE_VERSION.tar.xz; \
  echo "$PAHOLE_SHA256  dwarves.tar.xz" | sha256sum -c -; \
  tar -xJf dwarves.tar.xz; cd dwarves-$PAHOLE_VERSION; \
  cmake -S . -B build -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr/local -D__LIB=lib >/dev/null; \
  cmake --build build -j"$(nproc)" >/dev/null; cmake --install build >/dev/null; ldconfig; \
  cd /; rm -rf /tmp/dwarves*; pahole --version | grep -qx "v$PAHOLE_VERSION"
RUN useradd -m -u 1001 build
USER build
WORKDIR /src
