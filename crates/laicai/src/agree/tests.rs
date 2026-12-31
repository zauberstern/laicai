//! What a server sends a replica, heard by one that writes everything down.

use super::*;

/// A replica that holds nothing yet, and what the server says to it.
struct Ear(TcpStream);

/// What came: after how much, how much of each file, and whether it is the last.
#[derive(Debug, PartialEq)]
struct Heard(Held, [u32; 2], bool);

impl Ear {
    fn hear(&mut self) -> Heard {
        let mut front = [0; 25];
        self.0.read_exact(&mut front).unwrap();
        let size = |at: [usize; 4]| u32::from_le_bytes(at.map(|at| front[at]));
        let sizes = [size([16, 17, 18, 19]), size([20, 21, 22, 23])];
        let much = usize::try_from(sizes[0] + sizes[1]).unwrap();
        self.0.read_exact(&mut vec![0; much]).unwrap();
        Heard(read_pair(&front), sizes, front[24] == 1)
    }

    fn holds(&mut self, held: Held) {
        self.0.write_all(&pair(held)).unwrap();
    }

    fn hears_nothing_for(&mut self, time: Duration) {
        self.0.set_read_timeout(Some(time)).unwrap();
        let mut one = [0; 1];
        let heard = self.0.peek(&mut one);
        assert!(heard.is_err(), "the server spoke");
        self.0.set_read_timeout(Some(SLOW)).unwrap();
    }
}

struct Room(PathBuf);

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Room {
    /// A server whose files are empty, and its one replica, taken up.
    fn new(name: &str) -> (Room, Agreeing, Ear) {
        let dir = std::env::temp_dir().join(format!("laicai-agree-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let room = Room(dir);
        room.write("journal", b"");
        room.write("log", b"");
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = door.local_addr().unwrap().to_string();
        let path = |file| room.0.join(file).to_str().unwrap().to_owned();
        let agreeing = Agreeing::open(&at, "", "all", 20, &path("journal"), &path("log")).unwrap();
        lock(&agreeing.meeting).target = Some((0, 0));
        agreeing.meeting.1.notify_all();
        let (mut line, _) = door.accept().unwrap();
        let mut hello = HELLO.to_vec();
        let nothing =
            digest_since(&room.0.join("journal"), &room.0.join("log"), (0, 0), (0, 0)).unwrap();
        for _ in 0..2 {
            hello.extend_from_slice(&pair((0, 0)));
            hello.extend_from_slice(&nothing.0);
        }
        hello.extend_from_slice(&[7; 16]);
        line.write_all(&hello).unwrap();
        line.read_exact(&mut [0; 1]).unwrap();
        let mut ear = Ear(line);
        assert_eq!(ear.hear(), Heard((0, 0), [0, 0], true));
        ear.holds((0, 0));
        (room, agreeing, ear)
    }

    fn write(&self, file: &str, bytes: &[u8]) {
        let mut file = File::options()
            .create(true)
            .append(true)
            .open(self.0.join(file))
            .unwrap();
        file.write_all(bytes).unwrap();
    }
}

#[test]
fn a_flush_goes_out_before_this_disk_has_it_and_counts_only_after() {
    let (room, mut agreeing, mut ear) = Room::new("ahead");
    agreeing.ahead(0, b"abc", b"defgh");
    assert_eq!(ear.hear(), Heard((0, 0), [3, 5], false));
    // However long the disk takes, longer than between two questions whether
    // the replica is there, it is not told that the flush counts.
    ear.hears_nothing_for(BEAT + BEAT / 2);
    room.write("journal", b"abc");
    room.write("log", b"defgh");
    let kept = std::thread::spawn(move || {
        agreeing.agree(3).unwrap();
        agreeing
    });
    assert_eq!(ear.hear(), Heard((3, 5), [0, 0], true));
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        !kept.is_finished(),
        "the replica has not said that it holds it"
    );
    ear.holds((3, 5));
    let agreeing = kept.join().unwrap();

    // The next goes the same way, from where the first ended.
    agreeing.ahead(3, b"", b"ij");
    assert_eq!(ear.hear(), Heard((3, 5), [0, 2], false));
}

#[test]
fn a_replica_that_is_behind_and_a_flush_too_large_wait_for_the_files() {
    let (room, mut agreeing, mut ear) = Room::new("behind");
    // More than one piece: it could not be compared whole after a power cut.
    let large = vec![1; usize::try_from(PIECE).unwrap() + 1];
    agreeing.ahead(0, b"", &large);
    ear.hears_nothing_for(BEAT / 4);
    room.write("log", &large);
    let kept = std::thread::spawn(move || {
        agreeing.agree(0).unwrap();
        agreeing
    });
    let most = u32::try_from(PIECE).unwrap();
    assert_eq!(ear.hear(), Heard((0, 0), [0, most], false));
    assert_eq!(ear.hear(), Heard((0, PIECE), [0, 1], true));
    ear.holds((0, PIECE + 1));
    let agreeing = kept.join().unwrap();

    // It does not have what comes before this one.
    agreeing.ahead(9, b"", b"x");
    ear.hears_nothing_for(BEAT / 4);
}
