# laicai as a container: one static-ish binary on a base image with no
# shell, run as nobody in particular.
#
#   docker build -t laicai .
#   docker run --rm -p 127.0.0.1:7878:7878 -v laicai:/var/lib/laicai \
#     --env-file laicai.env laicai
#
# laicai.env holds LAICAI_ISSUER_PUBLIC (from `laicai issuer-key`),
# LAICAI_NOTARY_SEED and LAICAI_PSEUDONYM_SEED. The seed that signs
# capabilities stays out of it, and laicai will not start with it. The
# server speaks plain HTTP; TLS belongs to whatever you put in front of it.
#
# As it stands this serves the fictional demo office. For your own, mount
# its file and repeat the command below with `--office <file>` added.

FROM rust:1.100.1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p laicai \
 && mkdir /state

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /src/target/release/laicai /usr/local/bin/laicai
# An empty directory owned by the user the image runs as, so that a fresh
# volume mounted here is writable.
COPY --from=build --chown=nonroot:nonroot /state /var/lib/laicai
VOLUME /var/lib/laicai
EXPOSE 7878
ENTRYPOINT ["/usr/local/bin/laicai"]
CMD ["serve", "--listen", "0.0.0.0:7878", "--behind-proxy", \
     "--archive", "/var/lib/laicai/answers.log", \
     "--journal", "/var/lib/laicai/books.journal"]
