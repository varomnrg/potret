// Check a server with a token from POTRET_TOKEN (or a dummy): prints Ok or the error.
fn main() {
    let server = std::env::args()
        .nth(1)
        .unwrap_or_else(|| potret_core::DEFAULT_SERVER.into());
    let token = std::env::var("POTRET_TOKEN")
        .unwrap_or_else(|_| "not-a-real-token-0123456789abcdefghij".into());
    match potret_core::Client::new(&server, &token).check() {
        Ok(()) => println!("ok: {server} accepts the token"),
        Err(e) => println!("error: {e}"),
    }
}
