# fixup: drop resolved slash popup fit-audit allow entries (ChatAgents)

File: `apps/lumen/src/view/tests/fit_allow.d/fixup.txt`

Remove these five reviewed entries; the findings no longer reproduce after the chat popup
geometry pass (heading now fitted 11px/16px, scope labels fitted, unselected rows have no border,
popover uses the lg radius):

- `line-height|view/pickers/**|slash.popup|size 10.0`
- `sibling-aspect|view/pickers/**|slash.row.#|aspect`
- `text-height|view/pickers/**|slash.popup|size 10.0`
- `text-overflow|view/pickers/**|slash.popup|size 10.0 w60>48 'COMMANDS'`

(Audit row SLASH/PICK popup visual parity; `cargo nextest run -p lumen -E 'test(sweeps::fit)'`
reports no slash findings without these entries.)
