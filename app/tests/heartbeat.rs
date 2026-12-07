// Include the transport so its Windows-only WinHTTP implementation can be exercised directly.
#[cfg(windows)]
#[path = "../src/winhttp.rs"]
mod winhttp;
include!("../src/agent.rs");

#[cfg(windows)]
mod windows_transport {
    use super::*;

    fn dashboard(response: String) -> (u16, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8(request).unwrap()
        });
        (port, thread)
    }

    #[test]
    fn winhttp_sends_requests_and_reads_replies() {
        // Loopback exercises WinHTTP without depending on an external service. HTTPS is the same call, with TLS and
        // certificate checks done by Windows.
        let body = r#"{"protocol":1,"watching":true,"upload_interval_s":2,"version":"0.10.0","update":null}"#;
        let (port, request) = dashboard(format!("HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{body}"));
        let answer = fetch_https(&format!("http://127.0.0.1:{port}/api/agent?pc=Living%20room"));
        assert_eq!(answer, parse_reply(body));
        assert!(answer.is_some());
        assert!(request.join().unwrap().starts_with("GET /api/agent?pc=Living%20room "));

        let (port, request) = dashboard("HTTP/1.0 404 Not Found\r\nContent-Type: application/json\r\n\r\n{}".into());
        assert_eq!(fetch_https(&format!("http://127.0.0.1:{port}/api/agent?pc=PC")), None);
        request.join().unwrap();

        // A redirect is not followed.
        let (port, request) = dashboard("HTTP/1.0 302 Found\r\nLocation: http://127.0.0.1:1/\r\n\r\n".into());
        assert_eq!(fetch_https(&format!("http://127.0.0.1:{port}/api/agent?pc=PC")), None);
        request.join().unwrap();
    }
}
