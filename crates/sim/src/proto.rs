//! Wire protocol between browser/native clients and the Durable Object room (SPEC §3.2-3.3).
//! WebSocket binary frames, `bincode` 2 (serde, standard config) of `ClientMsg` / `ServerMsg`.

use crate::input::InputFrame;
use crate::snapshot::Snapshot;
use crate::world::{GameResult, Settings};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_CLIENT_MSG: usize = 1024;
pub const NAME_MAX: usize = 16;

/// Room-code alphabet: no 0/O, 1/I/L.
pub const CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
pub const CODE_LEN: usize = 5;

/// Build a room code from 64 random bits.
pub fn make_code(mut r: u64) -> String {
    let n = CODE_ALPHABET.len() as u64;
    (0..CODE_LEN)
        .map(|_| {
            let c = CODE_ALPHABET[(r % n) as usize] as char;
            r /= n;
            c
        })
        .collect()
}

/// Normalise user input ("ab cd3" → "ABCD3"); None if it is not a valid code.
pub fn normalize_code(s: &str) -> Option<String> {
    let c: String = s.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
    if c.len() == CODE_LEN && c.bytes().all(|b| CODE_ALPHABET.contains(&b)) { Some(c) } else { None }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LobbyCmd {
    /// Host only. Online games always run at Normal speed.
    SetSettings(Settings),
    Ready(bool),
    /// Host only.
    Start,
    /// Return to the lobby after a game.
    Rematch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ClientMsg {
    Hello { protocol: u16, name: String, resume_token: Option<u64> },
    Lobby(LobbyCmd),
    Input(InputFrame),
    Ping { t_client_ms: u32 },
    /// Host only.
    Pause(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbyPlayer {
    pub name: String,
    pub ready: bool,
    pub connected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Lobby,
    Playing,
    Finished,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ServerMsg {
    Welcome { protocol: u16, slot: u8, code: String, resume_token: u64 },
    LobbyState { host: u8, players: [Option<LobbyPlayer>; 2], settings: Settings, phase: Phase },
    GameStart { seed: u64, settings: Settings, your_slot: u8, tick_hz: u8 },
    Snapshot(Box<Snapshot>),
    GameOver { result: GameResult, score: u64 },
    PeerStatus { slot: u8, connected: bool },
    Pong { t_client_ms: u32, server_tick: u32 },
    Error { code: u16, msg: String },
}

pub mod err {
    pub const ROOM_FULL: u16 = 1;
    pub const BAD_PROTOCOL: u16 = 2;
    pub const NOT_HOST: u16 = 3;
    pub const BAD_MESSAGE: u16 = 4;
    pub const NOT_FOUND: u16 = 5;
}

fn cfg() -> bincode::config::Configuration {
    bincode::config::standard()
}

pub fn encode<T: Serialize>(m: &T) -> Vec<u8> {
    bincode::serde::encode_to_vec(m, cfg()).expect("encode")
}

pub fn decode<T: DeserializeOwned>(b: &[u8]) -> Result<T, String> {
    bincode::serde::decode_from_slice(b, cfg()).map(|(v, _)| v).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Event, MsgColor};
    use crate::input::WeaponCmd;
    use crate::snapshot::{EntityState, GlobalState, PlayerState};
    use crate::world::Mode;

    fn rt_c(m: ClientMsg) {
        let b = encode(&m);
        assert!(b.len() <= MAX_CLIENT_MSG);
        assert_eq!(decode::<ClientMsg>(&b).unwrap(), m);
    }
    fn rt_s(m: ServerMsg) {
        assert_eq!(decode::<ServerMsg>(&encode(&m)).unwrap(), m);
    }

    #[test]
    fn client_messages_roundtrip() {
        rt_c(ClientMsg::Hello { protocol: PROTOCOL_VERSION, name: "Ana".into(), resume_token: Some(42) });
        rt_c(ClientMsg::Lobby(LobbyCmd::SetSettings(Settings { mode: Mode::Deathmatch, ..Default::default() })));
        rt_c(ClientMsg::Lobby(LobbyCmd::Ready(true)));
        rt_c(ClientMsg::Lobby(LobbyCmd::Start));
        rt_c(ClientMsg::Lobby(LobbyCmd::Rematch));
        rt_c(ClientMsg::Input(InputFrame { seq: 9, buttons: 0b1010_0101, aim: 40000, aim_dist: 900, weapon: WeaponCmd::Select(3) }));
        rt_c(ClientMsg::Input(InputFrame { weapon: WeaponCmd::Prev, ..Default::default() }));
        rt_c(ClientMsg::Ping { t_client_ms: 123456 });
        rt_c(ClientMsg::Pause(true));
    }

    #[test]
    fn server_messages_roundtrip() {
        rt_s(ServerMsg::Welcome { protocol: 1, slot: 1, code: "ABCDE".into(), resume_token: 7 });
        rt_s(ServerMsg::LobbyState {
            host: 0,
            players: [Some(LobbyPlayer { name: "a".into(), ready: true, connected: true }), None],
            settings: Settings::default(),
            phase: Phase::Lobby,
        });
        rt_s(ServerMsg::GameStart { seed: 99, settings: Settings::default(), your_slot: 0, tick_hz: 25 });
        let e = EntityState { uid: 5, class: 1, x: 300, y: 400, z: -2, angle: 7, anim: 1, frame: 3, life: 200, alpha: 255, flags: 1, owner: 255, radius: 28 };
        rt_s(ServerMsg::Snapshot(Box::new(Snapshot {
            tick: 10,
            full: true,
            ack_seq: 4,
            spawned: vec![e],
            updated: vec![e],
            removed: vec![1, 2],
            players: [Some(PlayerState { slot: 0, life: 150.0, ..Default::default() }), None],
            global: Some(GlobalState { score: 12345, multiplier: 7, ..Default::default() }),
            events: vec![Event::Message { text: "hi".into(), color: MsgColor::Upgrade }, Event::Flash],
        })));
        rt_s(ServerMsg::GameOver { result: GameResult::Winner(1), score: 0 });
        rt_s(ServerMsg::PeerStatus { slot: 1, connected: false });
        rt_s(ServerMsg::Pong { t_client_ms: 1, server_tick: 2 });
        rt_s(ServerMsg::Error { code: err::ROOM_FULL, msg: "full".into() });
    }

    #[test]
    fn room_codes() {
        for i in 0..1000u64 {
            let c = make_code(i.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            assert_eq!(c.len(), CODE_LEN);
            assert_eq!(normalize_code(&c.to_lowercase()), Some(c.clone()));
            assert!(!c.contains(['0', 'O', '1', 'I', 'L']));
        }
        assert_eq!(normalize_code(" ab-cd 3 "), Some("ABCD3".into()));
        assert_eq!(normalize_code("ABCD0"), None);
        assert_eq!(normalize_code("ABC"), None);
    }
}
