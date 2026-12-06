// Include the transport so its Windows-only PowerShell implementation can be exercised directly.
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
    fn powershell_sends_requests_reads_replies_and_reuses_its_process() {
        // Loopback exercises the actual Windows helper without depending on an external service.
        // HTTPS uses the same HttpWebRequest path, with TLS and certificate validation supplied by Windows.
        let body = r#"{"protocol":1,"watching":true,"upload_interval_s":2,"version":"0.10.0","update":null}"#;
        let (port, request) = dashboard(format!("HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{body}"));
        let answer = https::get(&format!("http://127.0.0.1:{port}/api/agent?pc=Living%20room")).expect("PowerShell did not answer");
        assert_eq!(parse_line(&answer), parse_reply(body), "{answer}");
        assert!(request.join().unwrap().starts_with("GET /api/agent?pc=Living%20room "));

        let (port, request) = dashboard("HTTP/1.0 404 Not Found\r\nContent-Type: application/json\r\n\r\n{}".into());
        let answer = https::get(&format!("http://127.0.0.1:{port}/api/agent?pc=PC")).expect("PowerShell stopped answering");
        assert!(answer.starts_with("404 "), "{answer}");
        assert_eq!(parse_line(&answer), None);
        request.join().unwrap();
    }
}
