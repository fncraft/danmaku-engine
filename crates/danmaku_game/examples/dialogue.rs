//! Run with `cargo run -p danmaku_game --example dialogue`.
use danmaku_game::dialogue::{Dialogue, Line};
use std::io::{self, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

const INTRO: &[Line] = &[
    Line::new("Tower", "Pilot, count the lights on the runway."),
    Line::new("Pilot", "Five. Wait... six.").with_speed(8),
    Line::new("Tower", "We only installed five.").with_speed(0),
];

fn main() -> io::Result<()> {
    println!("Press Enter to reveal the line or advance.");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in io::stdin().lines() {
            if line.is_err() || tx.send(()).is_err() {
                break;
            }
        }
    });
    let mut scene = Dialogue::new(INTRO).unwrap();
    let mut printed = 0;
    print!("{}: ", scene.line().speaker);
    loop {
        print!("{}", &scene.visible()[printed..]);
        io::stdout().flush()?;
        printed = scene.visible().len();
        let advance = match rx.recv_timeout(Duration::from_secs_f64(1.0 / 120.0)) {
            Ok(()) => true,
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let next = advance && scene.complete();
        if scene.tick(advance) {
            break;
        }
        if next {
            printed = 0;
            print!("\n{}: ", scene.line().speaker);
        }
    }
    println!();
    Ok(())
}
