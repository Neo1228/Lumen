# Phone app

The phone app is the companion web app your computer serves, added to the iPhone Home Screen. Your computer serves the pages and the data. Nothing is published on the internet, and no paid account or app store is involved.

It shows sessions grouped by what needs you, follows and answers a session, answers tool approvals, starts tasks, shows changed files and diffs, and sends notifications.

## Install on an iPhone

You need iOS 16.4 or later. Steps marked **you** use your own accounts and devices; Lumen does not do them for you.

1. **you:** On the Mac, install Tailscale from [tailscale.com/download](https://tailscale.com/download) and sign in.
2. **you:** On the iPhone, install Tailscale from the App Store, sign in to the same account, allow the VPN profile and turn it on.
3. **you:** In the Tailscale admin console, open **DNS**, turn on **MagicDNS**, then select **Enable HTTPS** under *HTTPS Certificates*. Read the note below about machine names first.
4. In Lumen, open **Settings → Mobile**. Under **Tailscale**, press **Check**, then **Serve on tailnet**. If Tailscale asks you to approve Serve, follow the link it gives. The page now shows an `https://<computer>.<tailnet>.ts.net/pair` address and its QR code (press **Generate QR code** if none is shown).
5. **you:** Scan the QR code with the iPhone camera and open the link. The phone pairs by itself; there is nothing to type.
6. **you:** In Safari, open the menu next to the address bar (or tap Share), choose **Share**, then **View More** if shown, **Add to Home Screen**, **Add**. The paired screen shows these steps.
7. **you:** Open **Lumen** from the Home Screen. It is already signed in.
8. **you:** Open **More → Notifications**, press **Turn on notifications** and allow them.

So after the scan there are two more things to do: add the app to the Home Screen, and open it.

The QR code works once and for 10 minutes; press **New code** for another. If the Home Screen app asks for a code (iOS before 17.2, or an app added before pairing), press **New code** on the computer and type the six digits.

### What the QR code carries

The code holds the pairing address with a one-time secret after `#`. A browser never sends that part to a server, and the pair page removes it from the address bar and history before it loads anything else. Lumen prints it only inside the QR code. Whoever scans the code first gets paired, so do not share a picture of it.

iOS copies Safari's cookies into a web app when you add it, and nothing else ([WebKit: Safari 17.2](https://webkit.org/blog/14787/webkit-features-in-safari-17-2/); checked on iOS 18.6.2 by [OpenPWA](https://openpwa.net/lab/behaviour/storage-isolation-and-cookie-copy/)). The Safari tab and the app therefore share one paired device: removing it signs out both. This has not been tried on a real iPhone with Lumen.

Without the desktop app, run `lumen serve --tailscale` in the project folder. It prints the address, the same kind of QR code and the six-digit code.

To undo: press **Stop serving** in Settings, or end `lumen serve`. By hand the commands are `tailscale serve --bg 7341` and `tailscale serve --https=443 off`. To cut off a lost phone, remove it under paired devices in Settings.

The computer must be awake and Lumen running.

A sign-in lasts 30 days from pairing; then the computer refuses it and the phone asks you to pair
again. The computer counts with its own clock and remembers the latest time it saw the phone, so
setting the clock back does not extend a sign-in, while setting it far ahead ends one early. A
computer holds 16 signed-in devices. Pairing one more first drops the expired ones, then signs
out the device used longest ago, and the pairing page names it.

The pairing code's ten minutes include the time the computer sleeps. A code is also refused when
the clock now reads earlier than when the code was made.

## Who can see what

Tailscale Serve makes the address reachable only from devices in your tailnet (and anyone you share the computer with). Of those, Lumen answers only the Tailscale account the computer is signed in with, unless you choose **Whole tailnet** under **Who may connect through Tailscale** ([details](tailscale.md#who-can-open-the-phone-app)). Traffic is encrypted to your computer, and the certificate's private key stays there. Enabling HTTPS records the computer name and tailnet name in the public Certificate Transparency log ([Tailscale: Enabling HTTPS](https://tailscale.com/docs/how-to/set-up-https-certificates)), so rename a computer whose name is sensitive first.

Every paired phone can answer approvals and type into the terminal. Pair only devices you control.

The approvals list also holds what [bots](bots.md) and [orchestration](orchestration.md) workers
wait for, headed by who asks. **Approve** and **Deny** go back to whoever is waiting. Each keeps
its own time limit, and an unanswered request is denied.

A request is answered once. The first answer counts, whether it comes from the computer or a
phone; every phone then shows how it was answered and from where. A tap that arrives late, is
sent again after a reconnect or loses against another phone is refused and shows that outcome
instead. A tap on a card the computer no longer waits on (it restarted, or the asker stopped)
says so and approves nothing. A request nobody answers in time is denied and recorded as timed
out.

Notifications travel through Apple's push service, encrypted to your phone. A waiting bot or
orchestration worker sends one too, under the same switches as a chat's approval; it says that
something waits, never the command, a path or the conversation. If the computer's push key is
damaged, Lumen makes a new one and the app subscribes again the next time you open it; an iPhone
may ask you to turn notifications on again.

## Other ways to reach the computer

Checked on 24 December 2026. Terms change; confirm them before you rely on one.

| Path | Public on the internet | Who can read the traffic | Cost and limits | Needs |
| --- | --- | --- | --- | --- |
| **Tailscale Serve** (supported) | No | Only your devices and computer | Personal plan free, up to 6 users ([pricing](https://tailscale.com/pricing), [Serve](https://tailscale.com/docs/features/tailscale-serve)) | Account, app on both devices |
| Tailscale Funnel (refused) | Yes | TLS ends on your computer; anyone can reach it | Free; ports 443, 8443 and 10000 only ([Funnel](https://tailscale.com/docs/features/tailscale-funnel)) | Account |
| Cloudflare quick tunnel | Yes, random address | Cloudflare ends TLS and can read it | Free; no uptime guarantee, no server-sent events ([limits](https://developers.cloudflare.com/tunnel/get-started/quick-tunnels)) | `cloudflared` |
| Cloudflare named tunnel | Yes, unless you add access rules | Cloudflare ends TLS and can read it | Free plan; address changes are avoided ([routing](https://developers.cloudflare.com/tunnel/concepts/routing)) | Account and a domain on Cloudflare |
| Hosting on student credits | Yes | The host | Credits run out ([GitHub Student Developer Pack](https://education.github.com/pack)) | Student verification, often a card |
| Same Wi-Fi with the built-in certificate | No | Only your devices and computer | Free, home network only | Installing Lumen's certificate on the phone |

A static host such as GitHub Pages cannot run the companion, so it is not a way to reach your computer.

Lumen only drives Tailscale Serve. The other paths are not set up or tested by Lumen, and Lumen refuses its pages and pairing over Funnel. For a missing or failing step, see [Tailscale](tailscale.md#when-something-is-missing).

## Limits on iPhone

- Notifications work only in the Home Screen app, after you allow them ([WebKit: Web Push on iOS](https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/)).
- Turn Tailscale on before opening the app. Otherwise the header shows *Offline* with **Try again**.

See also [Remote, serve, and companion](remote-companion.md) and [companion TLS](../architecture/companion-tls.md).
