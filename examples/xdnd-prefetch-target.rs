//! Development-only XDND target that fetches `text/uri-list` on `XdndPosition`,
//! the way Chromium does, instead of waiting for `XdndDrop`.
//!
//! A source that ends the drag when it serves the URI list never sends
//! `XdndDrop`, so this target reports `FAIL timeout fetched=true dropped=false`.
//! A source that keeps the drag alive reports `PASS`.
//!
//! Usage: run it, then drag a file from Millscale onto its blue window. The
//! result is printed and written to the path given as the first argument
//! (default `/tmp/xdnd-prefetch.log`).

use std::io::Write;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

struct Atoms {
    aware: Atom,
    enter: Atom,
    position: Atom,
    status: Atom,
    leave: Atom,
    drop: Atom,
    finished: Atom,
    selection: Atom,
    type_list: Atom,
    uri_list: Atom,
    copy: Atom,
    data_prop: Atom,
}

fn intern(c: &RustConnection, name: &[u8]) -> Atom {
    c.intern_atom(false, name).unwrap().reply().unwrap().atom
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/tmp/xdnd-prefetch.log".to_string());
    let mut log = std::fs::File::create(&out).expect("create log");
    let (c, screen) = x11rb::connect(None).expect("connect to X");
    let root = c.setup().roots[screen].root;
    let win = c.generate_id().unwrap();
    c.create_window(
        c.setup().roots[screen].root_depth,
        win,
        root,
        1000,
        100,
        600,
        500,
        0,
        WindowClass::INPUT_OUTPUT,
        c.setup().roots[screen].root_visual,
        &CreateWindowAux::new()
            .background_pixel(0x4060a0)
            .override_redirect(1)
            .event_mask(EventMask::EXPOSURE),
    )
    .unwrap();
    let a = Atoms {
        aware: intern(&c, b"XdndAware"),
        enter: intern(&c, b"XdndEnter"),
        position: intern(&c, b"XdndPosition"),
        status: intern(&c, b"XdndStatus"),
        leave: intern(&c, b"XdndLeave"),
        drop: intern(&c, b"XdndDrop"),
        finished: intern(&c, b"XdndFinished"),
        selection: intern(&c, b"XdndSelection"),
        type_list: intern(&c, b"XdndTypeList"),
        uri_list: intern(&c, b"text/uri-list"),
        copy: intern(&c, b"XdndActionCopy"),
        data_prop: intern(&c, b"_XDND_PREFETCH_DATA"),
    };
    c.change_property32(PropMode::REPLACE, win, a.aware, AtomEnum::ATOM, &[5])
        .unwrap();
    c.map_window(win).unwrap();
    c.flush().unwrap();
    let mut log_line = |s: String| {
        eprintln!("{s}");
        let _ = writeln!(log, "{s}");
        let _ = log.flush();
    };
    log_line(format!("WINDOW 0x{win:08x}"));

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut source: Option<Window> = None;
    let mut fetched = false;
    let mut dropped = false;
    let mut requested = false;
    while Instant::now() < deadline {
        let Some(ev) = c.poll_for_event().unwrap() else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        match ev {
            Event::ClientMessage(m) => {
                let d = m.data.as_data32();
                if m.type_ == a.enter {
                    source = Some(d[0]);
                    fetched = false;
                    requested = false;
                    let more = d[1] & 1 != 0;
                    let mut offers = d[2..5].contains(&a.uri_list);
                    if more
                        && let Ok(cookie) =
                            c.get_property(false, d[0], a.type_list, AtomEnum::ANY, 0, 32)
                        && let Ok(r) = cookie.reply()
                        && let Some(v) = r.value32()
                    {
                        offers = v.collect::<Vec<_>>().contains(&a.uri_list);
                    }
                    log_line(format!("ENTER source=0x{:08x} offers={offers}", d[0]));
                    if !offers {
                        log_line("FAIL no uri-list offer".into());
                        return;
                    }
                } else if m.type_ == a.position {
                    let src = d[0];
                    let time = d[3];
                    let ev = ClientMessageEvent {
                        response_type: CLIENT_MESSAGE_EVENT,
                        format: 32,
                        sequence: 0,
                        window: src,
                        type_: a.status,
                        data: [win, 1, 0, 0, a.copy].into(),
                    };
                    c.send_event(false, src, EventMask::NO_EVENT, ev).unwrap();
                    c.flush().unwrap();
                    if !requested {
                        requested = true;
                        log_line(format!("POSITION prefetch time={time}"));
                        c.convert_selection(win, a.selection, a.uri_list, a.data_prop, time)
                            .unwrap();
                        c.flush().unwrap();
                    }
                } else if m.type_ == a.leave {
                    log_line("LEAVE".into());
                } else if m.type_ == a.drop {
                    dropped = true;
                    log_line(format!("DROP fetched={fetched}"));
                    if let Some(src) = source {
                        let ev = ClientMessageEvent {
                            response_type: CLIENT_MESSAGE_EVENT,
                            format: 32,
                            sequence: 0,
                            window: src,
                            type_: a.finished,
                            data: [win, u32::from(fetched), 0, 0, a.copy].into(),
                        };
                        c.send_event(false, src, EventMask::NO_EVENT, ev).unwrap();
                        c.flush().unwrap();
                    }
                }
            }
            Event::SelectionNotify(n) => {
                if n.selection != a.selection {
                    continue;
                }
                if n.property == x11rb::NONE {
                    log_line("FAIL refused".into());
                    return;
                }
                let r = c
                    .get_property(false, win, n.property, AtomEnum::ANY, 0, 1 << 20)
                    .unwrap()
                    .reply()
                    .unwrap();
                fetched = true;
                log_line(format!("DATA {:?}", String::from_utf8_lossy(&r.value)));
            }
            _ => {}
        }
        if dropped && fetched {
            log_line("PASS".into());
            return;
        }
    }
    log_line(format!("FAIL timeout fetched={fetched} dropped={dropped}"));
    std::process::exit(1);
}
