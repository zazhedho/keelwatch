# syntax=docker/dockerfile:1

FROM node:26.15.1-slim AS web-builder

WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci --ignore-scripts
COPY web/ ./
RUN npm run build

FROM rust:1.101-slim-trixie AS builder

WORKDIR /app
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked -p server \
    && cp target/release/server /server

FROM debian:trixie-slim

RUN useradd --system --no-create-home --uid 10001 app
WORKDIR /app
COPY --from=builder /server ./server
COPY --from=web-builder /web/dist ./web

USER app

# The binary listens on 127.0.0.1 by default, which nothing outside the container can reach.
ENV HOST=0.0.0.0
ENV WEB_DIR=/app/web
EXPOSE 8090

ENTRYPOINT ["/app/server"]
