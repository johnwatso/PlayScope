#[path = "../src/push.rs"]
mod push;
#[path = "../src/settings.rs"]
mod settings;

#[cfg(test)]
mod connection_tests {
    use super::push;
    use std::io::{Read, Write};
    fn response(code: u16) -> (push::Config, std::thread::JoinHandle<()>) {
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port=listener.local_addr().unwrap().port();
        let thread=std::thread::spawn(move || {
            let (mut stream,_)=listener.accept().unwrap();
            stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut request=Vec::new();
            loop {
                let mut chunk=[0u8; 1024];
                let n=stream.read(&mut chunk).unwrap();
                assert!(n>0);
                request.extend_from_slice(&chunk[..n]);
                let text=String::from_utf8_lossy(&request);
                if let Some((headers,body))=text.split_once("\r\n\r\n") {
                    let length:usize=headers.lines().find_map(|line| line.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
                    if body.len()>=length {
                        assert!(headers.contains("POST /api/v2/write?org=test%20org&bucket=hopwatch&precision=s HTTP/1.1"));
                        assert!(headers.contains("Authorization: Token test-token"));
                        assert!(body.starts_with("playscope_connection_check value=1i "));
                        break;
                    }
                }
            }
            write!(stream,"HTTP/1.1 {code} Test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        (push::Config { host:"127.0.0.1".into(),port,org:"test org".into(),bucket:"hopwatch".into(),token:"test-token".into(),pc:"Test PC".into() },thread)
    }
    #[test]
    fn confirms_write_access_using_real_http_request() {
        let (config,server)=response(204);
        assert!(push::test_connection(&config).is_ok());
        server.join().unwrap();
    }
    #[test]
    fn explains_rejected_token_and_missing_bucket() {
        for (code, message) in [(403,"Authorization failed"),(404,"bucket not found")] {
            let (config,server)=response(code);
            assert!(push::test_connection(&config).unwrap_err().contains(message));
            server.join().unwrap();
        }
    }
}
