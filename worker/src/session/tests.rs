use super::*;
use sim::proto::{LobbyCmd, encode};
use std::cell::Cell;

thread_local! {
    static RNG: Cell<u64> = const { Cell::new(0x1234_5678_9ABC_DEF1) };
}

/// Deterministic stand-in for the crypto source.
fn test_random() -> u64 {
    RNG.with(|r| {
        let mut x = r.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        r.set(x);
        x
    })
}

/// Everything the session emitted: messages per conn, and closes with their codes.
type Outbox = (Vec<(ConnId, ServerMsg)>, Vec<(ConnId, u16)>);

struct T {
    s: Session,
    now: f64,
}

impl T {
    fn new() -> T {
        let mut s = Session::new(Persisted::default(), test_random);
        s.set_code("ABCDE");
        T { s, now: 1_000_000.0 }
    }
    fn open(&mut self, create: bool) -> ConnId {
        self.s.open(create, self.now)
    }
    fn send(&mut self, c: ConnId, m: ClientMsg) {
        self.s.message(c, &encode(&m), self.now);
    }
    fn hello(&mut self, c: ConnId, resume: Option<u64>) {
        self.send(c, ClientMsg::Hello { protocol: proto::PROTOCOL_VERSION, name: format!("p{c}"), resume_token: resume });
    }
    fn lobby(&mut self, c: ConnId, cmd: LobbyCmd) {
        self.send(c, ClientMsg::Lobby(cmd));
    }
    fn drain(&mut self) -> Outbox {
        let mut msgs = Vec::new();
        let mut closes = Vec::new();
        for o in self.s.take_out() {
            match o {
                Out::Send(c, b) => msgs.push((c, proto::decode::<ServerMsg>(&b).unwrap())),
                Out::Close(c, code, _) => closes.push((c, code)),
            }
        }
        (msgs, closes)
    }
    fn msgs_for(&mut self, c: ConnId) -> Vec<ServerMsg> {
        self.drain().0.into_iter().filter(|(to, _)| *to == c).map(|(_, m)| m).collect()
    }
    fn tick(&mut self) {
        self.now += TICK_MS;
        self.s.tick(self.now);
    }
    /// Host + guest in the lobby with the given mode, both ready. Returns (host, guest, tokens).
    fn two_players(&mut self, mode: Mode) -> (ConnId, ConnId, [u64; 2]) {
        let h = self.open(true);
        self.hello(h, None);
        let g = self.open(false);
        self.hello(g, None);
        let mut tokens = [0; 2];
        for (to, m) in self.drain().0 {
            if let ServerMsg::Welcome { slot, resume_token, .. } = m {
                assert_eq!(to, if slot == 0 { h } else { g });
                tokens[slot as usize] = resume_token;
            }
        }
        self.lobby(h, LobbyCmd::SetSettings(Settings { mode, ..default_settings() }));
        self.lobby(h, LobbyCmd::Ready(true));
        self.lobby(g, LobbyCmd::Ready(true));
        self.drain();
        (h, g, tokens)
    }
}

fn error_code(msgs: &[ServerMsg]) -> Option<u16> {
    msgs.iter().find_map(|m| if let ServerMsg::Error { code, .. } = m { Some(*code) } else { None })
}

fn snapshots(msgs: &[ServerMsg]) -> Vec<&sim::snapshot::Snapshot> {
    msgs.iter().filter_map(|m| if let ServerMsg::Snapshot(s) = m { Some(&**s) } else { None }).collect()
}

#[test]
fn create_join_full_and_not_found() {
    let mut t = T::new();
    // plain join of an unclaimed, empty room
    let c = t.open(false);
    t.hello(c, None);
    let (msgs, closes) = t.drain();
    assert_eq!(error_code(&msgs.into_iter().map(|m| m.1).collect::<Vec<_>>()), Some(err::NOT_FOUND));
    assert_eq!(closes, vec![(c, CLOSE_NORMAL)]);

    // create
    let h = t.open(true);
    t.hello(h, None);
    let m = t.msgs_for(h);
    assert!(matches!(m[0], ServerMsg::Welcome { slot: 0, ref code, .. } if code == "ABCDE"));
    assert!(matches!(m[1], ServerMsg::LobbyState { host: 0, phase: Phase::Lobby, .. }));

    // a second create of the same code is refused
    let c2 = t.open(true);
    t.hello(c2, None);
    assert_eq!(error_code(&t.msgs_for(c2)), Some(err::ROOM_FULL));

    // join → slot 1, both get the lobby
    let g = t.open(false);
    t.hello(g, None);
    let (msgs, _) = t.drain();
    assert!(msgs.iter().any(|(to, m)| *to == g && matches!(m, ServerMsg::Welcome { slot: 1, .. })));
    let lobby_h = msgs.iter().filter(|(to, m)| *to == h && matches!(m, ServerMsg::LobbyState { .. })).count();
    assert_eq!(lobby_h, 1);

    // third player: full
    let x = t.open(false);
    t.hello(x, None);
    assert_eq!(error_code(&t.msgs_for(x)), Some(err::ROOM_FULL));
    assert_eq!(t.s.info(t.now), RoomInfo { exists: true, players: 2, phase: "lobby" });
}

#[test]
fn claim_lets_first_plain_joiner_host_and_expires() {
    let mut t = T::new();
    assert!(t.s.claim("ABCDE", t.now));
    assert!(!t.s.claim("ABCDE", t.now), "claimed twice");
    assert!(t.s.info(t.now).exists);
    let h = t.open(false);
    t.hello(h, None);
    assert!(matches!(t.msgs_for(h)[0], ServerMsg::Welcome { slot: 0, .. }));
    assert_eq!(t.s.persisted().claimed_at, None);

    let mut t = T::new();
    assert!(t.s.claim("ABCDE", t.now));
    t.now += CLAIM_TTL_MS + 1.0;
    assert!(!t.s.info(t.now).exists);
    let c = t.open(false);
    t.hello(c, None);
    assert_eq!(error_code(&t.msgs_for(c)), Some(err::NOT_FOUND));
}

#[test]
fn host_migrates_when_host_leaves_lobby() {
    let mut t = T::new();
    let (h, g, _) = t.two_players(Mode::Coop);
    t.s.closed(h, t.now);
    let m = t.msgs_for(g);
    assert!(matches!(&m[0], ServerMsg::LobbyState { host: 1, players: [None, Some(_)], .. }));
    // the new host may change settings; a newcomer takes the free slot 0 as a guest
    t.lobby(g, LobbyCmd::SetSettings(Settings { mode: Mode::Deathmatch, ..default_settings() }));
    assert!(error_code(&t.msgs_for(g)).is_none());
    let n = t.open(false);
    t.hello(n, None);
    assert!(matches!(t.msgs_for(n)[0], ServerMsg::Welcome { slot: 0, .. }));
    t.lobby(n, LobbyCmd::Start);
    assert_eq!(error_code(&t.msgs_for(n)), Some(err::NOT_HOST));
    // everyone leaves → room resets
    t.s.closed(g, t.now);
    t.s.closed(n, t.now);
    assert!(!t.s.info(t.now).exists);
    assert!(!t.s.has_conns());
}

#[test]
fn settings_are_validated_and_speed_forced() {
    let mut t = T::new();
    let (h, g, _) = t.two_players(Mode::Coop);
    t.lobby(g, LobbyCmd::SetSettings(default_settings()));
    assert_eq!(error_code(&t.msgs_for(g)), Some(err::NOT_HOST));
    t.lobby(h, LobbyCmd::SetSettings(Settings { mode: Mode::Single, ..default_settings() }));
    assert_eq!(error_code(&t.msgs_for(h)), Some(err::BAD_MESSAGE));
    t.lobby(h, LobbyCmd::SetSettings(Settings { mode: Mode::Coop, map: 200, ..default_settings() }));
    assert_eq!(error_code(&t.msgs_for(h)), Some(err::BAD_MESSAGE));
    t.lobby(h, LobbyCmd::SetSettings(Settings { mode: Mode::Deathmatch, speed: 2, map: 1, death_limit: 9, ..default_settings() }));
    let s = &t.s.persisted().settings;
    assert_eq!((s.mode, s.speed, s.map, s.death_limit), (Mode::Deathmatch, 1, 1, 3));
}

#[test]
fn coop_game_flow_snapshots_and_acks() {
    let mut t = T::new();
    let (h, g, _) = t.two_players(Mode::Coop);
    t.lobby(h, LobbyCmd::Start);
    let (msgs, _) = t.drain();
    let starts: Vec<_> = msgs.iter().filter_map(|(to, m)| if let ServerMsg::GameStart { your_slot, tick_hz, settings, .. } = m { Some((*to, *your_slot, *tick_hz, settings.speed)) } else { None }).collect();
    assert_eq!(starts, vec![(h, 0, 25, 1), (g, 1, 25, 1)]);
    assert!(t.s.game_running());

    // first snapshot is a full keyframe, then deltas
    t.tick();
    let m = t.msgs_for(h);
    let s = snapshots(&m);
    assert!(s[0].full && !s[0].spawned.is_empty() && s[0].global.is_some());
    t.tick();
    let m = t.msgs_for(h);
    assert!(!snapshots(&m)[0].full);

    // inputs are acknowledged one per tick
    for seq in 1..=3 {
        t.send(h, ClientMsg::Input(InputFrame { seq, buttons: btn::RIGHT, ..Default::default() }));
    }
    let mut acks = Vec::new();
    for _ in 0..4 {
        t.tick();
        let m = t.msgs_for(h);
        acks.push(snapshots(&m)[0].ack_seq);
    }
    assert_eq!(acks, vec![1, 2, 3, 3]);

    // host-only pause shows up in the global state
    t.send(g, ClientMsg::Pause(true));
    assert_eq!(error_code(&t.msgs_for(g)), Some(err::NOT_HOST));
    t.send(h, ClientMsg::Pause(true));
    t.tick();
    let m = t.msgs_for(h);
    assert!(snapshots(&m)[0].global.as_ref().is_some_and(|gl| gl.paused));

    // ping
    t.send(g, ClientMsg::Ping { t_client_ms: 77 });
    assert!(matches!(t.msgs_for(g)[0], ServerMsg::Pong { t_client_ms: 77, server_tick } if server_tick > 0));
}

#[test]
fn coop_disconnect_resume_and_release() {
    let mut t = T::new();
    let (h, g, tokens) = t.two_players(Mode::Coop);
    t.lobby(h, LobbyCmd::Start);
    t.tick();
    t.drain();
    t.s.closed(g, t.now);
    assert!(t.msgs_for(h).contains(&ServerMsg::PeerStatus { slot: 1, connected: false }));
    // co-op keeps running for the remaining player
    let tick0 = t.s.game.as_ref().unwrap().world.tick;
    t.tick();
    assert_eq!(t.s.game.as_ref().unwrap().world.tick, tick0 + 1);

    // resume with the token: same slot, GameStart, then a full keyframe
    let g2 = t.open(false);
    t.hello(g2, Some(tokens[1]));
    let m = t.msgs_for(g2);
    assert!(matches!(m[0], ServerMsg::Welcome { slot: 1, resume_token, .. } if resume_token == tokens[1]));
    assert!(m.iter().any(|m| matches!(m, ServerMsg::GameStart { your_slot: 1, .. })));
    t.tick();
    let m = t.msgs_for(g2);
    assert!(snapshots(&m)[0].full);

    // gone for good: after 30 s the seat is released and co-op continues solo
    t.s.closed(g2, t.now);
    t.drain();
    t.now += RECONNECT_HOLD_MS;
    t.tick();
    assert!(t.s.game_running());
    assert!(t.s.persisted().seats[1].is_none());
    let g3 = t.open(false);
    t.hello(g3, Some(tokens[1]));
    // the stale token is ignored; the player drops into the free co-op seat as a new guest
    assert!(t.msgs_for(g3).iter().any(|m| matches!(m, ServerMsg::Welcome { slot: 1, resume_token, .. } if *resume_token != tokens[1])));
}

#[test]
fn deathmatch_needs_two_pauses_on_disconnect_and_forfeits() {
    let mut t = T::new();
    let h = t.open(true);
    t.hello(h, None);
    t.lobby(h, LobbyCmd::SetSettings(Settings { mode: Mode::Deathmatch, ..default_settings() }));
    t.lobby(h, LobbyCmd::Start);
    assert_eq!(error_code(&t.msgs_for(h)), Some(err::BAD_MESSAGE));

    let mut t = T::new();
    let (h, g, _) = t.two_players(Mode::Deathmatch);
    t.lobby(h, LobbyCmd::Start);
    t.tick();
    t.drain();
    t.s.closed(g, t.now);
    t.drain();
    let tick0 = t.s.game.as_ref().unwrap().world.tick;
    t.tick();
    let m = t.msgs_for(h);
    assert!(snapshots(&m)[0].global.as_ref().is_some_and(|gl| gl.paused));
    assert_eq!(t.s.game.as_ref().unwrap().world.tick, tick0, "deathmatch is frozen while waiting");

    // nobody may join a running deathmatch
    let x = t.open(false);
    t.hello(x, None);
    assert_eq!(error_code(&t.msgs_for(x)), Some(err::ROOM_FULL));

    t.now += RECONNECT_HOLD_MS;
    t.tick();
    let m = t.msgs_for(h);
    assert!(m.iter().any(|m| matches!(m, ServerMsg::GameOver { result: GameResult::Winner(0), .. })));
    assert!(m.iter().any(|m| matches!(m, ServerMsg::LobbyState { phase: Phase::Finished, players: [Some(_), None], .. })));
    assert!(!t.s.game_running());

    // rematch → lobby, ready cleared
    t.lobby(h, LobbyCmd::Rematch);
    let m = t.msgs_for(h);
    assert!(matches!(&m[0], ServerMsg::LobbyState { phase: Phase::Lobby, players: [Some(p), None], .. } if !p.ready));
}

#[test]
fn bad_messages_are_kicked() {
    let mut t = T::new();
    let h = t.open(true);
    t.hello(h, None);
    t.drain();
    t.s.message(h, &[0xFF; 3], t.now);
    let (msgs, closes) = t.drain();
    assert!(matches!(msgs[0].1, ServerMsg::Error { code: err::BAD_MESSAGE, .. }));
    assert_eq!(closes, vec![(h, CLOSE_POLICY)]);
    assert!(!t.s.info(t.now).exists, "lobby seat freed");

    let h = t.open(true);
    t.hello(h, None);
    t.drain();
    t.s.message(h, &vec![0; proto::MAX_CLIENT_MSG + 1], t.now);
    assert_eq!(t.drain().1, vec![(h, CLOSE_POLICY)]);

    let h = t.open(true);
    t.s.text(h, t.now);
    assert_eq!(t.drain().1, vec![(h, CLOSE_POLICY)]);

    let h = t.open(true);
    for i in 0..=MAX_MSGS_PER_SEC {
        t.send(h, ClientMsg::Ping { t_client_ms: i });
    }
    assert_eq!(t.drain().1, vec![(h, CLOSE_POLICY)]);

    let h = t.open(true);
    t.send(h, ClientMsg::Hello { protocol: 999, name: "x".into(), resume_token: None });
    assert!(matches!(t.drain().0[0].1, ServerMsg::Error { code: err::BAD_PROTOCOL, .. }));
}

#[test]
fn jitter_buffer_merges_without_losing_edges() {
    let mut n = ClientNet::default();
    for seq in 1..=6u32 {
        let buttons = if seq == 1 { btn::FIRE_PRESSED | btn::FIRE_HELD } else { btn::FIRE_HELD };
        n.push(InputFrame { seq, buttons, ..Default::default() });
    }
    assert_eq!(n.buf.len(), JITTER_MAX);
    let f = n.pop().unwrap();
    assert_eq!(f.seq, 3);
    assert!(f.buttons & btn::FIRE_PRESSED != 0, "press edge from frame 1 survives the merge");
    // a standing backlog drains towards the target depth
    for seq in 7..100u32 {
        n.push(InputFrame { seq, ..Default::default() });
        n.pop();
    }
    assert!(n.buf.len() <= JITTER_TARGET + 1);
}

#[test]
fn restore_after_hibernation_drops_dead_seats() {
    let mut t = T::new();
    let (h, _g, _) = t.two_players(Mode::Coop);
    let p = t.s.persisted().clone();
    // only the guest's socket survived; the host's went away while hibernated
    let live = [(p.seats[1].as_ref().unwrap().conn.unwrap(), false)];
    let mut s = Session::restore(p, &live, t.now, test_random);
    assert!(s.take_dirty());
    assert!(s.persisted().seats[0].is_none());
    assert_eq!(s.persisted().host, 1);
    let _ = h;
    // the persisted form round-trips through JSON (what the Durable Object stores)
    let json = serde_json::to_string(s.persisted()).unwrap();
    assert_eq!(&serde_json::from_str::<Persisted>(&json).unwrap(), s.persisted());
}
