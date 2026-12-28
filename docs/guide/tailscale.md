# Tailscale

Lumen uses [Tailscale](https://tailscale.com) for two things: reaching the phone app on your computer, and reaching your other computers over SSH. Both stay inside your tailnet. Lumen bundles nothing: it runs the `tailscale` command already installed on your computer.

Steps marked **you** use your own account or admin console. Lumen never signs in, approves a device or changes a tailnet policy.

## Set up the phone app

1. **you:** Install Tailscale on the computer and the phone, and sign in to the same account on both.
2. **you:** In the admin console, open [DNS](https://login.tailscale.com/admin/dns). Turn on **MagicDNS** and select **Enable HTTPS** ([Enabling HTTPS](https://tailscale.com/docs/how-to/set-up-https-certificates)).
3. In Lumen, open **Settings → Mobile**, press **Check**, then **Serve on tailnet**.

The [phone app guide](phone-app.md) continues from there. Without the desktop app, run `lumen serve --tailscale`.

## When something is missing

**Check** names the first missing step. `lumen serve --tailscale` prints the same and starts nothing.

| Lumen says | What it saw | What to do |
| --- | --- | --- |
| Not installed | No `tailscale` command | **you:** install it from [tailscale.com/download](https://tailscale.com/download) |
| Service does not answer | `status` failed | Open the Tailscale app; on Linux `sudo systemctl start tailscaled` |
| Signed out | `NeedsLogin` | **you:** sign in, or run `tailscale up` |
| Waits for approval | `NeedsMachineAuth` | **you** (a tailnet admin): approve it on [Machines](https://login.tailscale.com/admin/machines) |
| Switched off | `Stopped` | Turn Tailscale on |
| Sign-in expired | `Self.Expired` | **you:** `tailscale up --force-reauth` |
| MagicDNS is off | `MagicDNSEnabled` false | **you:** turn it on on the DNS page |
| HTTPS certificates are off | No `CertDomains` | **you:** select **Enable HTTPS** on the DNS page |
| Port 443 already serves something | `serve status` | Decide what keeps the port: `tailscale serve --https=443 off` frees it |
| Funnel publishes this computer | `AllowFunnel` on 443 | Press **Serve on tailnet** to make it private |
| Serve is no longer set up | Port 443 is free while Lumen serves | **Stop serving**, then **Serve on tailnet** |

Lumen never replaces a Serve configuration it did not make. If Tailscale wants you to approve a feature, Lumen shows the link Tailscale printed.

On a computer that is left alone for months, the sign-in expires. **you:** you may disable key expiry for that one machine in the admin console; the trade-off is that a stolen key stays valid until you remove the machine.

## Who can open the phone app

Serve tells the app which Tailscale account is calling (`Tailscale-User-Login`). By default Lumen answers only the account this computer is signed in with. Other members of the tailnet, people you shared the computer with and tagged machines get "403", even for the pairing page. Choose **Whole tailnet** under **Who may connect through Tailscale**, or pass `--any-tailnet-user`, to turn this off.

What the check does and does not do:

- It only narrows access. A device still has to pair, and the header never signs anyone in.
- Serve removes the header from incoming requests and writes its own ([identity headers](https://tailscale.com/docs/features/tailscale-serve#identity-headers)). Lumen reads it only on a listener bound to this computer, so no other machine can write it directly. A program running on your computer can, and gains nothing: it can already connect without the header, and still has to pair.
- It applies to the HTTPS Serve that Lumen sets up. A TCP forward you configure yourself adds no headers. **Get certificate** serves Tailscale's certificate directly, with no Serve and no account check.
- A tagged computer has no owner, so the check is off there. Limit access in the tailnet policy.

## Certificate renewal

`tailscale serve` renews its own certificate. Files written by `tailscale cert` (**Get
certificate**, `--tailscale-cert`) are not renewed by Tailscale
([Enabling HTTPS](https://tailscale.com/docs/how-to/set-up-https-certificates)), so Lumen does it
while the companion serves them:

- It looks when the server starts and then every 12 hours of clock time, sleep included.
- It runs `tailscale cert` again when a third or less of the certificate's lifetime is left (30
  days of a 90-day certificate; [Let's Encrypt](https://letsencrypt.org/2025/12/02/from-90-to-45)
  is shortening lifetimes to 45 days), when the computer's tailnet name changed, or when the
  certificate and key no longer match.
- The new files are served without a restart. Only certificates for a `ts.net` name are renewed.
- If renewal fails, Lumen keeps serving the old certificate, tries again 12 hours later and shows
  the expiry date on the phone page. Check that Tailscale is running and HTTPS is still enabled.

## Tailnet policy

A new tailnet lets every device reach every device. To limit that, **you** (an admin) replace the allow-all rule in the [policy file](https://login.tailscale.com/admin/acls). [Grants](https://tailscale.com/docs/reference/syntax/grants) only add access, so a narrow grant beside the allow-all rule changes nothing.

This policy lets each member reach only their own devices, on HTTPS and SSH:

```json
{
  "grants": [
    { "src": ["autogroup:member"], "dst": ["autogroup:self"], "ip": ["tcp:443", "tcp:22"] }
  ],
  "ssh": [
    { "action": "check", "src": ["autogroup:member"], "dst": ["autogroup:self"], "users": ["autogroup:nonroot"] }
  ]
}
```

It replaces everything those two sections held, so keep any other access your tailnet needs.

## Add a remote computer

In **Settings → Remote hosts**, **Tailscale devices → Find** lists the computers of your tailnet. **Add** fills the host dialog with the MagicDNS name; nothing is contacted or saved until you confirm. Put `user@` in front of the address when the account there has another name. The administrator policy's `remoteHosts` list still applies.

Lumen connects with your system `ssh`, so an ordinary SSH server on the other computer works over the tailnet as it does anywhere else. The other computer needs `lumen` installed.

### Tailscale SSH

With [Tailscale SSH](https://tailscale.com/docs/features/tailscale-ssh) the tailnet signs you in instead of a key. Devices that offer it are marked in the list.

- **you:** turn it on on the other computer with `tailscale set --ssh`, and allow it in the policy's `ssh` section. The server runs on Linux, and on macOS only with the open-source `tailscaled`.
- In check mode (the default for your own devices) the tailnet asks you to sign in again from time to time. Lumen shows the link. Open it, then connect again. If it asks once more, run `ssh <host>` in a terminal and approve while it waits.
- When the policy refuses the login, Lumen says so and does not retry.

Your `known_hosts` checks stay as they are. The first connection asks you to confirm the host key.

## Funnel

Lumen never turns on [Funnel](https://tailscale.com/docs/features/tailscale-funnel). Funnel puts a port on the public internet, where anyone can find it. If you run `tailscale funnel` for [bot webhooks](bots.md), Lumen answers only the signed webhook addresses over it and refuses the pages, pairing and share links.

## See also

[Phone app](phone-app.md), [remote, serve and companion](remote-companion.md), [companion TLS](../architecture/companion-tls.md#tailscale).
