//! Platform services: WebSocket transport, clipboard, page URL. Browser builds go through the
//! `net_bridge.js` miniquad plugin; native builds use tungstenite on a background thread.

#[cfg(target_arch = "wasm32")]
mod imp {
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn dg_ws_open(ptr: *const u8, len: usize) -> i32;
        fn dg_ws_state(id: i32) -> i32;
        fn dg_ws_send(id: i32, ptr: *const u8, len: usize) -> i32;
        fn dg_ws_peek(id: i32) -> i32;
        fn dg_ws_recv(id: i32, ptr: *mut u8, cap: usize) -> i32;
        fn dg_ws_close(id: i32);
        fn dg_clipboard_write(ptr: *const u8, len: usize);
        fn dg_location(kind: i32, ptr: *mut u8, cap: usize) -> i32;
        fn dg_set_room(ptr: *const u8, len: usize);
    }

    /// Lets the JS plugin loader verify the plugin version.
    #[unsafe(no_mangle)]
    pub extern "C" fn deadgrid_net_crate_version() -> u32 {
        1
    }

    pub struct Socket(i32);

    impl Socket {
        pub fn connect(url: &str) -> Socket {
            Socket(unsafe { dg_ws_open(url.as_ptr(), url.len()) })
        }
        pub fn state(&self) -> super::SockState {
            match unsafe { dg_ws_state(self.0) } {
                0 => super::SockState::Connecting,
                1 => super::SockState::Open,
                _ => super::SockState::Closed,
            }
        }
        pub fn send(&mut self, data: &[u8]) {
            unsafe { dg_ws_send(self.0, data.as_ptr(), data.len()) };
        }
        pub fn recv(&mut self) -> Option<Vec<u8>> {
            let n = unsafe { dg_ws_peek(self.0) };
            if n < 0 {
                return None;
            }
            let mut buf = vec![0u8; n as usize];
            let got = unsafe { dg_ws_recv(self.0, buf.as_mut_ptr(), buf.len()) };
            if got < 0 {
                return None;
            }
            buf.truncate(got as usize);
            Some(buf)
        }
    }

    impl Drop for Socket {
        fn drop(&mut self) {
            unsafe { dg_ws_close(self.0) };
        }
    }

    pub fn clipboard_write(s: &str) {
        unsafe { dg_clipboard_write(s.as_ptr(), s.len()) };
    }

    fn location(kind: i32) -> String {
        let mut buf = vec![0u8; 512];
        let n = unsafe { dg_location(kind, buf.as_mut_ptr(), buf.len()) };
        if n < 0 {
            return String::new();
        }
        buf.truncate(n as usize);
        String::from_utf8(buf).unwrap_or_default()
    }

    /// `ws://host` / `wss://host` derived from the page origin.
    pub fn server_base() -> String {
        let o = location(0);
        if let Some(rest) = o.strip_prefix("https://") {
            format!("wss://{rest}")
        } else if let Some(rest) = o.strip_prefix("http://") {
            format!("ws://{rest}")
        } else {
            "ws://127.0.0.1:8787".to_string()
        }
    }

    pub fn page_origin() -> String {
        location(0)
    }

    pub fn room_param() -> Option<String> {
        let r = location(1);
        if r.is_empty() { None } else { Some(r) }
    }

    pub fn set_room_param(code: &str) {
        unsafe { dg_set_room(code.as_ptr(), code.len()) };
    }

    /// `?solo=<map>` dev quick-start.
    pub fn solo_param() -> Option<u8> {
        location(2).parse().ok()
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::net::TcpStream;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tungstenite::stream::MaybeTlsStream;
    use tungstenite::{Message, WebSocket};

    pub struct Socket {
        out: Sender<Vec<u8>>,
        inp: Receiver<Vec<u8>>,
        state: Arc<Mutex<super::SockState>>,
    }

    fn set_timeout(ws: &mut WebSocket<MaybeTlsStream<TcpStream>>) {
        if let MaybeTlsStream::Plain(s) = ws.get_mut() {
            let _ = s.set_read_timeout(Some(Duration::from_millis(5)));
            let _ = s.set_nodelay(true);
        }
    }

    impl Socket {
        pub fn connect(url: &str) -> Socket {
            let (out_tx, out_rx) = channel::<Vec<u8>>();
            let (in_tx, in_rx) = channel::<Vec<u8>>();
            let state = Arc::new(Mutex::new(super::SockState::Connecting));
            let st = state.clone();
            let url = url.to_string();
            std::thread::spawn(move || {
                let set = |s: super::SockState| *st.lock().expect("state lock") = s;
                let Ok((mut ws, _)) = tungstenite::connect(url.as_str()) else {
                    set(super::SockState::Closed);
                    return;
                };
                set_timeout(&mut ws);
                set(super::SockState::Open);
                loop {
                    while let Ok(m) = out_rx.try_recv() {
                        if ws.send(Message::binary(m)).is_err() {
                            set(super::SockState::Closed);
                            return;
                        }
                    }
                    match ws.read() {
                        Ok(Message::Binary(b)) => {
                            if in_tx.send(b.to_vec()).is_err() {
                                return;
                            }
                        }
                        Ok(Message::Close(_)) => {
                            set(super::SockState::Closed);
                            return;
                        }
                        Ok(_) => {}
                        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                        Err(_) => {
                            set(super::SockState::Closed);
                            return;
                        }
                    }
                }
            });
            Socket { out: out_tx, inp: in_rx, state }
        }
        pub fn state(&self) -> super::SockState {
            *self.state.lock().expect("state lock")
        }
        pub fn send(&mut self, data: &[u8]) {
            let _ = self.out.send(data.to_vec());
        }
        pub fn recv(&mut self) -> Option<Vec<u8>> {
            self.inp.try_recv().ok()
        }
    }

    pub fn clipboard_write(s: &str) {
        println!("room link: {s}");
    }

    pub fn server_base() -> String {
        std::env::var("DEADGRID_SERVER").unwrap_or_else(|_| "ws://127.0.0.1:8787".to_string())
    }

    pub fn page_origin() -> String {
        server_base().replacen("ws", "http", 1)
    }

    pub fn room_param() -> Option<String> {
        std::env::args().skip(1).find_map(|a| a.strip_prefix("--room=").map(str::to_string))
    }

    pub fn set_room_param(_code: &str) {}

    pub fn solo_param() -> Option<u8> {
        std::env::args().skip(1).find_map(|a| a.strip_prefix("--solo=").and_then(|v| v.parse().ok()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SockState {
    Connecting,
    Open,
    Closed,
}

pub use imp::*;
