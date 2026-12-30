section: Changed

- SSH hosts are a place to work, not a viewer. **New chat** on a connected host runs agent turns there, streamed into the normal chat view with local approvals and Stop, with no time limit. A turn keeps running through a dropped connection and is picked up on reconnect.
- Remote files open in the editor under the host's name and save back to the host, refusing to overwrite a file that changed there. **Changes** shows the host's git status and diff.
- The Ports panel lists ports listening on connected hosts with one-click forwarding; forwards are saved and restored. `localhost` links from a host open on that host by default.
- Passphrase, password and new host key questions are asked in the window. Connected hosts reconnect at launch.
- Images pasted and files dropped into a remote terminal are copied to the host first.
- Saved hosts appear in the sidebar. The settings pane is now called **SSH hosts**.
