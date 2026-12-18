# Companion web app behind TLS

The companion HTTP server of `lumen companion` and `lumen serve` speaks plain HTTP only. It deliberately ships no TLS library: a reverse proxy or `tailscale serve` terminates TLS, renews certificates, and is what a phone on the network should talk to. This page explains how to place the proxy and what Lumen changes behind it.

## Why use a proxy

- The device token and every approval cross the network. Plain HTTP on a reachable address is refused unless you pass `--insecure-http`.
- A phone installs the app and registers its service worker only from a secure context (HTTPS or `localhost`).

## What Lumen does

| Setting | Effect |
| --- | --- |
| `lumen companion --tls-proxy` | Marks every device cookie `Secure`. Set once when TLS ends at the proxy |
| `X-Forwarded-Proto: https` on a request | Adds `Secure` to that request's cookie regardless of the flag. A client can forge the header, but the only effect is a stricter cookie |
| Always | `HttpOnly` (scripts never see the token), `SameSite=Strict` (never sent from another site), `Path=/`, no `Domain` (host-only), `Max-Age` 30 days |

`Secure` cookies travel over HTTPS only (some browsers also accept `http://localhost`, not all). Opening the proxied app through its plain HTTP address makes pairing appear to work and leaves the next request unauthenticated. Use the HTTPS address.

`--tls-proxy` does not lift the plain-HTTP rule: a proxy on another machine reaches the listener in clear. Keep the listener on loopback (default `127.0.0.1:7341`) and run the proxy on the same machine.

## Two proxy requirements

1. Keep the `Host` header. The CSRF check compares POST `Origin` with `Host`. A proxy that rewrites `Host` to `127.0.0.1:7341` makes every reply and approval fail with `403 cross-origin request denied`.
2. Forward the scheme with `X-Forwarded-Proto`, or start the companion with `--tls-proxy`.

Events (`/api/events`) are short responses the browser re-requests every 2 s (`retry: 2000`) with `Last-Event-ID`, so no proxy buffering or long read timeout is needed.

## Caddy

```caddyfile
lumen.test {
    reverse_proxy 127.0.0.1:7341
}
```

```sh
lumen companion --tls-proxy
```

Caddy keeps `Host` and sets `X-Forwarded-Proto`. For a non-public name, use `tls internal` in the site block and install Caddy's root certificate on the phone.

## nginx

`proxy_pass` rewrites `Host` unless told not to.

```nginx
server {
    listen 443 ssl;
    server_name lumen.test;
    ssl_certificate     /etc/ssl/lumen.test.pem;
    ssl_certificate_key /etc/ssl/lumen.test.key;

    location / {
        proxy_pass http://127.0.0.1:7341;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

## Tailscale

```sh
tailscale serve --bg 7341
lumen companion --tls-proxy
```

Only devices in the tailnet can reach it, with a certificate for `<machine>.<tailnet>.ts.net`. Open `https://<machine>.<tailnet>.ts.net/pair` on the phone with the pairing code printed by the command.

## Verify

```sh
curl -si -X POST https://lumen.test/api/pair \
  -H 'Accept: application/json' -d 'code=<code>&name=check' | grep -i '^set-cookie'
```

The line must contain `HttpOnly; Secure; SameSite=Strict; Path=/`. Without `Secure`, the proxy is not forwarding `X-Forwarded-Proto` and `--tls-proxy` was not given.
