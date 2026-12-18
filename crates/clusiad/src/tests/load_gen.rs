//! Clúsia's own HTTP load generator. It sends one request again and again to one guarded URL (a
//! mapped `127.0.0.1` port of a live system of the review), from a few connections, as fast as
//! they go or at a rate, and times each answer to its last byte. A warm-up runs first and is
//! never counted; nothing is sent after the measured window ends or a stop fires.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clusia_core::cockpit::{ERRORS_MAX, ErrorLine, Metric};
use clusia_core::load::{LOAD_LATENCIES_MAX, LoadMode};
use clusia_core::printable::printable;
use clusia_core::system::{RESERVED_HEADERS, SEND_CONNECT_SECS, SendRequest};
use clusia_testrun::exec::StopFlag;
use tokio::time::Instant;

use super::system_http::Guarded;

/// What one call of `generate` sends, and for how long.
pub(super) struct LoadPlan {
    pub url: Guarded,
    pub method: reqwest::Method,
    pub headers: reqwest::header::HeaderMap,
    pub body: Option<String>,
    pub connections: u32,
    pub mode: LoadMode,
    pub warmup: Duration,
    pub measure: Duration,
    pub request_timeout: Duration,
}

impl LoadPlan {
    /// The plan of `request`, already guarded as `url`. Reserved headers are dropped again.
    pub(super) fn of(
        url: Guarded,
        request: &SendRequest,
        connections: u32,
        mode: LoadMode,
        warmup: Duration,
        measure: Duration,
        request_timeout: Duration,
    ) -> LoadPlan {
        let method = reqwest::Method::from_bytes(request.method.as_str().as_bytes())
            .unwrap_or(reqwest::Method::GET);
        let mut headers = reqwest::header::HeaderMap::new();
        for (name, value) in &request.headers {
            if RESERVED_HEADERS.contains(&name.to_ascii_lowercase().as_str()) {
                continue;
            }
            if let (Ok(name), Ok(value)) = (
                reqwest::header::HeaderName::from_bytes(name.as_bytes()),
                reqwest::header::HeaderValue::from_str(value),
            ) {
                headers.append(name, value);
            }
        }
        LoadPlan {
            url,
            method,
            headers,
            body: request.body.clone(),
            connections: connections.max(1),
            mode,
            warmup,
            measure,
            request_timeout,
        }
    }
}

/// What the measured window of one call saw.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct LoadReport {
    /// Every answered request's time to its last byte, in ns, sorted; at most
    /// `LOAD_LATENCIES_MAX`.
    pub latencies: Vec<u64>,
    /// Requests that ended inside the window: answered, refused or timed out.
    pub requests: u64,
    /// Of those, the ones with a status of 400 or more, a connection error or a timeout.
    pub failed: u64,
    /// By kind, with how often and when first (ms into the window).
    pub errors: BTreeMap<String, (u32, u64)>,
    /// Ticks of an open loop that found no connection free.
    pub missed: u64,
    /// The measured window, as long as it ran.
    pub elapsed_ms: u64,
    pub stopped: bool,
}

/// The nearest-rank `p`th percentile of sorted `values`.
pub(super) fn percentile(sorted: &[u64], p: u32) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = (u64::from(p) * sorted.len() as u64).div_ceil(100).max(1);
    Some(sorted[(rank - 1) as usize])
}

impl LoadReport {
    /// The round's numbers in the units `Metric` keeps: latencies in ns, requests a second in
    /// thousandths, failures in hundredths of a percent. A window with no request has only its
    /// rate.
    pub(super) fn metrics(&self) -> BTreeMap<Metric, u64> {
        let mut out = BTreeMap::new();
        let per_sec = if self.elapsed_ms == 0 {
            0
        } else {
            (u128::from(self.requests) * 1_000_000 / u128::from(self.elapsed_ms)) as u64
        };
        out.insert(Metric::RequestsPerSec, per_sec);
        if self.requests == 0 {
            return out;
        }
        for (metric, p) in [(Metric::P50, 50), (Metric::P95, 95), (Metric::P99, 99)] {
            if let Some(v) = percentile(&self.latencies, p) {
                out.insert(metric, v);
            }
        }
        out.insert(Metric::ErrorRate, self.failed * 10_000 / self.requests);
        out
    }

    /// The kinds of failure, most frequent first, at most `ERRORS_MAX`.
    pub(super) fn errors(&self) -> Vec<ErrorLine> {
        let mut lines: Vec<ErrorLine> = self
            .errors
            .iter()
            .map(|(text, &(count, first_ms))| ErrorLine {
                text: text.clone(),
                count,
                first_ms,
            })
            .collect();
        lines.sort_by(|a, b| b.count.cmp(&a.count).then(a.first_ms.cmp(&b.first_ms)));
        lines.truncate(ERRORS_MAX);
        lines
    }
}

/// How one request ended.
enum Ended {
    Answered { status: u16, reason: String },
    Timeout,
    Connection,
}

struct Window {
    from: Instant,
    to: Instant,
}

#[derive(Default)]
struct Tally {
    latencies: Vec<u64>,
    requests: u64,
    failed: u64,
    errors: BTreeMap<String, (u32, u64)>,
    missed: u64,
}

impl Tally {
    fn add(&mut self, began: Instant, ended: Instant, how: Ended, window: &Window) {
        // Only what began inside the window and ended before its end counts.
        if began < window.from || ended > window.to {
            return;
        }
        self.requests += 1;
        let kind = match how {
            Ended::Answered { status, reason } => {
                if self.latencies.len() < LOAD_LATENCIES_MAX {
                    let ns = u64::try_from((ended - began).as_nanos()).unwrap_or(u64::MAX);
                    self.latencies.push(ns);
                }
                (status >= 400).then(|| {
                    if reason.is_empty() {
                        status.to_string()
                    } else {
                        format!("{status} {reason}")
                    }
                })
            }
            Ended::Timeout => Some("timeout".to_string()),
            Ended::Connection => Some("connection error".to_string()),
        };
        if let Some(kind) = kind {
            self.failed += 1;
            let at = u64::try_from((ended - window.from).as_millis()).unwrap_or(u64::MAX);
            if let Some(entry) = self.errors.get_mut(&kind) {
                entry.0 = entry.0.saturating_add(1);
            } else if self.errors.len() < ERRORS_MAX {
                self.errors.insert(kind, (1, at));
            }
        }
    }
}

fn client(plan: &LoadPlan) -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .http1_only()
        .connect_timeout(Duration::from_secs(SEND_CONNECT_SECS))
        .pool_max_idle_per_host(plan.connections as usize)
        .build()
        .expect("a plain HTTP client builds")
}

/// Sends one request and reads its body to the end, dropping it.
async fn one(client: &reqwest::Client, plan: &LoadPlan) -> Ended {
    let mut builder = client
        .request(plan.method.clone(), plan.url.url().clone())
        .headers(plan.headers.clone())
        .timeout(plan.request_timeout);
    if let Some(body) = &plan.body {
        builder = builder.body(body.clone());
    }
    let sent = async {
        let mut response = builder.send().await?;
        let status = response.status();
        while response.chunk().await?.is_some() {}
        Ok::<_, reqwest::Error>(status)
    };
    match sent.await {
        Ok(status) => Ended::Answered {
            status: status.as_u16(),
            reason: status.canonical_reason().map(printable).unwrap_or_default(),
        },
        Err(e) if e.is_timeout() => Ended::Timeout,
        Err(_) => Ended::Connection,
    }
}

/// One request that ends at the window's end at the latest, or at a stop; `None` when cut.
async fn timed(
    client: &reqwest::Client,
    plan: &LoadPlan,
    stop: &StopFlag,
    end: Instant,
) -> Option<(Instant, Instant, Ended)> {
    let began = Instant::now();
    tokio::select! {
        biased;
        _ = stop.notified() => None,
        _ = tokio::time::sleep_until(end) => None,
        how = one(client, plan) => Some((began, Instant::now(), how)),
    }
}

/// Runs `plan`: the warm-up, then the measured window. Returns at the window's end or at once
/// on a stop, with nothing left sending.
pub(super) async fn generate(plan: LoadPlan, stop: &Arc<StopFlag>) -> LoadReport {
    let plan = Arc::new(plan);
    let client = client(&plan);
    let start = Instant::now();
    let window = Arc::new(Window {
        from: start + plan.warmup,
        to: start + plan.warmup + plan.measure,
    });
    let tally = Arc::new(Mutex::new(Tally::default()));
    let mut tasks = tokio::task::JoinSet::new();
    match plan.mode {
        LoadMode::Closed => {
            for _ in 0..plan.connections {
                let (plan, client, window, tally) =
                    (plan.clone(), client.clone(), window.clone(), tally.clone());
                let stop = stop.clone();
                tasks.spawn(async move {
                    while !stop.fired() && Instant::now() < window.to {
                        let Some((began, ended, how)) =
                            timed(&client, &plan, &stop, window.to).await
                        else {
                            break;
                        };
                        let mut t = tally.lock().unwrap_or_else(|p| p.into_inner());
                        t.add(began, ended, how, &window);
                    }
                });
            }
        }
        LoadMode::Open { rate } => {
            let every = Duration::from_secs(1) / rate.max(1);
            let free = Arc::new(tokio::sync::Semaphore::new(plan.connections as usize));
            let mut next = start;
            loop {
                tokio::select! {
                    biased;
                    _ = stop.notified() => break,
                    _ = tokio::time::sleep_until(next) => {}
                }
                let now = Instant::now();
                if now >= window.to {
                    break;
                }
                match free.clone().try_acquire_owned() {
                    Ok(permit) => {
                        let (plan, client, window, tally) =
                            (plan.clone(), client.clone(), window.clone(), tally.clone());
                        let stop = stop.clone();
                        tasks.spawn(async move {
                            let _permit = permit;
                            if let Some((began, ended, how)) =
                                timed(&client, &plan, &stop, window.to).await
                            {
                                let mut t = tally.lock().unwrap_or_else(|p| p.into_inner());
                                t.add(began, ended, how, &window);
                            }
                        });
                    }
                    Err(_) if now >= window.from => {
                        tally.lock().unwrap_or_else(|p| p.into_inner()).missed += 1;
                    }
                    Err(_) => {}
                }
                // Finished requests are collected as they go, so the set stays as small as
                // the connections.
                while tasks.try_join_next().is_some() {}
                next += every;
            }
        }
    }
    while tasks.join_next().await.is_some() {}
    let ended = Instant::now();
    let stopped = stop.fired();
    let measured_until = ended.min(window.to);
    let elapsed_ms = if measured_until > window.from {
        u64::try_from((measured_until - window.from).as_millis()).unwrap_or(u64::MAX)
    } else {
        0
    };
    let mut t = std::mem::take(&mut *tally.lock().unwrap_or_else(|p| p.into_inner()));
    t.latencies.sort_unstable();
    LoadReport {
        latencies: t.latencies,
        requests: t.requests,
        failed: t.failed,
        errors: t.errors,
        missed: t.missed,
        elapsed_ms,
        stopped,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use clusia_core::cockpit::RunSide;
    use clusia_core::system::{HttpMethod, SEND_GUARD};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::tests::lab::{Lab, pr};
    use crate::tests::system_http::guarded;
    use crate::tests::system_lab::{stop_live_system, store_live_system, system_lab};

    /// What the fake system saw.
    #[derive(Default)]
    struct Seen {
        total: AtomicU64,
        now: AtomicU64,
        most: AtomicU64,
    }

    /// An HTTP/1.1 server on `127.0.0.1:0` that answers the `n`th request (from 0) with
    /// `answer(n)`: a status, a delay before it, and extra header lines. Connections are kept
    /// alive.
    async fn fake_system(
        answer: impl Fn(u64) -> (u16, u64, &'static str) + Send + Sync + 'static,
    ) -> (u16, Arc<Seen>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Seen::default());
        let answer = Arc::new(answer);
        let shared = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let (seen, answer) = (shared.clone(), answer.clone());
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        let head_end = loop {
                            if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                break at + 4;
                            }
                            match socket.read(&mut chunk).await {
                                Ok(0) | Err(_) => return,
                                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                            }
                        };
                        let head = String::from_utf8_lossy(&buf[..head_end]).to_lowercase();
                        let length: usize = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse().ok())
                            .unwrap_or(0);
                        while buf.len() < head_end + length {
                            match socket.read(&mut chunk).await {
                                Ok(0) | Err(_) => return,
                                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                            }
                        }
                        buf.drain(..head_end + length);
                        let n = seen.total.fetch_add(1, Ordering::SeqCst);
                        let now = seen.now.fetch_add(1, Ordering::SeqCst) + 1;
                        seen.most.fetch_max(now, Ordering::SeqCst);
                        let (status, delay, extra) = answer(n);
                        tokio::time::sleep(Duration::from_millis(delay)).await;
                        seen.now.fetch_sub(1, Ordering::SeqCst);
                        let reply =
                            format!("HTTP/1.1 {status} X\r\ncontent-length: 2\r\n{extra}\r\nok");
                        if socket.write_all(reply.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                });
            }
        });
        (port, seen)
    }

    fn request(port: u16, target: &str) -> SendRequest {
        SendRequest {
            method: HttpMethod::Get,
            port,
            target: target.into(),
            headers: vec![("x-fake".into(), "1".into())],
            body: None,
        }
    }

    async fn lab_on(ports: &[u16]) -> Lab {
        let (lab, _api) = system_lab(vec![]).await;
        store_live_system(&lab, 7, ports);
        lab
    }

    fn plan(lab: &Lab, port: u16, connections: u32, mode: LoadMode, ms: (u64, u64)) -> LoadPlan {
        let url = guarded(&lab.shared, &pr(7), RunSide::Pr, port, "/load").unwrap();
        LoadPlan::of(
            url,
            &request(port, "/load"),
            connections,
            mode,
            Duration::from_millis(ms.0),
            Duration::from_millis(ms.1),
            Duration::from_secs(2),
        )
    }

    #[test]
    fn percentiles_use_nearest_rank() {
        let values: Vec<u64> = (1..=100).collect();
        assert_eq!(percentile(&values, 50), Some(50));
        assert_eq!(percentile(&values, 95), Some(95));
        assert_eq!(percentile(&values, 99), Some(99));
        assert_eq!(percentile(&[7], 99), Some(7));
        assert_eq!(percentile(&[], 50), None);
        assert_eq!(percentile(&[1, 2, 3], 50), Some(2));
    }

    #[test]
    fn metrics_are_in_the_units_the_cockpit_keeps() {
        let report = LoadReport {
            latencies: vec![1_000, 2_000, 3_000, 4_000],
            requests: 4,
            failed: 1,
            elapsed_ms: 2_000,
            ..LoadReport::default()
        };
        let m = report.metrics();
        assert_eq!(m[&Metric::RequestsPerSec], 2_000);
        assert_eq!(m[&Metric::ErrorRate], 2_500);
        assert_eq!(m[&Metric::P50], 2_000);
        assert_eq!(m[&Metric::P99], 4_000);
        let empty = LoadReport::default().metrics();
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[&Metric::RequestsPerSec], 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn closed_loop_keeps_connections_busy() {
        let (port, seen) = fake_system(|_| (200, 20, "")).await;
        let lab = lab_on(&[port]).await;
        let report = generate(
            plan(&lab, port, 4, LoadMode::Closed, (0, 500)),
            &StopFlag::new(),
        )
        .await;
        assert_eq!(seen.most.load(Ordering::SeqCst), 4);
        assert!(report.requests >= 40, "{report:?}");
        assert_eq!(report.failed, 0);
        assert_eq!(report.latencies.len() as u64, report.requests);
        assert!(report.latencies[0] >= 20_000_000);
        assert!(report.latencies.windows(2).all(|w| w[0] <= w[1]));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn open_loop_holds_the_rate_and_counts_missed_ticks() {
        let (port, _seen) = fake_system(|_| (200, 0, "")).await;
        let lab = lab_on(&[port]).await;
        let report = generate(
            plan(&lab, port, 4, LoadMode::Open { rate: 50 }, (0, 1_000)),
            &StopFlag::new(),
        )
        .await;
        assert!((35..=55).contains(&report.requests), "{report:?}");
        assert_eq!(report.missed, 0);

        let (slow, _) = fake_system(|_| (200, 100, "")).await;
        let lab = lab_on(&[slow]).await;
        let report = generate(
            plan(&lab, slow, 1, LoadMode::Open { rate: 50 }, (0, 1_000)),
            &StopFlag::new(),
        )
        .await;
        assert!(report.requests <= 11, "{report:?}");
        assert!(report.missed >= 30, "{report:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn warm_up_requests_are_not_counted() {
        let (port, seen) = fake_system(|_| (200, 10, "")).await;
        let lab = lab_on(&[port]).await;
        let report = generate(
            plan(&lab, port, 2, LoadMode::Closed, (300, 300)),
            &StopFlag::new(),
        )
        .await;
        let total = seen.total.load(Ordering::SeqCst);
        assert!(report.requests > 0);
        assert!(total >= report.requests + 30, "{total} vs {report:?}");
        assert!((250..=350).contains(&report.elapsed_ms), "{report:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn errors_are_counted_by_status_connection_and_timeout() {
        let (port, _) = fake_system(|n| {
            if n % 2 == 1 {
                (503, 0, "")
            } else {
                (200, 0, "")
            }
        })
        .await;
        let lab = lab_on(&[port]).await;
        let report = generate(
            plan(&lab, port, 1, LoadMode::Closed, (0, 300)),
            &StopFlag::new(),
        )
        .await;
        let errors = report.errors();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].text, "503 Service Unavailable");
        assert!(
            report.failed * 2 >= report.requests - 1 && report.failed * 2 <= report.requests + 1
        );
        let rate = report.metrics()[&Metric::ErrorRate];
        assert!((4_000..=6_000).contains(&rate), "{rate}");

        let (slow, _) = fake_system(|_| (200, 1_000, "")).await;
        let lab = lab_on(&[slow]).await;
        let mut timing = plan(&lab, slow, 1, LoadMode::Closed, (0, 600));
        timing.request_timeout = Duration::from_millis(100);
        let report = generate(timing, &StopFlag::new()).await;
        assert!(report.requests >= 3);
        assert_eq!(report.failed, report.requests);
        assert_eq!(report.errors()[0].text, "timeout");
        assert!(report.latencies.is_empty());

        let gone = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed = gone.local_addr().unwrap().port();
        drop(gone);
        let lab = lab_on(&[closed]).await;
        let report = generate(
            plan(&lab, closed, 1, LoadMode::Closed, (0, 200)),
            &StopFlag::new(),
        )
        .await;
        assert!(report.requests >= 1);
        assert_eq!(report.errors()[0].text, "connection error");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_stop_ends_every_worker_at_once() {
        let (port, seen) = fake_system(|_| (200, 5_000, "")).await;
        let lab = lab_on(&[port]).await;
        let stop = StopFlag::new();
        let firing = stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            firing.fire();
        });
        let began = std::time::Instant::now();
        let report = generate(plan(&lab, port, 8, LoadMode::Closed, (0, 10_000)), &stop).await;
        assert!(began.elapsed() < Duration::from_secs(1));
        assert!(report.stopped);
        assert_eq!(report.requests, 0);
        let sent = seen.total.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(seen.total.load(Ordering::SeqCst), sent);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn nothing_is_sent_after_the_deadline() {
        let (port, seen) = fake_system(|_| (200, 5, "")).await;
        let lab = lab_on(&[port]).await;
        let began = std::time::Instant::now();
        let report = generate(
            plan(&lab, port, 4, LoadMode::Open { rate: 200 }, (100, 300)),
            &StopFlag::new(),
        )
        .await;
        assert!(began.elapsed() < Duration::from_millis(1_500));
        assert!(!report.stopped);
        let sent = seen.total.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(seen.total.load(Ordering::SeqCst), sent);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn the_generator_follows_no_redirect() {
        let (elsewhere, other) = fake_system(|_| (200, 0, "")).await;
        let location: &'static str =
            Box::leak(format!("location: http://127.0.0.1:{elsewhere}/\r\n").into_boxed_str());
        let (port, _) = fake_system(move |_| (302, 0, location)).await;
        let lab = lab_on(&[port]).await;
        let report = generate(
            plan(&lab, port, 2, LoadMode::Closed, (0, 200)),
            &StopFlag::new(),
        )
        .await;
        assert!(report.requests > 0);
        assert_eq!(report.failed, 0);
        assert_eq!(other.total.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn the_guard_refuses_another_reviews_port_and_a_stopped_system() {
        let (port, _) = fake_system(|_| (200, 0, "")).await;
        let lab = lab_on(&[port]).await;
        assert!(guarded(&lab.shared, &pr(7), RunSide::Pr, port, "/").is_ok());
        assert_eq!(
            guarded(&lab.shared, &pr(5), RunSide::Pr, port, "/").unwrap_err(),
            SEND_GUARD
        );
        assert_eq!(
            guarded(&lab.shared, &pr(7), RunSide::Pr, port, "//elsewhere/").unwrap_err(),
            SEND_GUARD
        );
        stop_live_system(&lab, 7);
        assert_eq!(
            guarded(&lab.shared, &pr(7), RunSide::Pr, port, "/").unwrap_err(),
            SEND_GUARD
        );
    }

    #[tokio::test]
    async fn main_has_no_ports_until_its_system_runs() {
        let (port, _) = fake_system(|_| (200, 0, "")).await;
        let lab = lab_on(&[port]).await;
        assert_eq!(
            guarded(&lab.shared, &pr(7), RunSide::Main, port, "/").unwrap_err(),
            SEND_GUARD
        );
    }
}
