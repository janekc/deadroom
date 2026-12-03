//! Durable Object `Room`: one instance per room code (`ROOMS.idFromName(code)`).
//!
//! Lifecycle (the subtle part):
//! - Sockets use the **hibernation API** (`state.accept_web_socket`), so an idle lobby can be
//!   evicted from memory while clients stay connected. Lobby state is therefore written to DO
//!   storage after every change, and each socket carries its connection id in its attachment.
//!   When the runtime recreates the object, the constructor reloads both inside
//!   `blockConcurrencyWhile`, before any event is delivered.
//! - While a game runs, a `setTimeout`-driven loop (`worker::Delay` inside `spawn_local`) ticks
//!   the world at 25 Hz. A pending timer makes the object ineligible for hibernation, and the
//!   clients' 25 Hz input traffic keeps it busy, so the in-memory `World` stays resident. The
//!   loop exits when the game ends (or every seat is released); the object may hibernate again.
//! - When the last socket is gone, a storage alarm 5 min out wipes the room (a `POST`-claimed
//!   room that nobody joins gets one 10 min out). The alarm handler re-checks that the room is
//!   still empty, so a stale alarm is harmless.
//!
//! All state lives in one `Rc<RefCell<Inner>>` shared with the tick loop. Borrows are never held
//! across an `.await`: every handler mutates synchronously, flushes the session's outbox to the
//! sockets, and only then awaits the storage write.

use crate::random_u64;
use crate::session::{CLAIM_TTL_MS, ConnId, EMPTY_TTL_MS, Out, Persisted, Session, TICK_MS};
use serde::{Deserialize, Serialize};
use sim::proto::normalize_code;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;
use worker::*;

/// Storage key of the JSON-encoded [`Persisted`] lobby.
const STATE_KEY: &str = "room";
/// At most this many ticks per timer wake-up (one due + one catch-up); older lateness is dropped,
/// like the original's frame cap (SPEC §1.1, §3.4).
const MAX_TICKS_PER_WAKE: u32 = 2;

/// Stored on each hibernatable socket so it can be matched to its seat after a wake-up.
#[derive(Serialize, Deserialize)]
struct Attachment {
    conn: ConnId,
    create: bool,
}

struct Inner {
    session: Session,
    sockets: HashMap<ConnId, WebSocket>,
    loop_running: bool,
    /// Storage holds room state (so a cleanup alarm is needed once the room empties).
    stored: bool,
}

impl Inner {
    /// Execute the session's queued socket actions. Returns the lobby JSON if it must be saved.
    fn flush(&mut self) -> Option<String> {
        for out in self.session.take_out() {
            match out {
                Out::Send(conn, bytes) => {
                    if let Some(ws) = self.sockets.get(&conn) {
                        // fails only if the peer is already gone; its close event follows
                        let _ = ws.send_with_bytes(&bytes);
                    }
                }
                Out::Close(conn, code, reason) => {
                    if let Some(ws) = self.sockets.remove(&conn) {
                        let _ = ws.close(Some(code), Some(reason));
                    }
                }
            }
        }
        let json = self.session.take_dirty().then(|| serde_json::to_string(self.session.persisted()).expect("room state serializes"));
        self.stored |= json.is_some();
        json
    }

    /// Nobody is connected, no game holds seats, but storage has something to clean up.
    fn needs_cleanup(&self) -> bool {
        self.stored && !self.session.has_conns() && !self.session.game_running()
    }
}

fn now_ms() -> f64 {
    Date::now().as_millis() as f64
}

fn attachment(ws: &WebSocket) -> Option<Attachment> {
    ws.deserialize_attachment::<Attachment>().ok().flatten()
}

#[durable_object]
pub struct Room {
    state: Rc<State>,
    inner: Rc<RefCell<Inner>>,
}

impl Room {
    async fn save(&self, json: Option<String>) -> Result<()> {
        save(&self.state, json).await
    }

    /// Run one synchronous session step, push its output to the sockets, persist if needed.
    async fn apply(&self, f: impl FnOnce(&mut Session)) -> Result<()> {
        let json = {
            let mut inner = self.inner.borrow_mut();
            f(&mut inner.session);
            inner.flush()
        };
        self.save(json).await
    }

    /// Start the tick loop if a game is running and no loop is.
    fn ensure_loop(&self) {
        let mut inner = self.inner.borrow_mut();
        if inner.loop_running || !inner.session.game_running() {
            return;
        }
        inner.loop_running = true;
        wasm_bindgen_futures::spawn_local(run_loop(self.state.clone(), self.inner.clone()));
    }

    /// Schedule the cleanup alarm if nobody is connected and no game holds seats.
    async fn arm_cleanup_if_empty(&self) -> Result<()> {
        let empty = self.inner.borrow().needs_cleanup();
        if empty {
            self.state.storage().set_alarm(Duration::from_millis(EMPTY_TTL_MS as u64)).await?;
        }
        Ok(())
    }

    async fn socket_gone(&self, ws: &WebSocket) -> Result<()> {
        if let Some(a) = attachment(ws) {
            let now = now_ms();
            self.apply(|s| s.closed(a.conn, now)).await?;
            self.inner.borrow_mut().sockets.remove(&a.conn);
        }
        self.arm_cleanup_if_empty().await
    }

    async fn accept_socket(&self, code: &str, create: bool) -> Result<Response> {
        let pair = WebSocketPair::new()?;
        self.state.accept_web_socket(&pair.server);
        let json = {
            let mut inner = self.inner.borrow_mut();
            inner.session.set_code(code);
            let conn = inner.session.open(create, now_ms());
            pair.server.serialize_attachment(Attachment { conn, create })?;
            inner.sockets.insert(conn, pair.server);
            inner.flush()
        };
        self.save(json).await?;
        Response::from_websocket(pair.client)
    }
}

async fn save(state: &State, json: Option<String>) -> Result<()> {
    match json {
        Some(j) => state.storage().put(STATE_KEY, j).await,
        None => Ok(()),
    }
}

/// Fixed 25 Hz loop: a self-rescheduling timer with a drift-correcting accumulator on
/// `Date.now()`. Runs until the session reports that no game is running.
async fn run_loop(state: Rc<State>, inner: Rc<RefCell<Inner>>) {
    let mut last = now_ms();
    let mut acc = 0.0;
    loop {
        // sleep until the next tick is due (the timer may fire late; the accumulator absorbs it)
        let wait = (TICK_MS - acc).max(0.0).ceil() as u64;
        Delay::from(Duration::from_millis(wait)).await;
        let now = now_ms();
        acc += (now - last).max(0.0);
        last = now;
        let (json, running) = {
            let mut i = inner.borrow_mut();
            let mut ran = 0;
            while acc >= TICK_MS && ran < MAX_TICKS_PER_WAKE && i.session.game_running() {
                i.session.tick(now);
                acc -= TICK_MS;
                ran += 1;
            }
            if acc >= TICK_MS {
                acc %= TICK_MS; // too far behind: drop the backlog instead of fast-forwarding
            }
            let json = i.flush();
            let running = i.session.game_running();
            if !running {
                i.loop_running = false;
            }
            (json, running)
        };
        if let Err(e) = save(&state, json).await {
            console_error!("room: saving state failed: {e}");
        }
        if !running {
            let empty = inner.borrow().needs_cleanup();
            if empty && let Err(e) = state.storage().set_alarm(Duration::from_millis(EMPTY_TTL_MS as u64)).await {
                console_error!("room: setting cleanup alarm failed: {e}");
            }
            return;
        }
    }
}

impl DurableObject for Room {
    fn new(state: State, _env: Env) -> Self {
        let state = Rc::new(state);
        let inner = Rc::new(RefCell::new(Inner {
            session: Session::new(Persisted::default(), random_u64),
            sockets: HashMap::new(),
            loop_running: false,
            stored: false,
        }));
        // Reload the lobby and re-associate hibernated sockets before any event is delivered
        // (the gate closes when `block_concurrency_while` is called; the future is not awaited).
        let (st, inn) = (state.clone(), inner.clone());
        let _init = state.block_concurrency_while(async move {
            let stored: Option<String> = st.storage().get(STATE_KEY).await?;
            let had_state = stored.is_some();
            let persisted = stored.and_then(|j| serde_json::from_str::<Persisted>(&j).ok()).unwrap_or_default();
            let mut live = Vec::new();
            let mut sockets = HashMap::new();
            for ws in st.get_websockets() {
                match attachment(&ws) {
                    Some(a) => {
                        live.push((a.conn, a.create));
                        sockets.insert(a.conn, ws);
                    }
                    None => {
                        let _ = ws.close(Some(1011), Some("lost session"));
                    }
                }
            }
            let json = {
                let mut i = inn.borrow_mut();
                i.session = Session::restore(persisted, &live, now_ms(), random_u64);
                i.sockets = sockets;
                i.stored = had_state;
                i.flush()
            };
            save(&st, json).await
        });
        Room { state, inner }
    }

    /// Internal API, reached only through the Worker: `/api/rooms/{code}[/claim|/ws]`.
    async fn fetch(&self, req: Request) -> Result<Response> {
        let url = req.url()?;
        let segs: Vec<&str> = url.path_segments().map(|s| s.collect()).unwrap_or_default();
        let Some(code) = segs.get(2).and_then(|c| normalize_code(c)) else {
            return Response::error("invalid room code", 400);
        };
        let now = now_ms();
        match (req.method(), segs.get(3).copied()) {
            (Method::Get, None) => Response::from_json(&self.inner.borrow().session.info(now)),
            (Method::Post, Some("claim")) => {
                let mut claimed = false;
                self.apply(|s| claimed = s.claim(&code, now)).await?;
                if !claimed {
                    return Response::error("room code in use", 409);
                }
                self.state.storage().set_alarm(Duration::from_millis(CLAIM_TTL_MS as u64)).await?;
                Response::empty()
            }
            (Method::Get, Some("ws")) => {
                let create = url.query_pairs().any(|(k, v)| k == "create" && v == "1");
                self.accept_socket(&code, create).await
            }
            _ => Response::error("not found", 404),
        }
    }

    async fn websocket_message(&self, ws: WebSocket, message: WebSocketIncomingMessage) -> Result<()> {
        let Some(a) = attachment(&ws) else {
            let _ = ws.close(Some(1011), Some("lost session"));
            return Ok(());
        };
        let now = now_ms();
        self.apply(|s| match message {
            WebSocketIncomingMessage::Binary(bytes) => s.message(a.conn, &bytes, now),
            WebSocketIncomingMessage::String(_) => s.text(a.conn, now),
        })
        .await?;
        self.ensure_loop();
        Ok(())
    }

    async fn websocket_close(&self, ws: WebSocket, _code: usize, _reason: String, _was_clean: bool) -> Result<()> {
        // complete the closing handshake (harmless if the runtime already replied)
        let _ = ws.close(Some(1000), Some("bye"));
        self.socket_gone(&ws).await
    }

    async fn websocket_error(&self, ws: WebSocket, _error: Error) -> Result<()> {
        self.socket_gone(&ws).await
    }

    /// Cleanup: wipe storage if the room is (still) empty.
    async fn alarm(&self) -> Result<Response> {
        let empty = {
            let inner = self.inner.borrow();
            !inner.session.has_conns() && !inner.session.game_running()
        } && self.state.get_websockets().is_empty();
        if empty {
            self.state.storage().delete_all().await?;
            let mut inner = self.inner.borrow_mut();
            inner.session.reset();
            inner.session.take_dirty(); // storage stays empty
            inner.stored = false;
        }
        Response::empty()
    }
}
