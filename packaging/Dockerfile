# The computer on which packaging/release.sh makes a release: always the same system, compilers and tools, so that the
# same commit gives the same files. release.sh builds and starts it by itself when there is Docker.
FROM ubuntu:24.04@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09
RUN apt-get update -q && apt-get install -q -y --no-install-recommends ca-certificates \
 && echo 'APT::Snapshot "20261227T000000Z";' > /etc/apt/apt.conf.d/50snapshot
COPY computer.sh tools.py rust-version /packaging/
RUN /packaging/computer.sh && rm -rf /var/lib/apt/lists/*
# The clean systems in which the Linux packages are tried
COPY --from=debian:12@sha256:b67460dbc208490b4a9bc304fbf64bdbba683ac535343686e2fe5639eeffd9e6 / /rooms/debian-12
COPY --from=ubuntu:22.04@sha256:f8094bc50f643efc04935a4bc01e4050c7e117cfaefc6653c8215aa876f7762f / /rooms/ubuntu-22.04
COPY --from=ubuntu:20.04@sha256:8feb4d8ca5354def3d8fce243717141ce31e2c428701f6682bd2fafe15388214 / /rooms/ubuntu-20.04
ENV ROOMS=/rooms
RUN useradd --create-home trunk
USER trunk
WORKDIR /home/trunk
ENV PATH=/home/trunk/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
RUN curl -sSfo rustup-init https://static.rust-lang.org/rustup/archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init \
 && echo "dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13  rustup-init" | sha256sum -c \
 && chmod +x rustup-init && ./rustup-init -y --profile minimal -c clippy,rustfmt --default-toolchain "$(cat /packaging/rust-version)" \
    -t x86_64-pc-windows-gnu,aarch64-apple-darwin && rm rustup-init \
 && python3 /packaging/tools.py
