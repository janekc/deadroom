//! Online session transport: connects to the room Durable Object and speaks `sim::proto`.

use crate::platform::{SockState, Socket, server_base};
use sim::proto::{ClientMsg, PROTOCOL_VERSION, ServerMsg, decode, encode};

pub struct NetClient {
    sock: Socket,
    pub creating: bool,
    hello_sent: bool,
    pub name: String,
    pub resume_token: Option<u64>,
    pub rtt_ms: f64,
    last_ping: f64,
    pub closed_reason: Option<String>,
}

impl NetClient {
    pub fn connect(code: &str, creating: bool, name: &str, resume_token: Option<u64>) -> NetClient {
        let url = format!("{}/api/rooms/{}/ws{}", server_base(), code, if creating { "?create=1" } else { "" });
        NetClient {
            sock: Socket::connect(&url),
            creating,
            hello_sent: false,
            name: name.to_string(),
            resume_token,
            rtt_ms: 0.0,
            last_ping: -10.0,
            closed_reason: None,
        }
    }

    pub fn state(&self) -> SockState {
        self.sock.state()
    }

    pub fn send(&mut self, m: &ClientMsg) {
        if self.sock.state() == SockState::Open {
            self.sock.send(&encode(m));
        }
    }

    /// Pump the socket: send Hello once open, periodic pings; returns decoded server messages.
    pub fn poll(&mut self, now: f64) -> Vec<ServerMsg> {
        if self.sock.state() == SockState::Open && !self.hello_sent {
            self.hello_sent = true;
            let hello = ClientMsg::Hello { protocol: PROTOCOL_VERSION, name: self.name.clone(), resume_token: self.resume_token };
            self.send(&hello);
        }
        if self.hello_sent && now - self.last_ping > 2.0 {
            self.last_ping = now;
            let t = ((now * 1000.0) as u64 % u32::MAX as u64) as u32;
            self.send(&ClientMsg::Ping { t_client_ms: t });
        }
        let mut out = Vec::new();
        while let Some(b) = self.sock.recv() {
            match decode::<ServerMsg>(&b) {
                Ok(ServerMsg::Pong { t_client_ms, server_tick }) => {
                    let t = ((now * 1000.0) as u64 % u32::MAX as u64) as u32;
                    self.rtt_ms = t.wrapping_sub(t_client_ms) as f64;
                    out.push(ServerMsg::Pong { t_client_ms, server_tick });
                }
                Ok(m) => out.push(m),
                Err(e) => self.closed_reason = Some(format!("protocol error: {e}")),
            }
        }
        if self.sock.state() == SockState::Closed && self.closed_reason.is_none() {
            self.closed_reason = Some(if self.hello_sent { "connection closed".into() } else { "could not connect to server".into() });
        }
        out
    }
}
