//! End-to-end check of the online backend over real sockets.
//!
//! ```text
//! cargo run -p netcheck -- [BASE_URL] [--quick]
//! ```
//! `BASE_URL` defaults to `ws://127.0.0.1:8787` (start the Worker with `npx wrangler dev` in
//! `worker/`). Plain `ws://` only. `--quick` skips the 30 s Deathmatch forfeit wait.
//!
//! Covers the HTTP room API, the `?create=1` WebSocket flow, join/full/not-found rejections,
//! lobby commands, a Co-op round with inputs and snapshot/ack flow, malformed-frame handling and a
//! Deathmatch round with disconnect, pause, resume and forfeit. Prints PASS/FAIL and exits 0/1.

use sim::input::btn;
use sim::proto::{self, ClientMsg, LobbyCmd, Phase, ServerMsg, err};
use sim::snapshot::{Snapshot, View};
use sim::{GameResult, InputFrame, Mode, Settings};
use std::hash::{BuildHasher, RandomState};
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant, SystemTime};
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::{Message, WebSocket};

type Ws = WebSocket<TcpStream>;

const POLL: Duration = Duration::from_millis(2);
const WAIT: Duration = Duration::from_secs(5);

fn random_u64() -> u64 {
    RandomState::new().hash_one(SystemTime::now())
}

fn random_code() -> String {
    proto::make_code(random_u64())
}

// ---------------------------------------------------------------------------------- reporting

#[derive(Default)]
struct Report {
    total: usize,
    failed: Vec<String>,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Display) -> bool {
        self.total += 1;
        if ok {
            println!("  ok    {name}");
        } else {
            println!("  FAIL  {name}: {detail}");
            self.failed.push(name.to_string());
        }
        ok
    }
    fn section(&self, title: &str) {
        println!("\n== {title}");
    }
}

// ---------------------------------------------------------------------------------- transport

struct Client {
    ws: Ws,
    /// Close code received from the server, if any.
    closed: Option<u16>,
    seq: u32,
    view: View,
    /// Encoded size of all snapshots received.
    snapshot_bytes: usize,
}

impl Client {
    fn connect(base: &str, code: &str, create: bool) -> Result<Client, String> {
        let url = format!("{base}/api/rooms/{code}/ws{}", if create { "?create=1" } else { "" });
        let hostport = host_port(base)?;
        let stream = TcpStream::connect(&hostport).map_err(|e| format!("connect {hostport}: {e}"))?;
        stream.set_nodelay(true).ok();
        let (ws, _) = tungstenite::client(url.as_str(), stream).map_err(|e| format!("handshake {url}: {e}"))?;
        ws.get_ref().set_read_timeout(Some(POLL)).map_err(|e| e.to_string())?;
        Ok(Client { ws, closed: None, seq: 0, view: View::default(), snapshot_bytes: 0 })
    }

    fn send(&mut self, m: &ClientMsg) {
        self.send_raw(proto::encode(m));
    }

    fn send_raw(&mut self, b: Vec<u8>) {
        if self.closed.is_none() {
            let _ = self.ws.send(Message::binary(b));
        }
    }

    fn hello(&mut self, name: &str, resume: Option<u64>) {
        self.send(&ClientMsg::Hello { protocol: proto::PROTOCOL_VERSION, name: name.into(), resume_token: resume });
    }

    fn lobby(&mut self, cmd: LobbyCmd) {
        self.send(&ClientMsg::Lobby(cmd));
    }

    fn input(&mut self, buttons: u8) {
        self.seq += 1;
        let f = InputFrame { seq: self.seq, buttons, aim: 0, aim_dist: 4 * 256, ..Default::default() };
        self.send(&ClientMsg::Input(f));
    }

    /// One message, or None after `timeout` / on close. Snapshots are applied to `self.view`.
    fn recv(&mut self, timeout: Duration) -> Option<ServerMsg> {
        let end = Instant::now() + timeout;
        loop {
            if self.closed.is_some() {
                return None;
            }
            match self.ws.read() {
                Ok(Message::Binary(b)) => match proto::decode::<ServerMsg>(&b) {
                    Ok(m) => {
                        if let ServerMsg::Snapshot(s) = &m {
                            self.view.apply(s);
                            self.snapshot_bytes += b.len();
                        }
                        return Some(m);
                    }
                    Err(e) => panic!("server sent an undecodable frame: {e}"),
                },
                Ok(Message::Close(f)) => {
                    self.closed = Some(f.map_or(1005, |f| u16::from(f.code)));
                    return None;
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if Instant::now() >= end {
                        return None;
                    }
                }
                Err(_) => {
                    self.closed.get_or_insert(1006);
                    return None;
                }
            }
        }
    }

    /// Skip messages until `f` matches one (or `timeout` passes).
    fn wait_for<T>(&mut self, timeout: Duration, mut f: impl FnMut(&ServerMsg) -> Option<T>) -> Option<T> {
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            if let Some(m) = self.recv(end - Instant::now())
                && let Some(t) = f(&m)
            {
                return Some(t);
            }
            if self.closed.is_some() {
                return None;
            }
        }
        None
    }

    /// Everything that arrives within `dur`.
    fn drain(&mut self, dur: Duration) -> Vec<ServerMsg> {
        let end = Instant::now() + dur;
        let mut v = Vec::new();
        while Instant::now() < end {
            match self.recv(end - Instant::now()) {
                Some(m) => v.push(m),
                None if self.closed.is_some() => break,
                None => {}
            }
        }
        v
    }

    /// Wait for the server to close the socket; returns the close code.
    fn wait_closed(&mut self, timeout: Duration) -> Option<u16> {
        let end = Instant::now() + timeout;
        while self.closed.is_none() && Instant::now() < end {
            self.recv(end - Instant::now());
        }
        self.closed
    }

    fn close(mut self) {
        let _ = self.ws.close(Some(tungstenite::protocol::CloseFrame { code: CloseCode::Normal, reason: "bye".into() }));
        let end = Instant::now() + Duration::from_millis(500);
        while Instant::now() < end && !matches!(self.ws.read(), Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed)) {}
    }
}

fn host_port(base: &str) -> Result<String, String> {
    base.strip_prefix("ws://").map(|s| s.trim_end_matches('/').to_string()).ok_or_else(|| format!("only ws:// base URLs are supported, got {base}"))
}

/// Minimal HTTP/1.1 request (no TLS, no keep-alive). Returns (status, body).
fn http(base: &str, method: &str, path: &str) -> Result<(u16, String), String> {
    let hp = host_port(base)?;
    let mut s = TcpStream::connect(&hp).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(WAIT)).ok();
    write!(s, "{method} {path} HTTP/1.1\r\nHost: {hp}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("malformed HTTP response")?;
    let status = head.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or("no status")?;
    let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") { dechunk(body) } else { body.to_string() };
    Ok((status, body))
}

fn dechunk(mut s: &str) -> String {
    let mut out = String::new();
    while let Some((len, rest)) = s.split_once("\r\n") {
        let n = usize::from_str_radix(len.trim(), 16).unwrap_or(0);
        if n == 0 || rest.len() < n {
            break;
        }
        out.push_str(&rest[..n]);
        s = rest[n..].trim_start_matches("\r\n");
    }
    out
}

/// `"key":"value"` or `"key":value` from a flat JSON object.
fn json_field(body: &str, key: &str) -> Option<String> {
    let i = body.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = body[i..].trim_start().strip_prefix(':')?.trim_start();
    if let Some(r) = rest.strip_prefix('"') {
        Some(r[..r.find('"')?].to_string())
    } else {
        Some(rest[..rest.find([',', '}']).unwrap_or(rest.len())].trim().to_string())
    }
}

// ---------------------------------------------------------------------------------- scenarios

fn welcome(m: &ServerMsg) -> Option<(u8, String, u64)> {
    if let ServerMsg::Welcome { slot, code, resume_token, .. } = m { Some((*slot, code.clone(), *resume_token)) } else { None }
}

fn error_code(m: &ServerMsg) -> Option<u16> {
    if let ServerMsg::Error { code, .. } = m { Some(*code) } else { None }
}

fn lobby_state(m: &ServerMsg) -> Option<(u8, usize, Settings, Phase)> {
    if let ServerMsg::LobbyState { host, players, settings, phase } = m {
        Some((*host, players.iter().flatten().count(), settings.clone(), *phase))
    } else {
        None
    }
}

fn game_start(m: &ServerMsg) -> Option<(u8, u8, Settings)> {
    if let ServerMsg::GameStart { your_slot, tick_hz, settings, .. } = m { Some((*your_slot, *tick_hz, settings.clone())) } else { None }
}

fn snapshot(m: &ServerMsg) -> Option<Snapshot> {
    if let ServerMsg::Snapshot(s) = m { Some((**s).clone()) } else { None }
}

fn http_api(r: &mut Report, base: &str) {
    r.section("HTTP room API");
    match http(base, "POST", "/api/rooms") {
        Ok((status, body)) => {
            let code = json_field(&body, "code").unwrap_or_default();
            r.check("POST /api/rooms returns a room code", status == 200 && proto::normalize_code(&code).as_deref() == Some(code.as_str()), format!("{status} {body}"));
            let (status, body) = http(base, "GET", &format!("/api/rooms/{}", code.to_lowercase())).unwrap_or((0, String::new()));
            r.check(
                "GET /api/rooms/:code sees the claimed room",
                status == 200 && json_field(&body, "exists").as_deref() == Some("true") && json_field(&body, "phase").as_deref() == Some("lobby"),
                format!("{status} {body}"),
            );
            // the claimer joins without create=1 and becomes host
            match Client::connect(base, &code, false) {
                Ok(mut c) => {
                    c.hello("claimer", None);
                    let w = c.wait_for(WAIT, welcome);
                    r.check("first joiner of a claimed room becomes host (slot 0)", w.as_ref().is_some_and(|w| w.0 == 0 && w.1 == code), format!("{w:?}"));
                    let (_, body) = http(base, "GET", &format!("/api/rooms/{code}")).unwrap_or((0, String::new()));
                    r.check("room info counts the player", json_field(&body, "players").as_deref() == Some("1"), &body);
                    c.close();
                }
                Err(e) => {
                    r.check("connect to claimed room", false, e);
                }
            }
        }
        Err(e) => {
            r.check("POST /api/rooms", false, e);
        }
    }
    let (status, body) = http(base, "GET", &format!("/api/rooms/{}", random_code())).unwrap_or((0, String::new()));
    r.check("unknown room does not exist", status == 200 && json_field(&body, "exists").as_deref() == Some("false"), format!("{status} {body}"));
    let (status, _) = http(base, "GET", "/api/rooms/OOOOO").unwrap_or((0, String::new()));
    r.check("invalid code → 400", status == 400, status);
    let (status, _) = http(base, "GET", "/").unwrap_or((0, String::new()));
    r.check("static assets served at /", status == 200, status);
}

/// Host creates (`?create=1`), guest joins; both welcomed. Returns (host, guest, tokens).
fn make_room(r: &mut Report, base: &str, code: &str, label: &str) -> Option<(Client, Client, [u64; 2])> {
    let mut host = match Client::connect(base, code, true) {
        Ok(c) => c,
        Err(e) => {
            r.check(&format!("{label}: host connects"), false, e);
            return None;
        }
    };
    host.hello("host", None);
    let hw = host.wait_for(WAIT, welcome);
    r.check(&format!("{label}: create → Welcome slot 0 with the code"), hw.as_ref().is_some_and(|w| w.0 == 0 && w.1 == code), format!("{hw:?}"));
    let mut guest = Client::connect(base, code, false).ok()?;
    guest.hello("guest", None);
    let gw = guest.wait_for(WAIT, welcome);
    r.check(&format!("{label}: join → Welcome slot 1"), gw.as_ref().is_some_and(|w| w.0 == 1), format!("{gw:?}"));
    let two = host.wait_for(WAIT, |m| lobby_state(m).filter(|l| l.1 == 2));
    r.check(&format!("{label}: host sees two players in the lobby"), two.is_some(), "no LobbyState with 2 players");
    Some((host, guest, [hw?.2, gw?.2]))
}

fn start(r: &mut Report, host: &mut Client, guest: &mut Client, mode: Mode, label: &str) -> bool {
    host.lobby(LobbyCmd::SetSettings(Settings { mode, speed: 2, map: 1, ..Settings::default() }));
    let s = host.wait_for(WAIT, |m| lobby_state(m).filter(|l| l.2.mode == mode));
    r.check(&format!("{label}: host sets {mode:?} settings (speed forced to normal)"), s.as_ref().is_some_and(|s| s.2.speed == 1 && s.2.map == 1), format!("{s:?}"));
    host.lobby(LobbyCmd::Ready(true));
    guest.lobby(LobbyCmd::Ready(true));
    // let both ready flags land before starting
    guest.drain(Duration::from_millis(200));
    host.drain(Duration::from_millis(50));
    host.lobby(LobbyCmd::Start);
    let hs = host.wait_for(WAIT, game_start);
    let gs = guest.wait_for(WAIT, game_start);
    r.check(
        &format!("{label}: GameStart to both (your_slot, tick_hz 25)"),
        matches!((&hs, &gs), (Some((0, 25, a)), Some((1, 25, b))) if a.mode == mode && b.mode == mode),
        format!("{hs:?} / {gs:?}"),
    )
}

fn coop(r: &mut Report, base: &str) {
    r.section("Co-op room (create flow)");
    let code = random_code();
    let Some((mut host, mut guest, _)) = make_room(r, base, &code, "coop") else { return };

    let mut dup = Client::connect(base, &code, true).expect("connect");
    dup.hello("dup", None);
    let e = dup.wait_for(WAIT, error_code);
    r.check("create of a code in use → Error ROOM_FULL + close", e == Some(err::ROOM_FULL) && dup.wait_closed(WAIT).is_some(), format!("{e:?}"));
    let mut third = Client::connect(base, &code, false).expect("connect");
    third.hello("third", None);
    let e = third.wait_for(WAIT, error_code);
    r.check("third player → Error ROOM_FULL", e == Some(err::ROOM_FULL), format!("{e:?}"));
    let mut ghost = Client::connect(base, &random_code(), false).expect("connect");
    ghost.hello("ghost", None);
    let e = ghost.wait_for(WAIT, error_code);
    r.check("join of an unknown room → Error NOT_FOUND", e == Some(err::NOT_FOUND), format!("{e:?}"));

    guest.lobby(LobbyCmd::SetSettings(Settings { mode: Mode::Coop, ..Settings::default() }));
    let e = guest.wait_for(WAIT, error_code);
    r.check("guest cannot change settings (NOT_HOST)", e == Some(err::NOT_HOST), format!("{e:?}"));

    if !start(r, &mut host, &mut guest, Mode::Coop, "coop") {
        return;
    }

    // ~3 s of play at 25 Hz: host runs right firing, guest runs left
    let mut snaps: [Vec<Snapshot>; 2] = [Vec::new(), Vec::new()];
    let t0 = Instant::now();
    let mut next = Instant::now();
    let mut x_start = None;
    let bytes0 = host.snapshot_bytes;
    while t0.elapsed() < Duration::from_secs(3) {
        if Instant::now() >= next {
            host.input(btn::RIGHT | btn::FIRE_HELD | if host.seq == 0 { btn::FIRE_PRESSED } else { 0 });
            guest.input(btn::LEFT);
            next += Duration::from_millis(40);
        }
        for (i, c) in [&mut host, &mut guest].into_iter().enumerate() {
            while let Some(m) = c.recv(Duration::ZERO) {
                if let Some(s) = snapshot(&m) {
                    snaps[i].push(s);
                }
            }
        }
        if x_start.is_none() {
            x_start = host.view.players[0].as_ref().map(|p| p.x);
        }
    }
    let n = [snaps[0].len(), snaps[1].len()];
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "  info  snapshots host/guest: {}/{} in {secs:.1} s, host downstream {:.1} KB/s ({} entities)",
        n[0],
        n[1],
        (host.snapshot_bytes - bytes0) as f64 / 1024.0 / secs,
        host.view.entities.len()
    );
    r.check("≈25 snapshots/s to each client over 3 s", n.iter().all(|&n| (60..=90).contains(&n)), format!("{n:?}"));
    r.check("first snapshot is a full keyframe", snaps.iter().all(|s| s.first().is_some_and(|s| s.full && !s.spawned.is_empty())), "not full");
    let ticks_ok = snaps.iter().all(|s| s.windows(2).all(|w| w[1].tick == w[0].tick + 1 && !w[1].full));
    r.check("snapshot ticks are consecutive deltas", ticks_ok, "gap or repeated keyframe");
    let acks: Vec<u32> = snaps[0].iter().map(|s| s.ack_seq).collect();
    let mono = acks.windows(2).all(|w| w[1] >= w[0]);
    let last_ack = acks.last().copied().unwrap_or(0);
    r.check(
        "ack_seq is monotonic and tracks the inputs sent",
        mono && last_ack <= host.seq && last_ack + 6 >= host.seq && last_ack > 0,
        format!("last ack {last_ack}, last sent {}", host.seq),
    );
    let x_end = host.view.players[0].as_ref().map(|p| p.x);
    r.check("host's player moved right (server applied the inputs)", matches!((x_start, x_end), (Some(a), Some(b)) if b > a + 0.5), format!("{x_start:?} → {x_end:?}"));
    let events = snaps[0].iter().map(|s| s.events.len()).sum::<usize>();
    r.check("game events delivered (shots fired)", events > 0, events);

    host.send(&ClientMsg::Ping { t_client_ms: 4242 });
    let pong = host.wait_for(WAIT, |m| if let ServerMsg::Pong { t_client_ms, server_tick } = m { Some((*t_client_ms, *server_tick)) } else { None });
    r.check("Ping → Pong with the server tick", pong.is_some_and(|(t, tick)| t == 4242 && tick > 50), format!("{pong:?}"));

    host.send(&ClientMsg::Pause(true));
    host.drain(Duration::from_millis(200));
    r.check("host pause reaches the snapshots", host.view.global.paused, "not paused");
    guest.send(&ClientMsg::Pause(false));
    let e = guest.wait_for(WAIT, error_code);
    r.check("guest cannot unpause (NOT_HOST)", e == Some(err::NOT_HOST), format!("{e:?}"));
    host.send(&ClientMsg::Pause(false));
    host.drain(Duration::from_millis(200));
    r.check("host unpause", !host.view.global.paused, "still paused");

    let mut bad = Client::connect(base, &code, false).expect("connect");
    bad.send_raw(vec![7; proto::MAX_CLIENT_MSG + 1]);
    let e = bad.wait_for(WAIT, error_code);
    let close = bad.wait_closed(WAIT);
    r.check("oversized frame → Error BAD_MESSAGE + close 1008", e == Some(err::BAD_MESSAGE) && close == Some(1008), format!("{e:?} close {close:?}"));
    let mut bad = Client::connect(base, &code, false).expect("connect");
    bad.send_raw(vec![0xFF, 0xFF, 0xFF]);
    let close = bad.wait_closed(WAIT);
    r.check("undecodable frame → close 1008", close == Some(1008), format!("{close:?}"));

    host.close();
    guest.close();
}

fn deathmatch(r: &mut Report, base: &str, quick: bool) {
    r.section("Deathmatch room: disconnect, pause, resume, forfeit");
    let code = random_code();
    let Some((mut host, mut guest, tokens)) = make_room(r, base, &code, "dm") else { return };
    if !start(r, &mut host, &mut guest, Mode::Deathmatch, "dm") {
        return;
    }
    host.drain(Duration::from_millis(500));
    guest.drain(Duration::from_millis(100));
    let running = host.view.tick;

    // guest drops
    guest.close();
    let ps = host.wait_for(WAIT, |m| if let ServerMsg::PeerStatus { slot, connected } = m { Some((*slot, *connected)) } else { None });
    r.check("host gets PeerStatus{slot 1, connected: false}", ps == Some((1, false)), format!("{ps:?}"));
    host.drain(Duration::from_millis(300));
    let t1 = host.view.tick;
    host.drain(Duration::from_millis(500));
    let t2 = host.view.tick;
    r.check("deathmatch pauses while the guest is away", host.view.global.paused && t1 == t2 && t1 >= running, format!("paused={} ticks {t1}→{t2}", host.view.global.paused));
    let mut intruder = Client::connect(base, &code, false).expect("connect");
    intruder.hello("intruder", None);
    let e = intruder.wait_for(WAIT, error_code);
    r.check("held seat cannot be taken by a stranger (ROOM_FULL)", e == Some(err::ROOM_FULL), format!("{e:?}"));

    // guest comes back with its resume token
    let mut back = Client::connect(base, &code, false).expect("connect");
    back.hello("guest", Some(tokens[1]));
    let w = back.wait_for(WAIT, welcome);
    r.check("resume → Welcome with the same slot and token", w.as_ref().is_some_and(|w| w.0 == 1 && w.2 == tokens[1]), format!("{w:?}"));
    let gs = back.wait_for(WAIT, game_start);
    r.check("resume → GameStart", gs.is_some_and(|g| g.0 == 1), "none");
    let first = back.wait_for(WAIT, snapshot);
    r.check("resume → full keyframe", first.as_ref().is_some_and(|s| s.full), format!("{:?}", first.map(|s| s.full)));
    let ps = host.wait_for(WAIT, |m| if let ServerMsg::PeerStatus { slot, connected } = m { Some((*slot, *connected)) } else { None });
    r.check("host gets PeerStatus{slot 1, connected: true}", ps == Some((1, true)), format!("{ps:?}"));
    host.drain(Duration::from_millis(400));
    r.check("deathmatch resumes", !host.view.global.paused && host.view.tick > t2, format!("tick {} paused {}", host.view.tick, host.view.global.paused));

    if quick {
        println!("  (skipping the 30 s forfeit check: --quick)");
        back.close();
        host.close();
        return;
    }
    back.close();
    println!("  … guest gone again, waiting for the 30 s reconnect window to expire");
    let over = host.wait_for(Duration::from_secs(40), |m| if let ServerMsg::GameOver { result, .. } = m { Some(*result) } else { None });
    r.check("after 30 s the remaining player wins (GameOver Winner(0))", over == Some(GameResult::Winner(0)), format!("{over:?}"));
    let fin = host.wait_for(WAIT, |m| lobby_state(m).filter(|l| l.3 == Phase::Finished));
    r.check("room shows the result phase with one player", fin.as_ref().is_some_and(|l| l.1 == 1 && l.0 == 0), format!("{fin:?}"));
    host.lobby(LobbyCmd::Rematch);
    let lobby = host.wait_for(WAIT, |m| lobby_state(m).filter(|l| l.3 == Phase::Lobby));
    r.check("Rematch → back to the lobby", lobby.is_some(), "no lobby state");
    host.close();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let quick = args.iter().any(|a| a == "--quick");
    let base = args.iter().find(|a| !a.starts_with("--")).cloned().unwrap_or_else(|| "ws://127.0.0.1:8787".into());
    let base = base.trim_end_matches('/').to_string();
    println!("netcheck against {base}");
    let mut r = Report::default();
    http_api(&mut r, &base);
    coop(&mut r, &base);
    deathmatch(&mut r, &base, quick);
    println!();
    if r.failed.is_empty() {
        println!("PASS: all {} checks passed", r.total);
    } else {
        println!("FAIL: {} of {} checks failed:", r.failed.len(), r.total);
        for f in &r.failed {
            println!("  - {f}");
        }
        std::process::exit(1);
    }
}
