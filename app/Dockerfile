# syntax=docker/dockerfile:1
#
# Two stages: build with the full Rust toolchain, then copy only the binary
# into a minimal runtime image. Build from the repo root with `make build`.
#
# Both stages use Debian 13 (trixie), so the binary is linked against the
# same glibc version it runs with.

# ---- build stage ------------------------------------------------------------
FROM rust:1.100-slim-trixie AS build
WORKDIR /src

# 1. Dependencies first. Docker caches each step and reuses it until its inputs
#    change. Building the dependencies against placeholder sources means that
#    editing our own code doesn't recompile all the crates (minutes → seconds).
COPY Cargo.toml Cargo.lock ./
RUN mkdir src \
 && echo 'fn main() {}' > src/main.rs \
 && touch src/lib.rs \
 && cargo build --release --locked \
 && rm -rf src

# 2. Our code. `touch` makes sure cargo rebuilds it rather than reusing the
#    placeholder build from step 1. The SQL migrations are compiled into the
#    binary (sqlx::migrate!), so they're needed here, with build.rs.
COPY build.rs ./
COPY migrations ./migrations
COPY src ./src
RUN touch src/main.rs src/lib.rs \
 && cargo build --release --locked

# ---- runtime stage ----------------------------------------------------------
# distroless/cc: glibc, CA certificates and timezone data, and nothing else:
# no shell, no package manager, so far fewer packages to patch or exploit.
# The :nonroot variant runs as UID 65532, as Pod Security "restricted" requires.
FROM gcr.io/distroless/cc-debian13:nonroot

COPY --from=build /src/target/release/payments-api /payments-api

EXPOSE 8080

# Exec form, so the binary is PID 1 and receives SIGTERM directly.
# (Distroless has no shell, so the shell form couldn't work anyway.)
ENTRYPOINT ["/payments-api"]
