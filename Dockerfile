# syntax=docker/dockerfile:1.29.0@sha256:572cebbc2b15e6f84c077742952674889cb63cd5e9b80abdffcbe587b6f19183

# The version in rust-toolchain.toml.
FROM rust:1.95.0-slim-trixie@sha256:e14e87345b4d5964ddcc3491d27ee046a0f23820f340c3c1e24da6880141f7c0 AS build
WORKDIR /hallkeep

# What others wrote, which takes most of the time and changes seldom: our crates are empty here.
COPY Cargo.toml Cargo.lock ./
COPY --parents crates/*/Cargo.toml ./
RUN for crate in crates/*; do mkdir "$crate/src" && touch "$crate/src/lib.rs"; done \
    && echo 'fn main() {}' > crates/hallkeep/src/main.rs \
    && cargo build --release --locked --package hallkeep

COPY . .
# A file keeps the time it had outside, which can be before that of the empty crates.
RUN find crates -name '*.rs' -exec touch {} + \
    && cargo build --release --locked --package hallkeep \
    && mkdir /key-ring

# No shell and no package manager. It brings the certificates that TLS to the database is checked
# with. The same Debian as above, for its C library.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
COPY --from=build /hallkeep/target/release/hallkeep /usr/local/bin/hallkeep
# A volume that is mounted here belongs to the same person as this folder.
COPY --from=build --chown=65532:65532 /key-ring /var/lib/hallkeep
USER 65532:65532
# In a container, 127.0.0.1 is the container itself.
ENV HALLKEEP_LISTEN=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["hallkeep"]
CMD ["serve"]
