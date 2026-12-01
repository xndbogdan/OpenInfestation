//! Unit tests for the udp code.

use super::*;

fn loopback(port: u16) -> SearchTarget {
    SearchTarget {
        broadcast: false,
        addresses: vec![SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))],
    }
}

/// Polls `step` until it answers, for loopback datagrams in flight.
fn settle<T>(mut step: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = step() {
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(3), "nothing arrived");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn next(session: &mut NetSession) -> Received {
    settle(|| session.receive(Instant::now()))
}

/// `join` waits for the host's answer, so the host polls meanwhile.
fn join(
    host: &mut NetSession,
    info: &SessionInfo,
    name: &str,
) -> Result<NetSession, NetSessionError> {
    let (info, name) = (info.clone(), name.to_string());
    let joining = std::thread::spawn(move || NetSession::join(&info, &name));
    while !joining.is_finished() {
        host.poll(Instant::now());
        std::thread::sleep(Duration::from_millis(1));
    }
    host.poll(Instant::now());
    joining.join().unwrap()
}

/// The rules the test host plays by.
const RULES: u32 = 0b10_0110_0101;

fn hosted() -> (NetSession, SessionInfo) {
    let host = NetSession::host("HOSTBOX", "alice", 0, RULES, Instant::now()).unwrap();
    let mut search = SessionSearch::new(loopback(host.port().unwrap())).unwrap();
    let mut host = host;
    let info = settle(|| {
        host.poll(Instant::now());
        search.refresh(Instant::now()).into_iter().next()
    });
    (host, info)
}

#[test]
fn every_packet_round_trips() {
    let roster = Roster {
        host: 7,
        entries: vec![
            RosterEntry {
                id: 7,
                name: "host".into(),
                address: None,
            },
            RosterEntry {
                id: 9,
                name: "guest".into(),
                address: Some("10.0.0.2:5000".parse().unwrap()),
            },
        ],
    };
    for packet in [
        Packet::Query {
            application: APPLICATION,
            nonce: 3,
        },
        Packet::Session {
            nonce: 3,
            instance: 0x1122_3344_5566_7788,
            name: "HOSTBOX".into(),
            players: 2,
            max_players: 16,
            version: GAME_VERSION.into(),
            network: NETWORK_VERSION,
        },
        Packet::Join {
            instance: 5,
            nonce: 6,
            name: "bob".into(),
            version: GAME_VERSION.into(),
            network: NETWORK_VERSION,
        },
        Packet::Welcome {
            instance: 5,
            nonce: 6,
            local: 9,
            rules: RULES,
            roster: roster.clone(),
        },
        Packet::Refused {
            nonce: 6,
            reason: 1,
            version: GAME_VERSION.into(),
            network: NETWORK_VERSION,
        },
        Packet::Roster {
            instance: 5,
            roster,
        },
        Packet::Data {
            instance: 5,
            from: 9,
            data: vec![1, 2, 3, 4, 5],
        },
        Packet::Ping {
            instance: 5,
            from: 9,
        },
        Packet::Leave {
            instance: 5,
            from: 9,
        },
    ] {
        assert_eq!(Packet::decode(&packet.encode()), Some(packet));
    }
    assert_eq!(Packet::decode(b"XXXX\x01\x08"), None);
    let mut truncated = Packet::Ping {
        instance: 5,
        from: 9,
    }
    .encode();
    truncated.pop();
    assert_eq!(Packet::decode(&truncated), None);
}

/// 1.x sent no versions under format byte 1 (network 1); of its packets only the
/// search reply is read.
#[test]
fn a_1x_search_reply_is_read_and_nothing_else_from_1x() {
    let mut reply = b"INFN\x01\x02".to_vec();
    reply.extend(3u32.to_le_bytes());
    reply.extend(5u64.to_le_bytes());
    reply.extend(b"\x06OLDBOX\x01\x10");
    assert_eq!(
        Packet::decode(&reply),
        Some(Packet::Session {
            nonce: 3,
            instance: 5,
            name: "OLDBOX".into(),
            players: 1,
            max_players: 16,
            version: "1.x".into(),
            network: 1,
        })
    );
    let mut ping = Packet::Ping {
        instance: 5,
        from: 9,
    }
    .encode();
    ping[4] = 1;
    assert_eq!(Packet::decode(&ping), None);
}

/// A 1.x host answers the search's 1.x query; it is listed as 1.x, and a
/// join is refused here, before anything is sent.
#[test]
fn a_1x_host_is_listed_and_refused_with_a_message() {
    let old_host = UdpSocket::bind("127.0.0.1:0").unwrap();
    old_host.set_nonblocking(true).unwrap();
    let mut search = SessionSearch::new(loopback(old_host.local_addr().unwrap().port())).unwrap();
    let mut buffer = [0u8; MAX_DATAGRAM];
    let info = settle(|| {
        while let Some((_, from)) = next_datagram(&old_host, &mut buffer) {
            // 1.x reads only its own format byte.
            if buffer[4] == 1 && buffer[5] == 1 {
                let mut reply = b"INFN\x01\x02".to_vec();
                reply.extend(&buffer[22..26]);
                reply.extend(5u64.to_le_bytes());
                reply.extend(b"\x06OLDBOX\x01\x10");
                old_host.send_to(&reply, from).unwrap();
            }
        }
        search.refresh(Instant::now()).into_iter().next()
    });
    assert_eq!((info.version.as_str(), info.network), ("1.x", 1));
    assert_eq!(info.label(), "[1.x] OLDBOX");
    let Err(NetSessionError::Version(message)) = NetSession::join(&info, "bob") else {
        panic!("a 1.x session joined");
    };
    assert!(message.contains("1.x") && message.ends_with("the host needs to update"));
}

/// A session from another version with the same network version is
/// listed with its version and joins; the guest plays by the host's rules.
#[test]
fn a_compatible_version_joins_and_takes_the_host_rules() {
    let (mut host, info) = hosted();
    let other = SessionInfo {
        version: "0.0.1".into(),
        ..info
    };
    assert_eq!(other.label(), "[0.0.1] HOSTBOX");
    let guest = join(&mut host, &other, "bob").unwrap();
    assert_eq!((host.rules(), guest.rules()), (RULES, RULES));
}

/// A join from another version is refused with the host's version, and a
/// newer host's session tells this game to update.
#[test]
fn another_version_is_refused() {
    let (mut host, info) = hosted();
    assert!(info.compatible());
    assert_eq!(info.label(), "HOSTBOX");
    let guest = UdpSocket::bind("127.0.0.1:0").unwrap();
    let join = Packet::Join {
        instance: info.instance,
        nonce: 4,
        name: "old".into(),
        version: "0.9.0".into(),
        network: NETWORK_VERSION - 1,
    };
    guest.send_to(&join.encode(), info.address).unwrap();
    guest
        .set_read_timeout(Some(Duration::from_millis(10)))
        .unwrap();
    let mut buffer = [0u8; MAX_DATAGRAM];
    let refusal = settle(|| {
        host.poll(Instant::now());
        let (length, _) = guest.recv_from(&mut buffer).ok()?;
        Packet::decode(&buffer[..length])
    });
    assert_eq!(
        refusal,
        Packet::Refused {
            nonce: 4,
            reason: REFUSED_VERSION,
            version: GAME_VERSION.into(),
            network: NETWORK_VERSION,
        }
    );
    assert_eq!(host.players().len(), 1);
    let newer = SessionInfo {
        version: "99.0.0".into(),
        network: NETWORK_VERSION + 1,
        ..info.clone()
    };
    let Err(NetSessionError::Version(message)) = NetSession::join(&newer, "bob") else {
        panic!("a newer session joined");
    };
    assert!(message.ends_with("this game needs to update"));
}

#[test]
fn an_address_defaults_to_the_port_and_blank_searches_the_network() {
    assert_eq!(
        SearchTarget::parse("  ").unwrap(),
        SearchTarget {
            broadcast: true,
            addresses: vec![]
        }
    );
    assert_eq!(
        SearchTarget::parse("127.0.0.1").unwrap().addresses,
        vec!["127.0.0.1:47630".parse::<SocketAddr>().unwrap()]
    );
    assert_eq!(
        SearchTarget::parse("127.0.0.1:2350").unwrap().addresses,
        vec!["127.0.0.1:2350".parse::<SocketAddr>().unwrap()]
    );
    assert!(SearchTarget::parse("no such host.invalid").is_err());
}

/// A search finds the host; a join creates the player on the host, and both
/// directions carry game messages from the sender's id.
#[test]
fn a_searched_session_takes_a_player_and_carries_messages() {
    let (mut host, info) = hosted();
    assert_eq!(info.name, "HOSTBOX");
    assert_eq!((info.players, info.max_players), (1, 16));
    let mut guest = join(&mut host, &info, "bob").unwrap();
    assert!(host.is_host() && !guest.is_host());
    assert_eq!(
        next(&mut host),
        Received::System(SystemMessage::PlayerCreated {
            id: guest.local_id(),
            name: "bob".into()
        })
    );
    guest.send_all(b"from bob");
    assert_eq!(
        next(&mut host),
        Received::Game {
            from: guest.local_id(),
            data: b"from bob".to_vec()
        }
    );
    host.send_all(b"from alice");
    assert_eq!(
        next(&mut guest),
        Received::Game {
            from: host.local_id(),
            data: b"from alice".to_vec()
        }
    );
    assert_eq!(guest.players().len(), 2);
}

/// A second guest is created on the first through the host's list, the
/// guests reach each other directly, and a guest that leaves is destroyed.
#[test]
fn guests_learn_each_other_and_a_leaving_player_is_destroyed() {
    let (mut host, info) = hosted();
    let mut first = join(&mut host, &info, "bob").unwrap();
    let second = join(&mut host, &info, "carol").unwrap();
    let second_id = second.local_id();
    assert_eq!(
        next(&mut first),
        Received::System(SystemMessage::PlayerCreated {
            id: second_id,
            name: "carol".into()
        })
    );
    second.send_all(b"hi");
    assert_eq!(
        next(&mut first),
        Received::Game {
            from: second_id,
            data: b"hi".to_vec()
        }
    );
    second.close();
    let destroyed = Received::System(SystemMessage::PlayerDestroyed {
        id: second_id,
        name: "carol".into(),
    });
    assert_eq!(
        settle(|| host
            .receive(Instant::now())
            .filter(|message| *message == destroyed)),
        destroyed
    );
    assert_eq!(
        settle(|| first
            .receive(Instant::now())
            .filter(|message| *message == destroyed)),
        destroyed
    );
}

/// When the host leaves, the lowest remaining id becomes the host
/// (DPSYS_HOST) and answers searches.
#[test]
fn the_lowest_remaining_player_becomes_the_host() {
    let (mut host, info) = hosted();
    let mut first = join(&mut host, &info, "bob").unwrap();
    let mut second = join(&mut host, &info, "carol").unwrap();
    settle(|| {
        first.poll(Instant::now());
        (first.players().len() == 3).then_some(())
    });
    let lowest = first.local_id().min(second.local_id());
    host.close();
    let became = Received::System(SystemMessage::BecameHost);
    let (new_host, other) = if first.local_id() == lowest {
        (&mut first, &mut second)
    } else {
        (&mut second, &mut first)
    };
    assert_eq!(
        settle(|| new_host
            .receive(Instant::now())
            .filter(|message| *message == became)),
        became
    );
    assert!(new_host.is_host());
    settle(|| {
        other.poll(Instant::now());
        (!other.is_host() && other.players().len() == 2).then_some(())
    });
    let mut search = SessionSearch::new(loopback(new_host.port().unwrap())).unwrap();
    let found = settle(|| {
        new_host.poll(Instant::now());
        search.refresh(Instant::now()).into_iter().next()
    });
    assert_eq!(found.players, 2);
}

/// A guest silent for the keep-alive timeout leaves; a host silent that long
/// migrates away; a list that no longer names a player loses its session.
#[test]
fn silence_and_the_hosts_list_end_players() {
    let (mut host, info) = hosted();
    let mut guest = join(&mut host, &info, "bob").unwrap();
    let guest_id = guest.local_id();
    assert!(matches!(
        next(&mut host),
        Received::System(SystemMessage::PlayerCreated { .. })
    ));
    let later = Instant::now() + TIMEOUT + Duration::from_secs(1);
    host.poll(later);
    assert_eq!(
        host.receive(later),
        Some(Received::System(SystemMessage::PlayerDestroyed {
            id: guest_id,
            name: "bob".into()
        }))
    );
    // The host's next list leaves the guest out.
    host.poll(later + KEEPALIVE);
    assert_eq!(
        settle(|| guest
            .receive(Instant::now())
            .filter(|message| *message == Received::System(SystemMessage::SessionLost))),
        Received::System(SystemMessage::SessionLost)
    );
}

#[test]
fn a_full_session_is_not_listed_and_refuses_a_join() {
    let (mut host, info) = hosted();
    let mut guests = Vec::new();
    for index in 1..MAX_PLAYERS {
        guests.push(join(&mut host, &info, &format!("guest{index}")).unwrap());
    }
    let mut search = SessionSearch::new(loopback(host.port().unwrap())).unwrap();
    for _ in 0..20 {
        host.poll(Instant::now());
        assert!(search.refresh(Instant::now()).is_empty());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(matches!(
        join(&mut host, &info, "late"),
        Err(NetSessionError::Refused(_))
    ));
}

/// A send to a closed port makes Windows fail the next read with
/// `ConnectionReset`; the datagrams behind it are still read.
#[test]
fn a_closed_port_does_not_end_the_read_loop() {
    let reader = UdpSocket::bind("127.0.0.1:0").unwrap();
    reader.set_nonblocking(true).unwrap();
    let closed = UdpSocket::bind("127.0.0.1:0").unwrap();
    let closed_address = closed.local_addr().unwrap();
    drop(closed);
    reader.send_to(&[1], closed_address).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
    sender.send_to(&[7], reader.local_addr().unwrap()).unwrap();
    let mut buffer = [0u8; 8];
    let (length, _) = settle(|| next_datagram(&reader, &mut buffer));
    assert_eq!(&buffer[..length], &[7]);
}

/// A subnet's broadcast is the address with the mask's host bits set.
#[test]
fn a_subnet_broadcast_sets_the_host_bits() {
    let broadcast = |a: [u8; 4], m: [u8; 4]| subnet_broadcast(a.into(), m.into());
    assert_eq!(
        broadcast([192, 168, 1, 23], [255, 255, 255, 0]),
        Ipv4Addr::new(192, 168, 1, 255)
    );
    assert_eq!(
        broadcast([10, 8, 0, 2], [255, 255, 0, 0]),
        Ipv4Addr::new(10, 8, 255, 255)
    );
}

/// Every adapter broadcast the host reports is a usable, distinct one.
#[cfg(windows)]
#[test]
fn the_adapters_subnet_broadcasts_leave_out_loopback_and_repeats() {
    let found = subnet_broadcasts();
    for (at, address) in found.iter().enumerate() {
        assert!(!address.is_loopback() && !address.is_unspecified());
        assert!(!found[..at].contains(address));
    }
}
