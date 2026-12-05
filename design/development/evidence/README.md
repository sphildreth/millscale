# Objective evidence

Machine-readable logs retained from verification runs. Paths under `/tmp` are
disposable synthetic fixtures created by the test itself; no personal data is
included.

| File | What it proves |
|---|---|
| `xdnd-source-uris.txt` | `text/uri-list` received by an independent XDND target after Millscale dragged a selection out. Shows percent-encoded space and non-ASCII names and correct `file://` URIs. |
| `xdnd-source-client.log` | The independent client's protocol trace: `XdndEnter` observed, `offers_uri_list=true`, and clean completion. |
| `xdnd-target-script.jsonl` | Scripted UI run where an independent XDND source dropped two files into Millscale: `assert-overlay confirm` passed, `Enter` confirmed, both destination files exist afterwards. |
| `xdnd-prefetch-target.txt` | Chromium-style target fetched `text/uri-list` during `XdndPosition`, then received `XdndDrop`: the source keeps its drag state after serving data. Before the fix the target timed out with `fetched=true dropped=false`. |
| `ms-115/` | Recursive-search benchmark log and scripted name/content UI runs, with telemetry dumps. See its README for fixtures and limits. |

## Reproducing the XDND checks

Build the independent client (development only; not part of the shipped
application):

```bash
cargo build --example xdnd-test-client
```

Source (Millscale → other application):

```bash
d=$(mktemp -d); mkdir -p "$d/pics"
printf a > "$d/pics/photo one.png"; printf b > "$d/pics/üñï.txt"
./target/debug/examples/xdnd-test-client --target --record "$d/record.txt" \
  --duration 20 &          # prints WINDOW 0x...
pending=$!
sleep 1
smoke=$(mktemp -d); mkdir -p "$smoke/.local/share" "$smoke/.config"
HOME=$smoke XDG_DATA_HOME=$smoke/.local/share XDG_CONFIG_HOME=$smoke/.config \
  MILLSCALE_NO_CONFIG=1 MILLSCALE_NO_SESSION_RESTORE=1 \
  ./target/debug/millscale --left "$d/pics" --right "$d/pics" \
  --cache-dir "$smoke/cache" --no-session --select-all \
  --xdnd-drag 0x... --exit-after 8
wait $pending
cat "$d/record.txt"
```

Target (other application → Millscale): start Millscale with a script that waits
for the confirmation, accepts it, and asserts the copied files; then run the
client's source mode with a URI list and Millscale's window id. Since ADR 0014
the operation-confirmation dialog is opt-in: these 2026-11-29 runs used the
then-default overlay. To replay them now, write `confirm_operations = true` into
an isolated `XDG_CONFIG_HOME/millscale/config` and omit `MILLSCALE_NO_CONFIG=1`.

Chromium-style prefetch (Millscale → browser):

```bash
cargo build --example xdnd-prefetch-target
./target/debug/examples/xdnd-prefetch-target /tmp/xdnd-prefetch.log &
# Drag a selection from Millscale onto the target's blue window.
cat /tmp/xdnd-prefetch.log
```

`PASS` means the target fetched the URI list during `XdndPosition` and still
received `XdndDrop`. It catches a regression when the source treats serving
data as the end of the drag. Browser checks with the same build: Brave
(Chromium) on an `<input type=file>` reported two files, and Firefox 161
reported two files through a same-client requestor window.

The `--script`/`--script-log` UI harness drives the same `key`, `click` and
command handlers as real X11 input and writes one JSON line per step with an
`ok` field. It is a development harness and is not used in normal browsing.
