# Image de CI Winlux pour le Forgejo local (conteneur 302) : mêmes paquets
# que .github/workflows/ci.yml (ubuntu-latest). Utilisée par .github/workflows/tests-302.yml.
FROM ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive LANG=C.UTF-8
RUN apt-get update -q && apt-get install -y -q --no-install-recommends \
  ca-certificates curl git build-essential sudo python3 python3-pip file xz-utils zstd unzip \
  autoconf automake autopoint binfmt-support busybox-static clang dbus fdisk ffmpeg \
  gcc-mingw-w64-i686 gcc-mingw-w64-x86-64 g++-mingw-w64-i686 g++-mingw-w64-x86-64 \
  gettext gir1.2-gtk-3.0 glslang-tools gnome-keyring grub-common libasound2t64 libcairo2 libfaad2 \
  libgl1-mesa-dri libglib2.0-bin libmpg123-0 libsecret-tools libtool libx11-6 libxft2 libxtst6 lld llvm \
  msitools nsis openbox pkg-config python3-gi python3-gi-cairo python3-tk shared-mime-info \
  squashfs-tools wixl wmctrl x11-utils x11-apps xauth xdg-utils xdotool xvfb imagemagick \
  libglib2.0-dev libxml2-dev libpango1.0-dev libx11-dev libxft-dev libxrandr-dev libxinerama-dev \
  libxcursor-dev libstartup-notification0-dev libsm-dev libxext-dev libimlib2-dev librsvg2-dev libxi-dev \
  libasound2-dev libudev-dev libxtst-dev samba smbclient \
  && rm -rf /var/lib/apt/lists/*
# Runtime .NET 10 pour scripts/test-bcl.sh (la CI GitHub l'installe par apt).
RUN curl -sSfL https://dot.net/v1/dotnet-install.sh -o /tmp/di.sh && bash /tmp/di.sh --runtime dotnet --channel 10.0 --install-dir /opt/dotnet \
  && ln -s /opt/dotnet/dotnet /usr/local/bin/dotnet && rm /tmp/di.sh
RUN useradd -m -u 1001 ci && echo 'ci ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/ci
USER ci
ENV PATH=/home/ci/.cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable \
  && rustup target add x86_64-pc-windows-msvc i686-pc-windows-msvc
WORKDIR /src
