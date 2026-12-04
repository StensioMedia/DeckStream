use super::*;
use serde_json::json;
use std::{
    io::{BufRead, Cursor},
    net::{TcpListener, TcpStream},
    thread,
};

#[test]
fn rejects_invalid_headers_events_and_oversize_input_before_connect() {
    for (token, pane) in [("", "%1"), ("abc\r\n", "%1"), ("abc", "%1\n")] {
        let error = send_session_start(1, token, pane, &b"{}"[..]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
    assert_eq!(
        send_event_with_role(1, "", "%1", "SessionStart", b"{}".as_slice(), None)
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
    let too_large = vec![0; LIMIT + 1];
    for (event, body) in [
        ("not-an-event", b"{}".as_slice()),
        ("Stop", too_large.as_slice()),
    ] {
        assert_eq!(
            send_event(1, "test", "", event, body).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}

fn read_permission_request(socket: TcpStream, expected: &[u8], role: Option<&str>) -> TcpStream {
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    let mut reader = BufReader::new(socket);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert!(reader.read_line(&mut headers).unwrap() > 0 && headers.len() < 16_384);
    }
    assert!(headers.starts_with("POST /hooks/claude/PermissionRequest HTTP/1.1\r\n"));
    assert!(headers.contains("Authorization: Bearer test-only\r\n"));
    assert!(headers.contains("X-DeckStream-Pane: %7\r\n"));
    assert_eq!(
        headers
            .lines()
            .find_map(|s| s.strip_prefix("X-DeckStream-Session-Role: ")),
        role
    );
    assert!(headers.contains(&format!("Content-Length: {}\r\n", expected.len())));
    let mut body = vec![0; expected.len()];
    reader.read_exact(&mut body).unwrap();
    assert_eq!(body.as_slice(), expected);
    reader.into_inner()
}

#[test]
fn team_marker_preserves_a_full_mebibyte_hook_body() {
    let mut body = br#"{"session_id":"test","agent_id":"original"}"#.to_vec();
    body.resize(LIMIT, b' ');
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::scope(|scope| {
        scope.spawn(|| {
            let (socket, _) = listener.accept().unwrap();
            let mut socket = read_permission_request(socket, &body, Some("teammate"));
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                .unwrap();
        });
        let response = send_event_with_role(
            port,
            "test-only",
            "%7",
            "PermissionRequest",
            body.as_slice(),
            Some(true),
        );
        assert_eq!(response.unwrap(), json!({}));
    });
}

#[test]
fn permission_decisions_round_trip_as_complete_json_objects() {
    for (decision, chunked) in [
        (
            json!({"behavior":"allow","updatedPermissions":[{"type":"addRules","behavior":"allow"}]}),
            true,
        ),
        (json!({"behavior":"deny","message":"Avslå"}), false),
    ] {
        let request = br#"{"hook_event_name":"PermissionRequest","session_id":"test"}"#;
        let expected =
            json!({"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":decision}});
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let payload = serde_json::to_vec(&expected).unwrap();
        let server = thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            let mut socket = read_permission_request(socket, request, None);
            if chunked {
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
                    .unwrap();
                for part in payload.chunks(11) {
                    write!(socket, "{:x};part=yes\r\n", part.len()).unwrap();
                    socket.write_all(part).unwrap();
                    socket.write_all(b"\r\n").unwrap();
                }
                socket.write_all(b"0\r\nX-Done: yes\r\n\r\n").unwrap();
            } else {
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                    payload.len()
                )
                .unwrap();
                socket.write_all(&payload).unwrap();
            }
        });
        assert_eq!(
            send_event(
                port,
                "test-only",
                "%7",
                "PermissionRequest",
                request.as_slice()
            )
            .unwrap(),
            expected
        );
        server.join().unwrap();
    }
}

#[test]
fn empty_result_and_close_framing_handle_non_permission_hooks() {
    let mut reader = Cursor::new(b"HTTP/1.0 200 OK\r\nConnection: close\r\n\r\n{}");
    assert_eq!(response::json(&mut reader).unwrap(), json!({}));
    let mut ack = Cursor::new(b"HTTP/1.1 204 No Content\r\n\r\n");
    response::success(&mut ack).unwrap();
}

#[test]
fn refuses_ambiguous_truncated_oversize_and_non_object_responses() {
    for raw in [
        "HTTP/1.1 403 Forbidden\r\nContent-Length: 2\r\n\r\n{}",
        "HTTP/1.1 200 OK\r\nContent-Length: 1048577\r\n\r\n",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n{}",
        "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n{}",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}XX0\r\n\r\n",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n100001\r\n",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\nContent-Length: 2\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]",
    ] {
        assert!(response::json(&mut Cursor::new(raw.as_bytes())).is_err());
    }
}

#[test]
fn a_peer_sending_intermittent_bytes_cannot_extend_the_deadline() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let sender = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        for _ in 0..20 {
            if socket.write_all(b"x").is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
    });
    let mut stream = DeadlineStream::connect(address, TIMEOUT, Duration::from_millis(130)).unwrap();
    let mut data = Vec::new();
    let error = stream.read_to_end(&mut data).unwrap_err();
    assert!(matches!(
        error.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
    ));
    drop(stream);
    sender.join().unwrap();
}
