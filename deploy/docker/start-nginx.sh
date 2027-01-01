#!/bin/sh
set -eu
cat > /etc/nginx/conf.d/default.conf <<'CONFIG'
upstream lorebay_backend {
    zone lorebay_backend 64k;
    resolver 127.0.0.11 valid=5s ipv6=off;
    server lorebayd:8080 resolve;
}

server {
    listen 443 ssl default_server;
    listen [::]:443 ssl default_server;
    access_log off;
    ssl_reject_handshake on;
}
CONFIG
sed -e "s/@DOMAIN@/$DOMAIN/g" \
    -e 's|@TLS@|/etc/nginx/lorebay-tls|g' \
    -e 's/@UPSTREAM@/lorebay_backend/g' \
    -e 's|@ACCESS_LOG@|access_log /var/log/nginx/access.log lorebay_redacted if=$lorebay_access_log;|g' \
    -e 's/@CONNECTION_LIMIT@//g' \
    /etc/lorebay/nginx.conf.in >> /etc/nginx/conf.d/default.conf
if [ -d /var/www/acme ]; then
cat >> /etc/nginx/conf.d/default.conf <<'CONFIG'
server {
    listen 80;
    listen [::]:80;
    access_log off;

    location ^~ /.well-known/acme-challenge/ {
        root /var/www/acme;
    }

    location / {
        return 404;
    }
}
CONFIG
fi
exec nginx -g 'daemon off;'
