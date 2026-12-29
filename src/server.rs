use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::body::{Body, Bytes};
use axum::extract::ws::{close_code, CloseCode, CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Extension, Request, State};
use axum::http::header::{
    self, CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, LOCATION, REFERRER_POLICY,
    RETRY_AFTER, WWW_AUTHENTICATE,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::Router;
use axum_server::tls_rustls::RustlsConfig;
use tokio::sync::{oneshot, Semaphore};

use crate::access::{validate_proxy_identity, AuthenticatedIdentity, HostPolicy, ValidatedHost};
use crate::auth::AuthMode;
use crate::config::ServerConfig;
use crate::protocol::{
    encode_frame, parse_client_message, parse_start_message, preferences_frame,
    terminal_title_frame, ClientMessage, ProtocolError, StartSession, MAX_WS_MESSAGE_BYTES,
};
use crate::rate_limit::{AuthenticationAttempt, RateKey, RateLimiter};
use crate::terminal::{ExitSummary, TerminalControl, TerminalSession, TerminalSpec};

const MAX_CONCURRENT_SESSIONS: usize = 64;
const START_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const INPUT_WRITE_TIMEOUT: Duration = Duration::from_secs(2);
const EMBEDDED_INDEX: &str = include_str!("../frontend/index.html");
const CONPTY_CURSOR_REPORT: &[u8] = b"\x1b[1;1R";

#[derive(Clone)]
struct AppState {
    config: Arc<ServerConfig>,
    sessions: Arc<Semaphore>,
    host_policy: Arc<HostPolicy>,
    rate_limiter: Arc<RateLimiter>,
}

pub struct BoundServer {
    listener: std::net::TcpListener,
    config: ServerConfig,
    tls: Option<RustlsConfig>,
}

impl BoundServer {
    pub fn local_addr(&self) -> Result<SocketAddr> {
        self.listener
            .local_addr()
            .context("failed to read listener address")
    }

    pub fn config(&self) -> &ServerConfig {
        &self.config
    }

    pub async fn serve<F>(self, shutdown: F) -> Result<()>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let app = build_router(self.config)?;
        if let Some(tls) = self.tls {
            let server = axum_server::from_tcp_rustls(self.listener, tls)
                .context("failed to initialize TLS listener")?;
            let handle: axum_server::Handle<SocketAddr> = axum_server::Handle::new();
            let shutdown_handle = handle.clone();
            let shutdown_task = tokio::spawn(async move {
                shutdown.await;
                shutdown_handle.graceful_shutdown(Some(Duration::from_secs(10)));
            });
            let result = server
                .handle(handle)
                .serve(app.into_make_service_with_connect_info::<SocketAddr>())
                .await;
            if !shutdown_task.is_finished() {
                shutdown_task.abort();
            }
            let _ = shutdown_task.await;
            return result.context("HTTPS server failed");
        }

        let listener = tokio::net::TcpListener::from_std(self.listener)
            .context("failed to initialize plaintext listener")?;
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(shutdown)
        .await
        .context("HTTP server failed")
    }
}

pub async fn bind(config: ServerConfig) -> Result<BoundServer> {
    config.validate()?;
    let tls = if let Some(tls) = &config.tls {
        Some(
            RustlsConfig::from_pem_file(&tls.cert_path, &tls.key_path)
                .await
                .context("failed to load or validate TLS certificate/key")?,
        )
    } else {
        None
    };

    let listener = std::net::TcpListener::bind(SocketAddr::new(config.listen_ip, config.port))
        .context("failed to bind the listener")?;
    listener
        .set_nonblocking(true)
        .context("failed to configure the listener")?;
    Ok(BoundServer {
        listener,
        config,
        tls,
    })
}

pub fn build_router(config: ServerConfig) -> Result<Router> {
    config.validate()?;
    let host_policy = HostPolicy::new(config.listen_ip, config.allowed_hosts.clone())
        .context("failed to construct Host policy")?;
    let rate_limit = config.rate_limit.clone();
    let state = Arc::new(AppState {
        config: Arc::new(config),
        sessions: Arc::new(Semaphore::new(MAX_CONCURRENT_SESSIONS)),
        host_policy: Arc::new(host_policy),
        rate_limiter: Arc::new(RateLimiter::new(rate_limit)),
    });

    let index_path = state.config.index_path();
    let token_path = state.config.token_path();
    let websocket_path = state.config.websocket_path();

    let mut router = Router::new()
        .route(&index_path, get(index_page))
        .route(&token_path, get(token_endpoint))
        .route(&websocket_path, any(websocket_endpoint));

    if !state.config.base_path.is_empty() {
        router = router.route(&state.config.base_path, get(base_path_redirect));
    }

    Ok(router
        .fallback(not_found)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security_boundary,
        ))
        .with_state(state))
}

async fn security_boundary(
    State(state): State<Arc<AppState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let validated_host = match state.host_policy.validate_request(
        request.headers(),
        request.uri(),
        request.version(),
    ) {
        Ok(host) => host,
        Err(_) => return finish_response(StatusCode::FORBIDDEN.into_response()),
    };

    let identity = if matches!(&state.config.auth, AuthMode::None) {
        AuthenticatedIdentity { user: None }
    } else {
        let Some(peer) = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|connect_info| connect_info.0)
        else {
            return finish_response(StatusCode::INTERNAL_SERVER_ERROR.into_response());
        };
        let key = RateKey::from_ip(peer.ip());
        let attempt = state.rate_limiter.evaluate(key, || {
            authenticate_request(&state.config.auth, request.headers(), peer)
        });
        match attempt {
            AuthenticationAttempt::Authenticated(identity) => identity,
            AuthenticationAttempt::Rejected => {
                return finish_response(authentication_rejection(&state.config.auth));
            }
            AuthenticationAttempt::Throttled(retry_after) => {
                return finish_response(throttled_response(retry_after));
            }
        }
    };

    request.extensions_mut().insert(validated_host);
    request.extensions_mut().insert(identity);
    finish_response(next.run(request).await)
}

fn authenticate_request(
    auth: &AuthMode,
    headers: &HeaderMap,
    peer: SocketAddr,
) -> Option<AuthenticatedIdentity> {
    match auth {
        AuthMode::None => Some(AuthenticatedIdentity { user: None }),
        AuthMode::Basic(credential) => {
            let authorization =
                crate::access::single_header_value(headers, &header::AUTHORIZATION)?
                    .to_str()
                    .ok()?;
            credential
                .authenticates(authorization)
                .then_some(AuthenticatedIdentity { user: None })
        }
        AuthMode::TrustedProxy(config) => {
            let peer_ip = peer.ip().to_canonical();
            if !config
                .trusted_proxies()
                .iter()
                .any(|network| network.contains(&peer_ip))
            {
                return None;
            }
            validate_proxy_identity(headers, config.header_name())
                .ok()
                .map(|user| AuthenticatedIdentity { user: Some(user) })
        }
    }
}

fn authentication_rejection(auth: &AuthMode) -> Response {
    match auth {
        AuthMode::Basic(_) => {
            let mut response = StatusCode::UNAUTHORIZED.into_response();
            response.headers_mut().insert(
                WWW_AUTHENTICATE,
                HeaderValue::from_static("Basic realm=\"ttyd\""),
            );
            response
        }
        AuthMode::TrustedProxy(_) => StatusCode::FORBIDDEN.into_response(),
        AuthMode::None => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn throttled_response(retry_after: Duration) -> Response {
    let seconds = {
        let whole_seconds = retry_after.as_secs();
        let rounded = if retry_after.subsec_nanos() == 0 {
            whole_seconds
        } else {
            whole_seconds.saturating_add(1)
        };
        rounded.max(1)
    };
    let mut response = StatusCode::TOO_MANY_REQUESTS.into_response();
    if let Ok(value) = HeaderValue::from_str(&seconds.to_string()) {
        response.headers_mut().insert(RETRY_AFTER, value);
    }
    response
}

fn finish_response(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' \
             'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self' ws: wss:; \
             worker-src 'self' blob:; object-src 'none'; base-uri 'self'; frame-ancestors 'none'",
        ),
    );
    response
}

async fn index_page() -> Response {
    let mut response = Response::new(Body::from(EMBEDDED_INDEX));
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    response
}

async fn token_endpoint(State(state): State<Arc<AppState>>) -> Response {
    let token = state
        .config
        .auth
        .basic_credential()
        .map_or("", |credential| credential.token());
    let body = serde_json::json!({ "token": token }).to_string();
    let mut response = Response::new(Body::from(body));
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    response
}

async fn base_path_redirect(State(state): State<Arc<AppState>>) -> Response {
    let location = state.config.index_path();
    let mut response = StatusCode::FOUND.into_response();
    if let Ok(value) = HeaderValue::from_str(&location) {
        response.headers_mut().insert(LOCATION, value);
    }
    response
}

async fn not_found() -> Response {
    StatusCode::NOT_FOUND.into_response()
}

async fn websocket_endpoint(
    State(state): State<Arc<AppState>>,
    Extension(validated_host): Extension<ValidatedHost>,
    Extension(identity): Extension<AuthenticatedIdentity>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let has_tty_protocol = upgrade
        .requested_protocols()
        .any(|protocol| protocol.as_bytes() == b"tty");
    if !has_tty_protocol {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if state
        .host_policy
        .validate_origin(&headers, &validated_host)
        .is_err()
    {
        return StatusCode::FORBIDDEN.into_response();
    }

    let Ok(permit) = state.sessions.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };

    upgrade
        .max_message_size(MAX_WS_MESSAGE_BYTES)
        .max_frame_size(MAX_WS_MESSAGE_BYTES)
        .protocols(["tty"])
        .on_upgrade(move |socket| handle_websocket(socket, state, permit, identity))
}

async fn handle_websocket(
    mut socket: WebSocket,
    state: Arc<AppState>,
    _permit: tokio::sync::OwnedSemaphorePermit,
    identity: AuthenticatedIdentity,
) {
    let start = match receive_start_message(&mut socket, state.config.auth.basic_credential()).await
    {
        Ok(start) => start,
        Err((code, reason)) => {
            send_close(&mut socket, code, reason).await;
            return;
        }
    };

    let terminal_spec = TerminalSpec {
        command: state.config.command.clone(),
        cwd: state.config.cwd.clone(),
        terminal_type: state.config.terminal_type.clone(),
        size: start.dimensions.as_pty_size(),
        user: identity.user,
    };
    let terminal = match TerminalSession::start(terminal_spec) {
        Ok(terminal) => terminal,
        Err(_) => {
            send_close(
                &mut socket,
                close_code::ERROR,
                "failed to start terminal".to_string(),
            )
            .await;
            return;
        }
    };

    if socket
        .send(Message::Binary(terminal_title_frame().into()))
        .await
        .is_err()
        || socket
            .send(Message::Binary(preferences_frame().into()))
            .await
            .is_err()
    {
        let parts = terminal.split();
        drop(parts.output);
        drop(parts.exit);
        parts.control.shutdown().await;
        return;
    }

    let parts = terminal.split();
    let close = run_terminal_session(
        &mut socket,
        parts.control,
        parts.output,
        parts.exit,
        state.config.writable,
    )
    .await;
    send_close_frame(&mut socket, close).await;
}

async fn receive_start_message(
    socket: &mut WebSocket,
    credential: Option<&crate::auth::Credential>,
) -> std::result::Result<StartSession, (CloseCode, String)> {
    let deadline = tokio::time::sleep(START_HANDSHAKE_TIMEOUT);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            () = &mut deadline => {
                return Err((close_code::POLICY, "terminal start timeout".to_string()));
            }
            message = socket.recv() => {
                let Some(message) = message else {
                    return Err((close_code::POLICY, "terminal start missing".to_string()));
                };
                let message = match message {
                    Ok(message) => message,
                    Err(_) => return Err((close_code::PROTOCOL, String::new())),
                };
                match message {
                    Message::Binary(bytes) => {
                        return parse_start_message(bytes.as_ref(), credential)
                            .map_err(protocol_close);
                    }
                    Message::Text(text) => {
                        return parse_start_message(text.as_bytes(), credential)
                            .map_err(protocol_close);
                    }
                    Message::Ping(payload) => {
                        let _ = socket.send(Message::Pong(payload)).await;
                    }
                    Message::Pong(_) => {}
                    Message::Close(_) => {
                        return Err((close_code::POLICY, "terminal start missing".to_string()));
                    }
                }
            }
        }
    }
}

fn protocol_close(error: ProtocolError) -> (CloseCode, String) {
    (error.close_code(), error.to_string())
}

async fn run_terminal_session(
    socket: &mut WebSocket,
    control: TerminalControl,
    mut output: tokio::sync::mpsc::Receiver<Vec<u8>>,
    mut exit: oneshot::Receiver<ExitSummary>,
    writable: bool,
) -> CloseFrame {
    let mut paused = false;
    let mut output_closed = false;
    let mut process_exit = None;
    let mut drain_deadline: Option<tokio::time::Instant> = None;
    let mut cursor_query = CursorQueryDetector::default();
    let input_sender = control.input_sender().ok();

    let close = loop {
        if output_closed {
            if let Some(exit) = process_exit.as_ref() {
                break exit_close_frame(exit);
            }
        }

        tokio::select! {
            data = output.recv(), if !paused && !output_closed => {
                match data {
                    Some(data) => {
                        if let Err(close) = send_terminal_output(
                            socket,
                            input_sender.as_ref(),
                            &data,
                            writable,
                            &mut cursor_query,
                        )
                        .await
                        {
                            break close;
                        }
                    }
                    None => output_closed = true,
                }
            }
            status = &mut exit, if process_exit.is_none() => {
                match status {
                    Ok(status) => {
                        process_exit = Some(status);
                        drain_deadline = Some(
                            tokio::time::Instant::now() + Duration::from_millis(250),
                        );
                        paused = false;
                    }
                    Err(_) => {
                        break CloseFrame {
                            code: close_code::ERROR,
                            reason: "terminal process status was lost".into(),
                        };
                    }
                }
            }
            () = tokio::time::sleep_until(
                drain_deadline.unwrap_or_else(|| tokio::time::Instant::now() + Duration::from_secs(86_400))
            ), if drain_deadline.is_some() => {
                match process_exit.as_ref() {
                    Some(exit) => break exit_close_frame(exit),
                    None => drain_deadline = None,
                }
            }
            message = socket.recv() => {
                let Some(message) = message else {
                    break CloseFrame {
                        code: close_code::NORMAL,
                        reason: "client disconnected".into(),
                    };
                };
                let message = match message {
                    Ok(message) => message,
                    Err(_) => {
                        break CloseFrame {
                            code: close_code::PROTOCOL,
                            reason: String::new().into(),
                        };
                    }
                };

                match parse_client_frame(message) {
                    Ok(ClientAction::Pause) => paused = true,
                    Ok(ClientAction::Resume) => paused = false,
                    Ok(ClientAction::Input(input)) if writable => {
                        if let Err(close) = send_control_input(input_sender.as_ref(), input).await {
                            break close;
                        }
                    }
                    Ok(ClientAction::Input(_)) => {}
                    Ok(ClientAction::Resize(dimensions)) => {
                        if control.resize(dimensions.as_pty_size()).is_err() {
                            break CloseFrame {
                                code: close_code::ERROR,
                                reason: "terminal resize failed".into(),
                            };
                        }
                    }
                    Ok(ClientAction::Pong) => {}
                    Ok(ClientAction::Ping(payload)) => {
                        if socket.send(Message::Pong(payload)).await.is_err() {
                            break CloseFrame {
                                code: close_code::NORMAL,
                                reason: "client disconnected".into(),
                            };
                        }
                    }
                    Ok(ClientAction::Close(frame)) => break frame,
                    Err(close) => break close,
                }
            }
        }
    };

    drop(output);
    drop(exit);
    drop(input_sender);
    control.shutdown().await;
    close
}

enum ClientAction {
    Pause,
    Resume,
    Input(Vec<u8>),
    Resize(crate::protocol::TerminalDimensions),
    Ping(Bytes),
    Pong,
    Close(CloseFrame),
}

async fn send_terminal_output(
    socket: &mut WebSocket,
    input_sender: Option<&tokio::sync::mpsc::Sender<Vec<u8>>>,
    data: &[u8],
    writable: bool,
    cursor_query: &mut CursorQueryDetector,
) -> std::result::Result<(), CloseFrame> {
    if socket
        .send(Message::Binary(encode_frame(b'0', data).into()))
        .await
        .is_err()
    {
        return Err(CloseFrame {
            code: close_code::NORMAL,
            reason: "client disconnected".into(),
        });
    }

    if !writable && cursor_query.feed(data) {
        send_control_input(input_sender, CONPTY_CURSOR_REPORT.to_vec()).await?;
    }
    Ok(())
}

fn parse_client_frame(message: Message) -> std::result::Result<ClientAction, CloseFrame> {
    match message {
        Message::Binary(bytes) => match parse_client_message(bytes.as_ref()) {
            Ok(ClientMessage::Input(input)) => Ok(ClientAction::Input(input)),
            Ok(ClientMessage::Resize(dimensions)) => Ok(ClientAction::Resize(dimensions)),
            Ok(ClientMessage::Pause) => Ok(ClientAction::Pause),
            Ok(ClientMessage::Resume) => Ok(ClientAction::Resume),
            Err(error) => {
                let (code, reason) = protocol_close(error);
                Err(CloseFrame {
                    code,
                    reason: reason.into(),
                })
            }
        },
        Message::Ping(payload) => Ok(ClientAction::Ping(payload)),
        Message::Pong(_) => Ok(ClientAction::Pong),
        Message::Close(frame) => Ok(ClientAction::Close(frame.unwrap_or(CloseFrame {
            code: close_code::NORMAL,
            reason: String::new().into(),
        }))),
        Message::Text(_) => Err(CloseFrame {
            code: close_code::PROTOCOL,
            reason: "text frames are not supported".into(),
        }),
    }
}

async fn send_control_input(
    sender: Option<&tokio::sync::mpsc::Sender<Vec<u8>>>,
    input: Vec<u8>,
) -> std::result::Result<(), CloseFrame> {
    let sender = sender.ok_or_else(|| CloseFrame {
        code: close_code::ERROR,
        reason: "terminal input is closed".into(),
    })?;
    match tokio::time::timeout(INPUT_WRITE_TIMEOUT, sender.send(input)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) => Err(CloseFrame {
            code: close_code::ERROR,
            reason: "terminal input is closed".into(),
        }),
        Err(_) => Err(CloseFrame {
            code: close_code::AGAIN,
            reason: "terminal input is backpressured".into(),
        }),
    }
}

fn exit_close_frame(exit: &ExitSummary) -> CloseFrame {
    CloseFrame {
        code: if exit.success() {
            close_code::NORMAL
        } else {
            close_code::ERROR
        },
        reason: exit.close_reason().into(),
    }
}

async fn send_close(socket: &mut WebSocket, code: CloseCode, reason: String) {
    send_close_frame(
        socket,
        CloseFrame {
            code,
            reason: reason.into(),
        },
    )
    .await;
}

async fn send_close_frame(socket: &mut WebSocket, close: CloseFrame) {
    let _ = socket.send(Message::Close(Some(close))).await;
}

#[derive(Default)]
struct CursorQueryDetector {
    tail: Vec<u8>,
}

impl CursorQueryDetector {
    fn feed(&mut self, data: &[u8]) -> bool {
        let mut combined = Vec::with_capacity(self.tail.len() + data.len());
        combined.extend_from_slice(&self.tail);
        combined.extend_from_slice(data);

        let found = combined.windows(4).any(|window| window == b"\x1b[6n");
        let tail_start = combined.len().saturating_sub(3);
        self.tail.clear();
        self.tail.extend_from_slice(&combined[tail_start..]);
        found
    }
}
