# syntax=docker/dockerfile:1.29.0@sha256:572cebbc2b15e6f84c077742952674889cb63cd5e9b80abdffcbe587b6f19183

# The console, as files for the program to have in it. They are the same for every processor, so they
# are built on the machine's own. The version in console/package.json.
FROM --platform=$BUILDPLATFORM oven/bun:1.4.5-slim@sha256:b780593f3e10918cbdaec3d5a08d52224b9198069a65eb47812085c2ec007643 AS console
WORKDIR /console
COPY console/package.json console/bun.lock ./
RUN bun install --frozen-lockfile
COPY console ./
# The console offers these, as they are, to whoever puts a front check before an app.
COPY docs/front-check /docs/front-check
RUN bun run build

# The version in rust-toolchain.toml.
FROM rust:1.95.0-slim-trixie@sha256:e14e87345b4d5964ddcc3491d27ee046a0f23820f340c3c1e24da6880141f7c0 AS build
WORKDIR /hallkeep
# How many compilers run at once, one for each thread when it is not said. A machine with 48 threads and
# 12 GB ran out of memory: `docker build --build-arg CARGO_BUILD_JOBS=8 .`
ARG CARGO_BUILD_JOBS

# What others wrote, which takes most of the time and changes seldom: our crates are empty here.
COPY Cargo.toml Cargo.lock ./
COPY --parents crates/*/Cargo.toml ./
RUN for crate in crates/*; do mkdir "$crate/src" && touch "$crate/src/lib.rs"; done \
    && echo 'fn main() {}' > crates/hallkeep/src/main.rs \
    && cargo build --release --locked --package hallkeep

COPY . .
COPY --from=console /console/dist console/dist
# A file keeps the time it had outside, which can be before that of the empty crates.
RUN find crates -name '*.rs' -exec touch {} + \
    && HALLKEEP_CONSOLE=required cargo build --release --locked --package hallkeep \
    && mkdir /key-ring

# No shell and no package manager. It brings the certificates that TLS to the database is checked
# with. The same Debian as above, for its C library.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
COPY --from=build /hallkeep/target/release/hallkeep /usr/local/bin/hallkeep
# A volume that is mounted here belongs to the same person as this folder.
COPY --from=build --chown=65532:65532 /key-ring /var/lib/hallkeep
USER 65532:65532
# What the C library keeps of memory that is free again (docs/numbers.md, "Memory"). One heap for all threads, not eight
# for each processor. What is longer than 1 MiB, as the 19 MB for a password, is outside of it and goes back at once,
# or it would leave holes in the heap that nothing else fits. In large pages, or a password takes longer.
ENV GLIBC_TUNABLES=glibc.malloc.arena_max=1:glibc.malloc.mmap_threshold=1048576:glibc.malloc.hugetlb=1
# In a container, 127.0.0.1 is the container itself.
ENV HALLKEEP_LISTEN=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["hallkeep"]
CMD ["serve"]
