# Companion web app over TLS

The companion server of `lumen companion` and `lumen serve` (`crates/lumen-companion`) serves the mobile PWA. A phone installs the app and registers its service worker only from a secure context: HTTPS or loopback. A non-loopback bind therefore uses built-in HTTPS with a local certificate authority by default. Loopback stays plain HTTP because `127.0.0.1` and `localhost` are already secure contexts. Reverse proxies and `tailscale serve` still work through `--tls-proxy`.

## Listener modes

| Situation | Mode | URL scheme | Cookie |
| --- | --- | --- | --- |
| `127.0.0.1:7341` (default) | plain HTTP on loopback | `http` | `HttpOnly; SameSite=Strict; Path=/` |
| `0.0.0.0:7341` or a LAN IP | built-in HTTPS, local CA | `https` | adds `Secure` |
| any bind with `--insecure-http` | plain HTTP, explicit opt-in | `http` | no `Secure`; startup prints a warning |
| loopback with `--tls-proxy` | plain HTTP behind an HTTPS proxy | proxy URL is `https` | adds `Secure` |

`--tls-proxy` only makes sense on loopback. A network bind with `--tls-proxy` without `--insecure-http` is refused because the proxy would reach the listener in clear.

## Local certificate authority

When HTTPS runs, the server keeps its material under `<data dir>/companion-tls/`, all files `0600` in a `0700` directory written atomically:

| File | Contents |
| --- | --- |
| `ca.pem` | Local CA certificate (`Lumen Companion Local CA`, CA:TRUE, valid 10 years) |
| `ca-key.pem` | CA private key (PKCS #8 PEM, never served) |
| `cert.pem` | Leaf certificate (ECDSA P-256, valid 397 days) |
| `key.pem` | Leaf private key (PKCS #8 PEM, never served) |
| `meta.json` | Host list, leaf fingerprint, CA fingerprint, validity timestamps |

The leaf covers `localhost`, `127.0.0.1`, `::1`, `lumen.local`, the concrete bind IP or the routed LAN IPv4, and the system hostname when available. The CA stays stable so the phone installs the profile once. The leaf is reissued with the same CA when:

- it is past expiry or inside the 30-day renewal window;
- a required host is missing from `meta.json` (such as after the LAN IP changes);
- the leaf or its key is missing, unreadable or corrupt.

A corrupt or missing CA regenerates the CA and the leaf; the fingerprint changes and the phone needs the new profile.

`GET /api/tls` reports the active mode, leaf fingerprint (SHA-256 hex), CA fingerprint, CA download path and leaf expiry. `GET /tls/ca.pem` serves the CA certificate as `application/x-x509-ca-cert` (only in built-in HTTPS mode; `404` otherwise).

## Fingerprint pinning

The pairing QR code encodes `https://<host>:<port>/pair?fp=<leaf-sha256>#k=<one-time secret>`. The secret pairs the phone without typing. It follows `#`, so the browser never sends it in a request URL, and the pair page removes it from the address bar and history before it loads anything else. It works once, for 10 minutes; whoever scans first is paired, so do not share a picture of the code. The pair page reads `fp`, fetches `/api/tls`, and compares the values before enabling the form:

- match: shows `Certificate verified` and the SHA-256;
- mismatch: shows an error naming both fingerprints and disables pairing;
- no `fp`: shows the fingerprint and a link to `/tls/ca.pem`.

The QR is generated in **Settings → Mobile**; the pane also shows the connection security mode, the grouped fingerprint and the CA address while the server runs. `lumen companion` and `lumen serve` print the fingerprint and CA URL at startup.

Browsers do not expose the peer certificate to page scripts, so trusting the CA profile is what removes the browser warning; the fingerprint check catches a certificate substituted before the phone trusts the profile or after a CA regeneration.

## Installing the CA on the phone

1. Start the companion with network access from **Settings → Mobile → Local network**, or run `lumen companion --bind 0.0.0.0:7341`.
2. Open the printed CA URL (`https://<host>:7341/tls/ca.pem`) in the phone browser. Accept the certificate warning once so the download loads.
3. Install the profile:
   - **iOS**: open the downloaded profile, then Settings → Profile Downloaded → Install, and enable full trust under Settings → General → About → Certificate Trust Settings.
   - **Android**: open the download, name the CA and install it as a CA certificate (user trust store).
4. Scan the QR code again. The page loads without a warning; the fingerprint in the URL is verified against `/api/tls`.

Prefer installing the profile over typing the CA URL: the profile is the trust anchor, the QR is the identity check.

## Reverse proxy and Tailscale

Keep `--tls-proxy` when another process terminates TLS, such as Caddy, nginx or `tailscale serve`. The listener stays on loopback plain HTTP; cookies gain `Secure`.

Two proxy requirements:

1. Keep the `Host` header. The CSRF check compares POST `Origin` with `Host`. A proxy that rewrites `Host` to `127.0.0.1:7341` makes every reply and approval fail with `403 cross-origin request denied`.
2. Forward the scheme with `X-Forwarded-Proto`, or start the companion with `--tls-proxy`.

Events (`/api/events`) are short responses the browser re-requests every 2 s (`retry: 2000`) with `Last-Event-ID`, so no proxy buffering or long read timeout is needed.

### Caddy

```caddyfile
lumen.test {
    reverse_proxy 127.0.0.1:7341
}
```

```sh
lumen companion --tls-proxy
```

Caddy keeps `Host` and sets `X-Forwarded-Proto`. For a non-public name, use `tls internal` in the site block and install Caddy's root certificate on the phone.

### nginx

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

### Tailscale

Two flows give the companion a publicly trusted certificate on the MagicDNS name, so a phone needs
no local CA profile. Lumen detects the `tailscale` CLI and reads `tailscale status --json`
(`BackendState`, `Self.DNSName`, `CertDomains`, `CurrentTailnet.MagicDNSSuffix`). Nothing is
bundled: without the CLI the local CA path above is unchanged.

**`tailscale serve` (recommended, certificates renewed by tailscaled).** tailscaled terminates HTTPS
on 443 and proxies to the loopback companion, which keeps `--tls-proxy` cookies:

```sh
lumen companion --tailscale            # runs tailscale serve --bg 7341, then serves on 127.0.0.1
tailscale serve --bg 7341              # manual equivalent
lumen companion --tls-proxy
```

**`tailscale cert` (direct TLS, no proxy; certificates are not renewed automatically).**
`tailscale cert --cert-file ... --key-file ... <name>` writes a certificate into
`<data dir>/companion-tailscale/cert.pem` and `key.pem` (`0600`, `0700` directory). While both
files exist and the listener is non-loopback without `--tls-proxy`/`--insecure-http`, the companion
serves that certificate directly instead of the local CA:

```sh
lumen companion --tailscale-cert       # fetches the certificate, binds 0.0.0.0:7341, serves HTTPS
```

Before either flow, Lumen names the first missing step (signed out, approval, MagicDNS, HTTPS
certificates, a port 443 that serves something else); it never replaces a Serve configuration it did
not make. Behind Serve, a proxied request must carry the owner's `Tailscale-User-Login` unless the
whole tailnet was allowed, and a request marked `Tailscale-Funnel-Request` reaches only signed
webhooks. The check needs a loopback listener; see [Tailscale](../guide/tailscale.md#who-can-open-the-phone-app).

The Settings → Mobile pane offers the same flows: **Tailscale** shows the detected name, **Serve on
tailnet** / **Stop serving**, **Get certificate** / **Remove certificate**, and while either flow
runs it shows the copyable `https://<magicdns>/pair` (or `https://<magicdns>:7341/pair`) address and
its QR code. Only devices in the tailnet can reach it. `lumen companion --tailscale-cert` fails on
a loopback bind and conflicts with `--insecure-http` and `--tls-proxy`.

### Local discovery

While the companion serves, Lumen advertises `_lumen._tcp` on the `local` domain through the
platform mDNS tool: `dns-sd -R Lumen _lumen._tcp local <port> path=/pair proto=<https|http> [fp=<leaf-sha256>]`
on macOS, and `avahi-publish-service Lumen _lumen._tcp <port> path=/pair proto=... [fp=...]` on
Linux. The publisher is a child process ended with the companion; `lumen companion --no-mdns`
turns it off. No mDNS crate is linked. The phone app and CLI can browse `_lumen._tcp` to find the
pairing port and, over built-in HTTPS, the pinned leaf fingerprint.

## PWA assets

The manifest declares `id`, `name`, `short_name`, `start_url: "/"`, `scope: "/"`, `display: "standalone"`, `prefer_related_applications: false` and 192×192 and 512×512 PNG icons served from the same origin. `/sw.js` is served as `text/javascript; charset=utf-8` with `Service-Worker-Allowed: /`; it caches only public assets and never `/api/*`, `/pair` or `/tls/*`.

The server tests check the manifest fields, PNG dimensions, service-worker headers and HTTPS serving. An opt-in headless Chrome test (`LUMEN_CHROME_E2E=1 cargo test -p lumen-companion`) loads the page over HTTPS with the leaf SPKI pinned, confirms service-worker registration, the pair-page fingerprint match and mismatch, and checks `Page.getInstallabilityErrors` is empty.

## Verify

```sh
curl --cacert <data dir>/companion-tls/ca.pem -si https://127.0.0.1:7341/api/tls
curl --cacert <data dir>/companion-tls/ca.pem -si -X POST https://127.0.0.1:7341/api/pair \
  -H 'Accept: application/json' -d 'code=<code>&name=check' | grep -i '^set-cookie'
```

The cookie line must contain `HttpOnly; Secure; SameSite=Strict; Path=/`. Without the CA file, use the phone flow above. `curl` against a proxy should keep the proxy's certificate and check the same cookie attributes.
