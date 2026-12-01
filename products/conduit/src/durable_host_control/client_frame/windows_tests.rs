use super::*;
use socket2::{Domain, SockAddr, Socket, Type};
use std::{net::Shutdown, time::Duration};

#[test]
fn local_control_windows_socket_dispatches_authenticated_json() {
    let root = std::env::temp_dir().join(format!("cctl-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("control.sock");
    let address = SockAddr::unix(&path).unwrap();
    let listener = super::super::windows_listener::Listener::bind(&root).unwrap();

    let timeout = Duration::from_secs(3);
    let token = [23; 32];
    let mut runtime = DurableHostRuntime::new("windows".into(), "test".into(), StdHost::new());
    for offered in [[0; 32], token] {
        let mut client = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
        client.connect_timeout(&address, timeout).unwrap();
        client.set_write_timeout(Some(timeout)).unwrap();
        client.set_read_timeout(Some(timeout)).unwrap();
        write_frame(
            &mut client,
            &Request::Status {
                protocol: PROTOCOL,
                token: offered.to_vec(),
            },
        )
        .unwrap();
        client.shutdown(Shutdown::Write).unwrap();

        let (mut owner, _) = listener.accept().unwrap();
        serve_windows_client(&mut owner, &mut runtime, &token);
        drop(owner);
        let reply: Response = read_frame(&mut client).unwrap();
        if offered == token {
            assert!(
                matches!(reply, Response::Status { protocol: PROTOCOL, target_id, .. }
                if target_id == "windows")
            );
        } else {
            assert!(
                matches!(reply, Response::Refused { protocol: PROTOCOL, code }
                if code == "unauthorized")
            );
        }
    }

    drop(listener);
    fs::remove_file(path).unwrap();
    fs::remove_dir(root).unwrap();
}
