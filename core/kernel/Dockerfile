# Build environment of the Winlux kernel (core/kernel/build.sh).
# Debian, on purpose: the kernel must build without an Ubuntu host (CORE-1.7,
# CORE-5.6). The base image is pinned by digest when the build is promoted
# from experimental (core/main) to the factory (phase 5).
FROM debian:trixie
ENV DEBIAN_FRONTEND=noninteractive LANG=C.UTF-8
RUN apt-get update -q && apt-get install -y -q --no-install-recommends \
  ca-certificates curl gnupg dirmngr xz-utils zstd cpio kmod rsync bc bison flex gawk \
  build-essential libssl-dev libelf-dev libdw-dev dwarves openssl python3 dpkg-dev debhelper fakeroot \
  && rm -rf /var/lib/apt/lists/*
RUN useradd -m -u 1001 build
USER build
WORKDIR /src
