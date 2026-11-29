//! Independent XDND protocol client — development and interoperability test
//! tool. Not part of the application and not shipped as a runtime component.
//!
//! Two modes:
//!
//! * `--target --record FILE [--duration SECS]` opens a small XDND-aware window
//!   and prints `WINDOW 0x...`. It accepts one drop, requests `text/uri-list`
//!   from the source, writes the received URI list to FILE and sends
//!   `XdndFinished`.
//! * `--source WINDOW --uris FILE` acts as an external drag source: it sends
//!   `XdndEnter`, `XdndPosition` and `XdndDrop` to WINDOW, serves the URI list
//!   from FILE in response to the target's `XdndSelection` request, and reports
//!   the `XdndFinished` result.
//!
//! Exit code 0 means the full handshake completed as expected.

use std::io::Write;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

#[derive(Clone, Copy)]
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

struct Conn {
    c: RustConnection,
    root: Window,
    win: Window,
    a: Atoms,
}

fn intern(c: &RustConnection, name: &[u8]) -> Atom {
    c.intern_atom(false, name)
        .expect("intern")
        .reply()
        .expect("intern reply")
        .atom
}

fn open() -> Conn {
    let (c, screen) = x11rb::connect(None).expect("connect to X");
    let root = c.setup().roots[screen].root;
    let win = c.generate_id().expect("id");
    c.create_window(
        c.setup().roots[screen].root_depth,
        win,
        root,
        40,
        40,
        260,
        200,
        0,
        WindowClass::INPUT_OUTPUT,
        c.setup().roots[screen].root_visual,
        &CreateWindowAux::new()
            .background_pixel(0x202020)
            .event_mask(EventMask::EXPOSURE | EventMask::STRUCTURE_NOTIFY),
    )
    .expect("create window");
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
        data_prop: intern(&c, b"_XDND_TEST_DATA"),
    };
    c.change_property32(PropMode::REPLACE, win, a.aware, AtomEnum::ATOM, &[5])
        .expect("XdndAware");
    c.map_window(win).expect("map");
    c.flush().expect("flush");
    Conn { c, root, win, a }
}

fn client_message(target: Window, ty: Atom, data: [u32; 5]) -> ClientMessageEvent {
    ClientMessageEvent {
        response_type: CLIENT_MESSAGE_EVENT,
        format: 32,
        sequence: 0,
        window: target,
        type_: ty,
        data: data.into(),
    }
}

fn send(c: &RustConnection, target: Window, ty: Atom, data: [u32; 5]) {
    let ev = client_message(target, ty, data);
    c.send_event(false, target, EventMask::NO_EVENT, ev)
        .expect("send event");
    c.flush().expect("flush");
}

fn wait_for(c: &RustConnection, deadline: Instant, what: &str) -> Option<Event> {
    while Instant::now() < deadline {
        if let Some(ev) = c.poll_for_event().expect("poll") {
            return Some(ev);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    eprintln!("timeout waiting for {what}");
    None
}

fn target_mode(record: &str, duration: Duration) -> i32 {
    let co = open();
    println!("WINDOW 0x{:08x}", co.win);
    let _ = std::io::stdout().flush();
    let deadline = Instant::now() + duration;
    let mut source: Option<Window> = None;
    let mut accepted = false;
    while Instant::now() < deadline {
        let Some(ev) = wait_for(&co.c, deadline, "XdndDrop") else {
            return 1;
        };
        match ev {
            Event::ClientMessage(m) => {
                let d = m.data.as_data32();
                if m.type_ == co.a.enter {
                    source = Some(d[0]);
                    let more = d[1] & 1 != 0;
                    let mut offers = d[2..5].contains(&co.a.uri_list);
                    if more
                        && let Ok(cookie) =
                            co.c.get_property(false, d[0], co.a.type_list, AtomEnum::ANY, 0, 32)
                        && let Ok(r) = cookie.reply()
                        && let Some(v) = r.value32()
                    {
                        offers = v.collect::<Vec<_>>().contains(&co.a.uri_list);
                    }
                    accepted = offers;
                    let src = d[0];
                    eprintln!("enter source=0x{src:08x} offers_uri_list={offers}");
                    if !offers {
                        return 1;
                    }
                } else if m.type_ == co.a.position {
                    if let Some(src) = source {
                        send(
                            &co.c,
                            src,
                            co.a.status,
                            [co.win, u32::from(accepted), 0, 0, co.a.copy],
                        );
                    }
                } else if m.type_ == co.a.drop {
                    let time = d[2];

                    let Some(src) = source else {
                        eprintln!("drop without enter");
                        return 1;
                    };
                    co.c.convert_selection(
                        co.win,
                        co.a.selection,
                        co.a.uri_list,
                        co.a.data_prop,
                        time,
                    )
                    .expect("convert");
                    co.c.flush().expect("flush");
                    let finish_deadline = Instant::now() + Duration::from_secs(5);
                    loop {
                        let Some(ev) = wait_for(&co.c, finish_deadline, "SelectionNotify") else {
                            return 1;
                        };

                        let Event::SelectionNotify(n) = ev else {
                            continue;
                        };
                        if n.selection != co.a.selection {
                            continue;
                        }
                        if n.property == x11rb::NONE {
                            eprintln!("source refused the URI list");
                            send(&co.c, src, co.a.finished, [co.win, 0, 0, 0, co.a.copy]);
                            return 1;
                        }
                        let reply =
                            co.c.get_property(false, co.win, n.property, AtomEnum::ANY, 0, 1 << 20)
                                .expect("get property")
                                .reply()
                                .expect("property reply");
                        let text = String::from_utf8_lossy(&reply.value).to_string();
                        std::fs::write(record, &text).expect("write record");
                        println!("URIS {}", text.lines().filter(|l| !l.is_empty()).count());
                        for line in text.lines().filter(|l| !l.is_empty()) {
                            println!("URI {line}");
                        }
                        send(&co.c, src, co.a.finished, [co.win, 1, 0, 0, co.a.copy]);
                        return 0;
                    }
                } else if m.type_ == co.a.leave {
                    eprintln!("source left");
                }
            }
            Event::Expose(_) => {}
            _ => {}
        }
    }
    1
}

fn source_mode(target: Window, uris: &str, duration: Duration) -> i32 {
    let co = open();
    let body = std::fs::read_to_string(uris).expect("read uri list");
    let body = if body.ends_with("\r\n") {
        body
    } else {
        format!("{}\r\n", body.trim_end())
    };
    co.c.set_selection_owner(co.win, co.a.selection, x11rb::CURRENT_TIME)
        .expect("own XdndSelection");
    // Position the drag inside the target's listing area (local 300,320).
    let tr =
        co.c.translate_coordinates(target, co.root, 300, 320)
            .expect("translate")
            .reply()
            .expect("translate reply");
    let pos = (((tr.dst_x as u32) & 0xffff) << 16) | (tr.dst_y as u32 & 0xffff);
    send(
        &co.c,
        target,
        co.a.enter,
        [co.win, 5 << 24, co.a.uri_list, co.a.copy, 0],
    );
    send(
        &co.c,
        target,
        co.a.position,
        [co.win, 0, pos, x11rb::CURRENT_TIME, co.a.copy],
    );
    let deadline = Instant::now() + duration;
    // Give the target a moment to answer Position before dropping.
    if let Some(Event::ClientMessage(m)) =
        wait_for(&co.c, Instant::now() + Duration::from_secs(3), "XdndStatus")
        && m.type_ == co.a.status
    {
        let accept = m.data.as_data32()[1] & 1 != 0;
        println!("STATUS accepted={accept}");
        if !accept {
            return 1;
        }
    }
    send(
        &co.c,
        target,
        co.a.drop,
        [co.win, 0, x11rb::CURRENT_TIME, 0, 0],
    );
    while Instant::now() < deadline {
        let Some(ev) = wait_for(&co.c, deadline, "SelectionRequest/XdndFinished") else {
            return 1;
        };
        match ev {
            Event::SelectionRequest(r) => {
                if r.selection != co.a.selection {
                    continue;
                }
                let property = if r.property == x11rb::NONE {
                    co.a.data_prop
                } else {
                    r.property
                };
                co.c.change_property8(
                    PropMode::REPLACE,
                    r.requestor,
                    property,
                    co.a.uri_list,
                    body.as_bytes(),
                )
                .expect("set selection data");
                let notify = SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: r.time,
                    requestor: r.requestor,
                    selection: r.selection,
                    target: r.target,
                    property,
                };
                co.c.send_event(false, r.requestor, EventMask::NO_EVENT, notify)
                    .expect("notify");
                co.c.flush().expect("flush");
                println!("SERVED {}", body.lines().count());
            }
            Event::ClientMessage(m) if m.type_ == co.a.finished => {
                let d = m.data.as_data32();
                println!("FINISHED success={}", d[1] & 1 != 0);
                return if d[1] & 1 != 0 { 0 } else { 1 };
            }
            _ => {}
        }
    }
    eprintln!("timed out waiting for XdndFinished");
    1
}

fn usage() -> ! {
    eprintln!(
        "usage:\n  xdnd-test-client --target --record FILE [--duration SECS]\n  xdnd-test-client --source WINDOW --uris FILE [--duration SECS]"
    );
    std::process::exit(2)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut target = false;
    let mut record: Option<String> = None;
    let mut source: Option<Window> = None;
    let mut uris: Option<String> = None;
    let mut duration = Duration::from_secs(15);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--target" => target = true,
            "--record" => {
                i += 1;
                record = args.get(i).cloned();
            }
            "--source" => {
                i += 1;
                source = args.get(i).map(|v| {
                    u32::from_str_radix(v.trim_start_matches("0x"), 16).expect("window id")
                });
            }
            "--uris" => {
                i += 1;
                uris = args.get(i).cloned();
            }
            "--duration" => {
                i += 1;
                duration = args
                    .get(i)
                    .and_then(|v| v.parse().ok())
                    .map(Duration::from_secs)
                    .unwrap_or(duration);
            }
            _ => usage(),
        }
        i += 1;
    }
    if target {
        let Some(record) = record else { usage() };
        std::process::exit(target_mode(&record, duration));
    }
    if let Some(source) = source {
        let Some(uris) = uris else { usage() };
        std::process::exit(source_mode(source, &uris, duration));
    }
    usage();
}
