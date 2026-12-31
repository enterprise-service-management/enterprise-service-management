#!/bin/sh
# Starts PostgreSQL with TLS. Podman mounts secrets as root, and PostgreSQL wants to own its key.
set -eu
install -d -o postgres -g postgres -m 700 /var/run/postgresql/tls
install -o postgres -g postgres -m 600 /run/secrets/db_tls_key /var/run/postgresql/tls/server.key
install -o postgres -g postgres -m 644 /run/secrets/db_tls_cert /var/run/postgresql/tls/server.crt
exec docker-entrypoint.sh postgres -c ssl=on \
    -c ssl_cert_file=/var/run/postgresql/tls/server.crt -c ssl_key_file=/var/run/postgresql/tls/server.key
