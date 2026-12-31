FROM notfl3/cargo-apk
# installs the compiler from files downloaded beforehand; no network needed
RUN --mount=type=bind,target=/ctx \
    mkdir /tmp/rust && cd /tmp/rust \
    && for f in /ctx/*.tar.xz; do \
         tar -xf "$f" && "./$(basename "$f" .tar.xz)/install.sh" --prefix=/opt/rust --disable-ldconfig || exit 1; \
       done \
    && rm -rf /tmp/rust
ENV RUSTC=/opt/rust/bin/rustc
