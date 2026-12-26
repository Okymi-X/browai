//! What makes the cursor of the AI look alive: it leans into its way, its antenna swings, it
//! looks where it goes, blinks, nods at its work and shakes its head when something fails.
//! All of it is for the person who watches. A page only ever meets the plain way of the mouse.

use super::figure::Pose;
use std::f64::consts::{PI, TAU};
use std::time::Duration;

type Pair = (f64, f64);

/// The arc of a way, as a part of its length and at most in pixels.
const BOW: (f64, f64) = (0.1, 34.0);
/// The speed that already bends it a lot, in pixels per second.
const BRISK: f64 = 900.0;
const LEAN: f64 = 0.27;
const SWING: f64 = 0.7;
/// How much the antenna stays behind when the body turns.
const TRAIL: f64 = 0.07;
const PRESSED: f64 = 0.84;
/// The speed of the size at a nod, and of the antenna.
const NOD: (f64, f64) = (-2.4, 5.0);
/// Between two nods, however fast the work goes.
const NOD_AGAIN: f64 = 0.11;
/// How long it still looks at its work, in seconds.
const AT_WORK: f64 = 0.3;
const BLINK: f64 = 0.17;
const GLANCE: f64 = 0.9;
/// One line of the text it reads, and the least it reads.
const LINE: f64 = 0.5;
const SHAKE: f64 = 0.55;
/// How long a failure can be seen in its face.
const SORRY: f64 = 1.4;
const ASLEEP: f64 = 0.1;
/// Pauses between two small movements while the AI thinks. After the last it dozes off.
const PAUSES: [f64; 4] = [2.8, 4.4, 3.2, 5.0];
const AWAKE: usize = 24;
/// Springs are followed in steps of this many seconds, however rarely the screen is drawn.
const STEP: f64 = 1.0 / 240.0;

/// Goes to its goal and swings past it, less with more `damping`: 1 never does.
struct Spring {
    value: f64,
    speed: f64,
    goal: f64,
    pull: f64,
    damping: f64,
}

impl Spring {
    fn new(value: f64, pull: f64, damping: f64) -> Self {
        Self {
            value,
            speed: 0.0,
            goal: value,
            pull,
            damping,
        }
    }

    fn step(&mut self) {
        let back = self.pull * self.pull * (self.goal - self.value);
        self.speed += (back - 2.0 * self.damping * self.pull * self.speed) * STEP;
        self.value += self.speed * STEP;
    }

    fn is_still(&self) -> bool {
        (self.goal - self.value).abs() < 0.004 && self.speed.abs() < 0.05
    }
}

pub struct Life {
    lean: Spring,
    antenna: Spring,
    size: Spring,
    gaze: [Spring; 2],
    lids: Spring,
    mouth: Spring,
    /// Seconds it has lived. Nothing passes while it is still.
    now: f64,
    /// Where the tip was at the last look.
    tip: Option<Pair>,
    speed: Pair,
    work: Pair,
    works_until: f64,
    nodded: f64,
    blinked: f64,
    glanced: f64,
    glances: Pair,
    reads_since: Option<f64>,
    reads_until: f64,
    failed: f64,
    pauses: usize,
}

impl Default for Life {
    fn default() -> Self {
        let never = f64::NEG_INFINITY;
        Self {
            lean: Spring::new(0.0, 22.0, 0.4),
            antenna: Spring::new(0.0, 18.0, 0.17),
            // It pops up when it is seen for the first time.
            size: Spring {
                goal: 1.0,
                ..Spring::new(0.0, 32.0, 0.42)
            },
            gaze: [Spring::new(0.0, 28.0, 0.9), Spring::new(0.0, 28.0, 0.9)],
            lids: Spring::new(1.0, 14.0, 1.0),
            mouth: Spring::new(1.0, 20.0, 0.7),
            now: 0.0,
            tip: None,
            speed: (0.0, 0.0),
            work: (0.0, 0.0),
            works_until: never,
            nodded: never,
            blinked: never,
            glanced: never,
            glances: (0.0, 0.0),
            reads_since: None,
            reads_until: never,
            failed: never,
            pauses: 0,
        }
    }
}

impl Life {
    pub fn pose(&self) -> Pose {
        let blink = (self.now - self.blinked) / BLINK;
        let shut = if (0.0..1.0).contains(&blink) {
            (PI * blink).sin()
        } else {
            0.0
        };
        Pose {
            lean: self.lean.value,
            antenna: self.antenna.value,
            size: self.size.value.max(0.0),
            gaze: (self.gaze[0].value, self.gaze[1].value),
            lids: self.lids.value * (1.0 - shut),
            mouth: self.mouth.value,
        }
    }

    /// Something is done, so it is awake.
    pub fn stir(&mut self) {
        self.pauses = 0;
        self.lids.goal = 1.0;
    }

    pub fn press(&mut self, is_pressed: bool) {
        self.size.goal = if is_pressed { PRESSED } else { 1.0 };
        if is_pressed {
            self.blinked = self.now;
            self.look_at((-1.0, -0.8));
        }
    }

    /// A small piece of work, such as a letter or a notch of the wheel, in this direction.
    pub fn work(&mut self, toward: Pair) {
        self.look_at(toward);
        if self.now - self.nodded > NOD_AGAIN {
            self.nodded = self.now;
            self.size.speed = NOD.0;
            let side = if self.antenna.speed > 0.0 { -1.0 } else { 1.0 };
            self.antenna.speed += side * NOD.1;
        }
    }

    fn look_at(&mut self, toward: Pair) {
        self.work = toward;
        self.works_until = self.now + AT_WORK;
    }

    /// Its eyes go along lines until `rest`, and at least to the end of one.
    pub fn read(&mut self) {
        self.reads_since = Some(self.now);
        self.reads_until = f64::INFINITY;
    }

    pub fn rest(&mut self) {
        if let Some(since) = self.reads_since {
            let lines = ((self.now - since) / LINE).ceil().max(1.0);
            self.reads_until = since + lines * LINE;
        }
    }

    pub fn fail(&mut self) {
        self.failed = self.now;
    }

    /// How long to the next small movement while nothing is done. None once it is asleep.
    pub fn pause(&self) -> Option<Duration> {
        let pause = PAUSES[self.pauses % PAUSES.len()];
        (self.pauses < AWAKE).then(|| Duration::from_secs_f64(pause))
    }

    /// That movement: it blinks, looks around while it thinks, or falls asleep.
    pub fn idle(&mut self) {
        self.pauses += 1;
        if self.pauses >= AWAKE {
            self.lids.goal = ASLEEP;
        } else if self.pauses.is_multiple_of(2) {
            self.glanced = self.now;
            let side = if self.pauses.is_multiple_of(4) {
                -0.8
            } else {
                0.9
            };
            self.glances = (side, -0.9);
            self.antenna.speed += side * NOD.1;
        } else {
            self.blinked = self.now;
        }
    }

    /// Lets time pass, with the tip where it is now. Returns false once everything is still.
    pub fn live(&mut self, passed: Duration, tip: Pair) -> bool {
        // After a pause of the screen it goes on where it was.
        let passed = passed.as_secs_f64().clamp(STEP, 0.05);
        let before = self.tip.replace(tip).unwrap_or(tip);
        let speed = |from: f64, to: f64| (to - from) / passed;
        let new = (speed(before.0, tip.0), speed(before.1, tip.1));
        self.speed = (
            self.speed.0 + (new.0 - self.speed.0) * 0.5,
            self.speed.1 + (new.1 - self.speed.1) * 0.5,
        );
        self.set_goals();
        for _ in 0..(passed / STEP).round() as u32 {
            self.now += STEP;
            for spring in self.springs() {
                spring.step();
            }
        }
        // Something may just have ended, and has to go back yet.
        self.set_goals();
        !self.is_still()
    }

    fn set_goals(&mut self) {
        let (across, down) = (self.speed.0 / BRISK, self.speed.1 / BRISK);
        // The body hangs from the tip to the lower right and stays behind on the way.
        let shake = self.now - self.failed;
        self.lean.goal = if shake < SHAKE {
            0.2 * (shake / SHAKE * 2.0 * TAU).sin()
        } else {
            LEAN * (0.78 * across - 0.62 * down).tanh()
        };
        self.antenna.goal = -SWING * across.tanh() - TRAIL * self.lean.speed;
        self.mouth.goal = if shake < SORRY { -0.8 } else { 1.0 };
        let gaze = self.gaze_wanted(across, down);
        self.gaze[0].goal = gaze.0;
        self.gaze[1].goal = gaze.1;
    }

    fn gaze_wanted(&mut self, across: f64, down: f64) -> Pair {
        if self.now >= self.reads_until {
            self.reads_since = None;
        }
        if across.hypot(down) > 0.05 {
            return ((across * 2.0).tanh(), (down * 2.0).tanh());
        }
        if self.now < self.works_until {
            return self.work;
        }
        if let Some(since) = self.reads_since {
            let line = (self.now - since) / LINE;
            return (line.fract() * 1.8 - 0.9, (line.floor() % 3.0) * 0.5 - 0.3);
        }
        if self.now - self.glanced < GLANCE {
            return self.glances;
        }
        (0.0, 0.0)
    }

    fn springs(&mut self) -> [&mut Spring; 7] {
        let [across, down] = &mut self.gaze;
        [
            &mut self.lean,
            &mut self.antenna,
            &mut self.size,
            across,
            down,
            &mut self.lids,
            &mut self.mouth,
        ]
    }

    fn is_still(&mut self) -> bool {
        let is_calm = self.reads_since.is_none()
            && self.now >= self.works_until
            && self.now - self.blinked >= BLINK
            && self.now - self.glanced >= GLANCE
            && self.now - self.failed >= SORRY;
        is_calm && self.springs().into_iter().all(|spring| spring.is_still())
    }
}

/// How far the drawn cursor is beside a straight way when a part of it is done. A hand never
/// goes straight; it goes in an arc, here over the way or to the right of it.
pub fn bow(from: Pair, to: Pair, done: f64) -> Pair {
    let (across, down) = (to.0 - from.0, to.1 - from.1);
    let length = across.hypot(down);
    if length < 1.0 {
        return (0.0, 0.0);
    }
    let far = (length * BOW.0).min(BOW.1) * (PI * done.clamp(0.0, 1.0)).sin();
    let most = if across.abs() > down.abs() {
        across
    } else {
        down
    };
    let side = -most.signum();
    (-down / length * far * side, across / length * far * side)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(16);

    /// Lives with the tip at rest until it is still, and returns the seconds that took.
    fn settle(life: &mut Life) -> f64 {
        let frames = (1..2000).find(|_| !life.live(FRAME, (0.0, 0.0)));
        f64::from(frames.expect("it comes to rest")) * FRAME.as_secs_f64()
    }

    #[test]
    fn a_way_is_an_arc_that_starts_and_ends_at_its_places() {
        for to in [(400.0, 0.0), (-400.0, 30.0), (10.0, 300.0), (0.0, -300.0)] {
            let from = (0.0, 0.0);
            for end in [0.0, 1.0] {
                let (across, down) = bow(from, to, end);
                assert!(across.hypot(down) < 1e-9);
            }
            let (across, down) = bow(from, to, 0.5);
            assert!((29.0..=BOW.1).contains(&across.hypot(down)), "{to:?}");
            let is_flat = f64::abs(to.0) > f64::abs(to.1);
            assert!(if is_flat { down < 0.0 } else { across > 0.0 }, "{to:?}");
        }
        assert_eq!(bow((5.0, 5.0), (5.0, 5.0), 0.5), (0.0, 0.0));
    }

    #[test]
    fn it_leans_back_on_its_way_and_comes_to_rest() {
        let mut life = Life::default();
        settle(&mut life);
        for step in 0..12 {
            life.live(FRAME, (f64::from(step) * 25.0, 0.0));
        }
        let pose = life.pose();
        assert!(pose.lean > 0.1 && pose.antenna < -0.2 && pose.gaze.0 > 0.8);
        let mut widest: f64 = 0.0;
        while life.live(FRAME, (275.0, 0.0)) {
            widest = widest.max(life.pose().lean.abs());
        }
        let pose = life.pose();
        assert!(widest < 0.6 && pose.lean.abs() < 0.01 && pose.gaze.0.abs() < 0.01);
    }

    #[test]
    fn everything_it_does_ends() {
        type Act = fn(&mut Life);
        let acts: [Act; 5] = [
            |life| {
                life.press(true);
                life.press(false);
            },
            |life| life.work((0.0, 1.0)),
            |life| {
                life.read();
                life.rest();
            },
            Life::fail,
            Life::idle,
        ];
        let mut life = Life::default();
        for act in acts {
            settle(&mut life);
            act(&mut life);
            let took = settle(&mut life);
            assert!((0.1..3.5).contains(&took), "{took}");
            assert!((life.pose().size - 1.0).abs() < 0.01 && life.pose().mouth > 0.9);
        }
    }

    #[test]
    fn it_dozes_off_and_wakes_up() {
        let mut life = Life::default();
        while life.pause().is_some() {
            life.idle();
        }
        settle(&mut life);
        assert!(life.pose().lids < 0.2);
        life.stir();
        settle(&mut life);
        assert!(life.pause().is_some() && life.pose().lids > 0.9);
    }
}
