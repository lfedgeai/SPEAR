# SPEARlet container image / SPEARlet 容器镜像

ARG RUST_VERSION=1.91
ARG DEBIAN_SUITE=trixie
ARG LLAMA_CPP_REF=master
ARG CMAKE_VERSION=4.2.3
ARG NODE_IMAGE=node:20-bookworm-slim
ARG RUST_IMAGE=rust:${RUST_VERSION}-bookworm
ARG DEBIAN_IMAGE=debian:${DEBIAN_SUITE}-slim
FROM ${NODE_IMAGE} AS node_runtime

FROM ${RUST_IMAGE} AS llama_builder
ARG LLAMA_CPP_REF
ARG CMAKE_VERSION
WORKDIR /work
RUN git clone --depth 1 --branch "v${CMAKE_VERSION}" https://github.com/Kitware/CMake.git /tmp/cmake-src \
  && cd /tmp/cmake-src \
  && ./bootstrap --prefix=/opt/cmake -- -DCMAKE_BUILD_TYPE=Release \
  && make -j "$(nproc)" \
  && make install \
  && ln -sf /opt/cmake/bin/cmake /usr/local/bin/cmake \
  && ln -sf /opt/cmake/bin/ctest /usr/local/bin/ctest \
  && ln -sf /opt/cmake/bin/cpack /usr/local/bin/cpack \
  && cmake --version | head -n 1 \
  && rm -rf /tmp/cmake-src
WORKDIR /work/llama.cpp
RUN set -e; \
  arch="$(uname -m)"; \
  extra=""; \
  if [ "$arch" = "aarch64" ] || [ "$arch" = "arm64" ]; then \
    extra="-DGGML_NATIVE=OFF -DGGML_CPU_ALL_VARIANTS=OFF -DGGML_CPU_ARM_ARCH=armv8.2-a+fp16+fp16fml+dotprod"; \
  fi; \
  git clone --depth 1 --branch "${LLAMA_CPP_REF}" https://github.com/ggml-org/llama.cpp . \
  && cmake -B build -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF $extra \
  && cmake --build build --config Release -j "$(nproc)" -t llama-server
FROM ${RUST_IMAGE} AS builder


WORKDIR /work

ARG USE_CARGO_MIRROR
ARG CARGO_MIRROR_REGISTRY
ARG CARGO_BUILD_JOBS
ARG CARGO_NET_RETRY
ARG CARGO_HTTP_TIMEOUT
ARG CARGO_BUILD_PROFILE
ARG WASM_BACKEND

ARG USE_CARGO_MIRROR=1
ARG CARGO_MIRROR_REGISTRY="sparse+https://rsproxy.cn/index/"
ARG CARGO_BUILD_JOBS=1
ARG CARGO_NET_RETRY=10
ARG CARGO_HTTP_TIMEOUT=600
ARG CARGO_BUILD_PROFILE=release
ARG CARGO_OUTPUT_DIR=release
ARG WASM_BACKEND=wasmedge
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}
ENV CARGO_NET_RETRY=${CARGO_NET_RETRY}
ENV CARGO_HTTP_TIMEOUT=${CARGO_HTTP_TIMEOUT}

RUN mkdir -p /usr/local/cargo \
  && if [ "${USE_CARGO_MIRROR}" = "1" ]; then \
    printf '%s\n' \
      '[source.crates-io]' \
      'replace-with = "mirror"' \
      '' \
      '[source.mirror]' \
      "registry = \"${CARGO_MIRROR_REGISTRY}\"" \
      '' \
      '[http]' \
      'multiplexing = false' \
      > /usr/local/cargo/config.toml; \
  else \
    printf '%s\n' \
      '[http]' \
      'multiplexing = false' \
      > /usr/local/cargo/config.toml; \
  fi

RUN set -e; \
  i=1; \
  while [ "$i" -le 5 ]; do \
    apt-get update -o Acquire::Retries=3 \
      && apt-get install -y --no-install-recommends ca-certificates clang libclang-dev \
      && rm -rf /var/lib/apt/lists/* \
      && break; \
    i=$((i+1)); \
    sleep 3; \
  done

COPY Cargo.toml Cargo.lock ./
COPY build.rs ./
COPY benches/ benches/
COPY proto/ proto/
COPY assets/ assets/
COPY src/ src/

# Local path dependencies (SDK crates) / 本地 path 依赖（SDK crates）
COPY sdk/rust/crates/spear-ssf/ sdk/rust/crates/spear-ssf/

RUN set -e; \
  cargo_feature_args=""; \
  case "${WASM_BACKEND}" in \
    wasmedge) cargo_feature_args="--no-default-features --features wasmedge,rocksdb" ;; \
    wasmi) cargo_feature_args="--no-default-features --features wasmi" ;; \
    *) echo "unsupported WASM_BACKEND: ${WASM_BACKEND}" >&2; exit 1 ;; \
  esac; \
  if [ "${CARGO_BUILD_PROFILE}" = "release" ]; then \
    cargo build --release --locked ${cargo_feature_args} --bin spearlet; \
  else \
    cargo build --profile "${CARGO_BUILD_PROFILE}" --locked ${cargo_feature_args} --bin spearlet; \
  fi; \
  mkdir -p /work/docker-runtime/usr/local/bin /work/docker-runtime/usr/local/lib; \
  cp "/work/target/${CARGO_OUTPUT_DIR}/spearlet" /work/docker-runtime/usr/local/bin/spearlet; \
  if [ "${WASM_BACKEND}" = "wasmedge" ]; then \
    cp -R /work/target/${CARGO_OUTPUT_DIR}/build/wasmedge-sys-*/out/standalone/WasmEdge-*/lib64/. /work/docker-runtime/usr/local/lib/; \
  fi

FROM ${DEBIAN_IMAGE} AS runtime

RUN set -e; \
  i=1; \
  while [ "$i" -le 5 ]; do \
    apt-get update -o Acquire::Retries=3 \
      && apt-get install -y --no-install-recommends ca-certificates libssl3 libstdc++6 libgomp1 \
      && rm -rf /var/lib/apt/lists/* \
      && break; \
    i=$((i+1)); \
    sleep 3; \
  done

ARG CARGO_OUTPUT_DIR=release
COPY --from=builder /work/docker-runtime/usr/local/ /usr/local/
COPY deploy/docker/entrypoints/spearlet.sh /entrypoint.sh

ENV LD_LIBRARY_PATH=/usr/local/lib

RUN mkdir -p /var/lib/spearlet /var/log/spearlet /var/lib/spear /var/lib/spear/local_models \
  && chown -R 10001:10001 /var/lib/spearlet /var/log/spearlet /var/lib/spear

RUN chmod +x /entrypoint.sh

USER 10001:10001

EXPOSE 50052 8081

ENTRYPOINT ["/entrypoint.sh"]

FROM runtime AS runtime_with_node
COPY --from=node_runtime /usr/local/bin/node /usr/local/bin/node
COPY --from=node_runtime /usr/local/lib/node_modules/ /usr/local/lib/node_modules/
USER 0
RUN ln -sf ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
  && ln -sf ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx
USER 10001:10001

FROM runtime_with_node AS runtime_with_node_and_llama
COPY --from=llama_builder /work/llama.cpp/build/bin/llama-server /usr/local/bin/llama-server
