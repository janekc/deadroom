//! Cloudflare Worker for online play (SPEC §3, §4.3).
//!
//! Routes (`run_worker_first: ["/api/*"]`, everything else is served from `./public` by Workers
//! Static Assets):
//! - `POST /api/rooms`            → `{ "code": "ABCDE" }` (a freshly claimed room)
//! - `GET  /api/rooms/:code`      → `{ "exists", "players", "phase" }`
//! - `GET  /api/rooms/:code/ws`   → WebSocket upgrade, forwarded to the `Room` Durable Object named
//!   by the code; `?create=1` means "I am creating this room".
//!
//! The room logic itself is in [`session`] (plain Rust, unit-tested natively); [`room`] is the thin
//! Durable Object adapter around it.

mod room;
pub mod session;

pub use room::Room;

use serde::Serialize;
use sim::proto::{make_code, normalize_code};
use worker::*;

/// Room ids, resume tokens and seeds come from `crypto.getRandomValues` (getrandom `wasm_js`).
pub(crate) fn random_u64() -> u64 {
    getrandom::u64().expect("crypto.getRandomValues")
}

/// Attempts at finding an unused room code (SPEC §3.2).
const CREATE_ATTEMPTS: usize = 8;

#[derive(Serialize)]
struct Created {
    code: String,
}

#[derive(Serialize)]
struct ApiError<'a> {
    error: &'a str,
}

fn json_error(status: u16, error: &str) -> Result<Response> {
    Ok(Response::from_json(&ApiError { error })?.with_status(status))
}

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let path = req.path();
    let segs: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (req.method(), segs.as_slice()) {
        (Method::Post, ["api", "rooms"]) => create_room(&env).await,
        (Method::Get, ["api", "rooms", code]) => {
            let Some(code) = normalize_code(code) else { return json_error(400, "invalid room code") };
            room_stub(&env, &code)?.fetch_with_str(&format!("https://room/api/rooms/{code}")).await
        }
        (Method::Get, ["api", "rooms", code, "ws"]) => {
            if normalize_code(code).is_none() {
                return json_error(400, "invalid room code");
            }
            let upgrade = req.headers().get("Upgrade")?.unwrap_or_default();
            if !upgrade.eq_ignore_ascii_case("websocket") {
                return json_error(426, "expected a WebSocket upgrade");
            }
            // The Durable Object parses the code and `?create=1` from the forwarded URL.
            let code = normalize_code(code).expect("checked above");
            room_stub(&env, &code)?.fetch_with_request(req).await
        }
        (_, ["api", ..]) => json_error(404, "no such API route"),
        _ => env.assets("ASSETS")?.fetch_request(req).await,
    }
}

fn room_stub(env: &Env, code: &str) -> Result<Stub> {
    env.durable_object("ROOMS")?.id_from_name(code)?.get_stub()
}

/// Generate a code and claim its Durable Object; retry on the (rare) collision with a live room.
async fn create_room(env: &Env) -> Result<Response> {
    for _ in 0..CREATE_ATTEMPTS {
        let code = make_code(random_u64());
        let claim = Request::new(&format!("https://room/api/rooms/{code}/claim"), Method::Post)?;
        let resp = room_stub(env, &code)?.fetch_with_request(claim).await?;
        match resp.status_code() {
            200 => return Response::from_json(&Created { code }),
            409 => continue,
            s => return json_error(502, &format!("room claim failed ({s})")),
        }
    }
    json_error(503, "no free room code, try again")
}
