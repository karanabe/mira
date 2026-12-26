use crate::{
    AppError,
    cli::{Args, BaseColor},
};
use futures_util::Stream;
use mira_core::{FileError, RootRelativePath, SharedRepository, Update};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};
use tokio::sync::watch;
use topcoat::{
    context::{Cx, app_context},
    router::{
        Body, Next, Router, RouterService, StatusCode,
        content::sse::{Event, KeepAlive, Sse},
        layer, request,
        response::{IntoResponse, Response},
        route,
    },
};

#[derive(Clone)]
struct Web {
    shared: SharedRepository,
    updates: watch::Receiver<Update>,
    authorities: Vec<String>,
    notifications: bool,
    color: BaseColor,
    stop: watch::Receiver<bool>,
}
pub(crate) async fn run(
    shared: SharedRepository,
    updates: watch::Receiver<Update>,
    args: &Args,
) -> Result<(), AppError> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::new(args.host, args.port)).await?;
    let address = listener.local_addr()?;
    let display_ip = display_ip(address.ip());
    let display_address = SocketAddr::new(display_ip, address.port());
    let url = format!("http://{display_address}");
    let mut authorities = vec![address.to_string(), display_address.to_string()];
    if address.ip().is_loopback() || address.ip().is_unspecified() {
        authorities.extend([
            format!("localhost:{}", address.port()),
            format!("127.0.0.1:{}", address.port()),
            format!("[::1]:{}", address.port()),
        ]);
    }
    let (stop, stopping) = watch::channel(false);
    let router = Router::builder()
        .app_context(Web {
            shared,
            updates,
            authorities,
            notifications: !args.no_notifications,
            color: args.color,
            stop: stopping,
        })
        .layer(guard)
        .route(index)
        .route(mermaid_script)
        .route(script)
        .route(styles)
        .route(state)
        .route(document)
        .route(image)
        .route(events)
        .build();
    println!("mira: {url}");
    if args.open {
        open::that_detached(&url)?;
    }
    let service = RouterService::from(router).shutdown_timeout(Duration::from_secs(2));
    topcoat::serve_until(listener, service, async move {
        shutdown_signal().await;
        let _ = stop.send(true);
    })
    .await?;
    Ok(())
}
fn display_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    }
}
async fn shutdown_signal() {
    #[cfg(unix)]
    if let Ok(mut terminate) =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = terminate.recv() => {} }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}
fn response(status: StatusCode, mime: &'static str, body: impl Into<Body>) -> Response {
    let mut response = Response::new(body.into());
    *response.status_mut() = status;
    response.headers_mut().insert(
        "content-type",
        topcoat::router::HeaderValue::from_static(mime),
    );
    response
}
fn authorized(headers: &topcoat::router::HeaderMap, authorities: &[String]) -> bool {
    if headers.get_all("host").iter().count() != 1 {
        return false;
    }
    let Some(host) = headers.get("host").and_then(|v| v.to_str().ok()) else {
        return false;
    };
    if !authorities
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(host))
    {
        return false;
    }
    if headers.get_all("origin").iter().count() > 1 {
        return false;
    }
    if let Some(origin) = headers.get("origin")
        && origin.to_str().ok() != Some(format!("http://{host}").as_str())
    {
        return false;
    }
    if headers
        .get("sec-fetch-site")
        .is_some_and(|v| v == "cross-site")
    {
        return false;
    }
    true
}
#[layer("/")]
async fn guard(cx: &Cx, body: Body, next: Next<'_>) -> topcoat::Result<Response> {
    let web = app_context::<Web>(cx);
    let mut response = if !authorized(request::headers(cx), &web.authorities) {
        response(
            StatusCode::FORBIDDEN,
            "text/plain; charset=utf-8",
            "Host or Origin is not allowed",
        )
    } else if request::method(cx) != "GET" && request::method(cx) != "HEAD" {
        response(
            StatusCode::METHOD_NOT_ALLOWED,
            "text/plain; charset=utf-8",
            "Read-only viewer",
        )
    } else {
        next.run(cx, body).await.unwrap_or_else(|_| {
            response(
                StatusCode::NOT_FOUND,
                "text/plain; charset=utf-8",
                "Not found",
            )
        })
    };
    for (name, value) in [
        ("cache-control", "no-store"),
        (
            "content-security-policy",
            "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        ),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("x-frame-options", "DENY"),
        ("cross-origin-opener-policy", "same-origin"),
        ("cross-origin-resource-policy", "same-origin"),
        (
            "permissions-policy",
            "camera=(), geolocation=(), microphone=(), payment=(), usb=()",
        ),
    ] {
        response
            .headers_mut()
            .insert(name, topcoat::router::HeaderValue::from_static(value));
    }
    Ok(response)
}
#[route(GET "/")]
async fn index(cx: &Cx) -> topcoat::Result<Response> {
    let color = app_context::<Web>(cx).color.as_str();
    let page = include_str!("../assets/index.html").replace("__MIRA_COLOR__", color);
    Ok(response(StatusCode::OK, "text/html; charset=utf-8", page))
}
#[route(GET "/vendor/mermaid.min.js")]
async fn mermaid_script() -> topcoat::Result<Response> {
    Ok(response(
        StatusCode::OK,
        "text/javascript; charset=utf-8",
        include_str!("../assets/vendor/mermaid/mermaid.min.js"),
    ))
}
#[route(GET "/app.js")]
async fn script() -> topcoat::Result<Response> {
    Ok(response(
        StatusCode::OK,
        "text/javascript; charset=utf-8",
        include_str!("../assets/app.js"),
    ))
}
#[route(GET "/style.css")]
async fn styles() -> topcoat::Result<Response> {
    Ok(response(
        StatusCode::OK,
        "text/css; charset=utf-8",
        include_str!("../assets/style.css"),
    ))
}
#[route(GET "/api/state")]
async fn state(cx: &Cx) -> topcoat::Result<Response> {
    let web = app_context::<Web>(cx);
    let snapshot = web.shared.access(|r| r.snapshot()).await?;
    Ok(response(
        StatusCode::OK,
        "application/json",
        serde_json::to_vec(&serde_json::json!({
            "revision": snapshot.revision.get(),
            "files": snapshot.files.iter().map(RootRelativePath::as_str).collect::<Vec<_>>(),
            "issue": snapshot.issue,
            "notifications": web.notifications,
        }))?,
    ))
}
fn query_path(cx: &Cx) -> Result<RootRelativePath, FileError> {
    let query = request::uri(cx).query().unwrap_or_default();
    let mut values = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(k, _)| *k == "path");
    let (_, value) = values
        .next()
        .ok_or_else(|| FileError::Forbidden("missing path".into()))?;
    if values.next().is_some() {
        return Err(FileError::Forbidden("duplicate path".into()));
    }
    RootRelativePath::from_encoded(value)
}
fn file_error(error: FileError) -> Response {
    let status = match error {
        FileError::Forbidden(_) => StatusCode::NOT_FOUND,
        FileError::TooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    response(status, "text/plain; charset=utf-8", error.to_string())
}
#[route(GET "/api/document")]
async fn document(cx: &Cx) -> topcoat::Result<Response> {
    let path = match query_path(cx) {
        Ok(path) => path,
        Err(e) => return Ok(file_error(e)),
    };
    let result = app_context::<Web>(cx)
        .shared
        .access(move |r| {
            r.document(&path).map(|doc| {
                let revision = r.update().revision;
                serde_json::json!({
                    "path": path.as_str(),
                    "revision": revision.get(),
                    "html": crate::html::render(&doc, &path, revision),
                    "headings": doc.headings().iter().map(|h| serde_json::json!({
                        "id": h.id().as_str(), "text": h.text(), "level": h.level().get()
                    })).collect::<Vec<_>>()
                })
            })
        })
        .await?;
    match result {
        Ok(value) => Ok(response(
            StatusCode::OK,
            "application/json",
            serde_json::to_vec(&value)?,
        )),
        Err(e) => Ok(file_error(e)),
    }
}
#[route(GET "/image")]
async fn image(cx: &Cx) -> topcoat::Result<Response> {
    let path = match query_path(cx) {
        Ok(path) => path,
        Err(e) => return Ok(file_error(e)),
    };
    match app_context::<Web>(cx)
        .shared
        .access(move |r| r.image(&path))
        .await?
    {
        Ok((bytes, format)) => Ok(response(StatusCode::OK, format.media_type(), bytes)),
        Err(e) => Ok(file_error(e)),
    }
}
#[route(GET "/events")]
async fn events(cx: &Cx) -> topcoat::Result<Response> {
    let web = app_context::<Web>(cx);
    // A watch channel retains only the latest state. Every connection receives a
    // resync first, including reconnects with Last-Event-ID; no unbounded queue.
    let stream = event_stream(web.updates.clone(), web.stop.clone());
    Sse::new(stream)
        .keep_alive(KeepAlive::new())
        .into_response(cx)
}
fn event_stream(
    updates: watch::Receiver<Update>,
    stop: watch::Receiver<bool>,
) -> impl Stream<Item = topcoat::Result<Event>> {
    futures_util::stream::unfold(
        (updates, stop, StreamPhase::Resync),
        |(mut updates, mut stop, phase)| async move {
            if phase == StreamPhase::Complete {
                return None;
            }
            if phase == StreamPhase::Updates {
                tokio::select! {
                    result = updates.changed() => if result.is_err() { return Some((Ok(Event::new().event("watch-error").data("File watcher stopped; restart mira")), (updates, stop, StreamPhase::Complete))); },
                    _ = stop.changed() => return None,
                }
            }
            if *stop.borrow() {
                return None;
            }
            let update = updates.borrow_and_update().clone();
            let event = Event::new()
                .event(if phase == StreamPhase::Resync {
                    "resync"
                } else {
                    "update"
                })
                .id(update.revision.to_string())
                .data(serde_json::json!({
                    "revision": update.revision.get(),
                    "changed": update.changed.iter().map(RootRelativePath::as_str).collect::<Vec<_>>(),
                    "issue": update.issue,
                }).to_string());
            Some((Ok(event), (updates, stop, StreamPhase::Updates)))
        },
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StreamPhase {
    Resync,
    Updates,
    Complete,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unspecified_addresses_keep_their_ip_family_for_display() {
        assert_eq!(
            display_ip(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        );
        assert_eq!(
            display_ip(IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
            IpAddr::V6(Ipv6Addr::LOCALHOST)
        );
        assert_eq!(
            display_ip(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1))),
            IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1))
        );
    }
    #[test]
    fn host_and_origin_do_not_allow_dns_rebinding_or_cors() {
        let allowed = vec!["127.0.0.1:3000".into()];
        let mut headers = topcoat::router::HeaderMap::new();
        assert!(!authorized(&headers, &allowed));
        headers.insert("host", "evil.test:3000".parse().unwrap());
        assert!(!authorized(&headers, &allowed));
        headers.insert("host", "127.0.0.1:3000".parse().unwrap());
        assert!(authorized(&headers, &allowed));
        headers.insert("origin", "https://evil.test".parse().unwrap());
        assert!(!authorized(&headers, &allowed));
        headers.insert("origin", "null".parse().unwrap());
        assert!(!authorized(&headers, &allowed));
        headers.insert("origin", "http://127.0.0.1:3000".parse().unwrap());
        assert!(authorized(&headers, &allowed));
        headers.append("host", "127.0.0.1:3000".parse().unwrap());
        assert!(!authorized(&headers, &allowed));
    }
    #[tokio::test]
    async fn sse_resync_coalesces_and_shutdown_ends_stream() {
        use futures_util::StreamExt;
        let (tx, rx) = watch::channel(Update::default());
        let (stop, stopping) = watch::channel(false);
        let stream = event_stream(rx.clone(), stopping.clone());
        tokio::pin!(stream);
        assert!(stream.next().await.unwrap().is_ok());
        for revision in 1..1000 {
            tx.send_replace(Update {
                revision: mira_core::Revision::new(revision),
                ..Update::default()
            });
        }
        assert!(stream.next().await.unwrap().is_ok());
        assert_eq!(rx.borrow().revision.get(), 999);
        // A new connection starts immediately at current state, not at an old ID.
        let reconnected = event_stream(rx, stopping);
        tokio::pin!(reconnected);
        assert!(
            tokio::time::timeout(Duration::from_millis(100), reconnected.next())
                .await
                .unwrap()
                .unwrap()
                .is_ok()
        );
        stop.send(true).unwrap();
        assert!(stream.next().await.is_none());
        assert!(reconnected.next().await.is_none());
    }
}
