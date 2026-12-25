//! Many games at once.
//!
//! Threads take the next game nobody has taken yet, so a slow game holds
//! up nobody. Games share nothing but the days they read, and what comes
//! out does not depend on how many threads there are.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use super::day::Day;
use super::game::{ACTION, Game, GameError, Move, Rules, Start};

/// One place for a game.
#[derive(Default)]
struct Table {
    /// Which day the game is of, and the game.
    game: Option<(usize, Game)>,
    /// What its agents see.
    sees: Vec<i64>,
    /// The game that comes next, once all that were asked for are there.
    next: Option<(usize, Game)>,
}

/// What the threads are asked to do.
enum Work {
    /// Start these games: which table, which day, and where.
    Start(Vec<(usize, usize, Start)>),
    /// Play a step in every table.
    Step(Vec<i64>),
}

struct Job {
    work: Work,
    next: AtomicUsize,
}

struct Shared {
    days: Vec<Day>,
    rules: Rules,
    tables: Vec<Mutex<Table>>,
}

/// Many games, side by side.
pub struct Hall {
    shared: Arc<Shared>,
    threads: Vec<Sender<Arc<Job>>>,
    done: Receiver<Result<(), (usize, GameError)>>,
}

/// What a thread left behind when it panicked is still what it says it is:
/// a game that has not finished its step, which nobody asks for again.
fn lock(table: &Mutex<Table>) -> MutexGuard<'_, Table> {
    table.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// Does what is left of a job.
    fn work(&self, job: &Job) -> Result<(), (usize, GameError)> {
        let mut result = Ok(());
        loop {
            let at = job.next.fetch_add(1, Ordering::Relaxed);
            let done = match &job.work {
                Work::Start(starts) => {
                    let Some((table, day, start)) = starts.get(at) else {
                        break;
                    };
                    self.start(*table, *day, start).map_err(|e| (*table, e))
                }
                Work::Step(moves) => {
                    if at >= self.tables.len() {
                        break;
                    }
                    self.step(at, moves).map_err(|e| (at, e))
                }
            };
            // The lowest table that failed is the one that is told of, so
            // that the answer does not depend on the threads.
            if let Err(e) = done
                && result
                    .as_ref()
                    .err()
                    .is_none_or(|(t, _): &(usize, _)| e.0 < *t)
            {
                result = Err(e);
            }
        }
        result
    }

    fn start(&self, table: usize, day: usize, start: &Start) -> Result<(), GameError> {
        let mut table = lock(self.tables.get(table).ok_or(GameError::Start)?);
        let of = self.days.get(day).ok_or(GameError::Start)?;
        table.next = Some((day, Game::new(of, self.rules, start.clone())?));
        Ok(())
    }

    fn step(&self, at: usize, moves: &[i64]) -> Result<(), GameError> {
        let mut table = lock(&self.tables[at]);
        let Table { game, sees, .. } = &mut *table;
        let (day, game) = game.as_mut().ok_or(GameError::Over)?;
        let day = &self.days[*day];
        let each = ACTION * usize::try_from(self.rules.agents).unwrap_or(0);
        let own = moves.get(at * each..(at + 1) * each);
        game.step(day, own.ok_or(GameError::Move)?)?;
        sees.clear();
        game.see(day, sees);
        Ok(())
    }
}

impl Hall {
    /// Room for `games` games of these days, played by `threads` threads.
    pub fn new(
        days: Vec<Day>,
        rules: Rules,
        games: usize,
        threads: usize,
    ) -> Result<Hall, GameError> {
        if !rules.sound() || games == 0 {
            return Err(GameError::Rules);
        }
        let shared = Arc::new(Shared {
            days,
            rules,
            tables: (0..games).map(|_| Mutex::default()).collect(),
        });
        let (tell, done) = channel();
        // The thread that asks works too.
        let threads = (1..threads.min(games))
            .map(|_| {
                let (send, jobs) = channel::<Arc<Job>>();
                let (shared, tell) = (Arc::clone(&shared), tell.clone());
                thread::spawn(move || {
                    for job in jobs {
                        if tell.send(shared.work(&job)).is_err() {
                            break;
                        }
                    }
                });
                send
            })
            .collect();
        Ok(Hall {
            shared,
            threads,
            done,
        })
    }

    /// The days its games are of.
    #[must_use]
    pub fn days(&self) -> &[Day] {
        &self.shared.days
    }

    /// The rules of its games.
    #[must_use]
    pub fn rules(&self) -> &Rules {
        &self.shared.rules
    }

    /// How many games there is room for.
    #[must_use]
    pub fn games(&self) -> usize {
        self.shared.tables.len()
    }

    fn run(&mut self, work: Work) -> Result<(), (usize, GameError)> {
        let job = Arc::new(Job {
            work,
            next: AtomicUsize::new(0),
        });
        let mut asked = 0;
        for thread in &self.threads {
            asked += usize::from(thread.send(Arc::clone(&job)).is_ok());
        }
        let mut results = vec![self.shared.work(&job)];
        for _ in 0..asked {
            // A thread that is gone took its share of the job with it.
            results.push(self.done.recv().unwrap_or(Err((0, GameError::Book))));
        }
        let failed = results.into_iter().filter_map(Result::err);
        failed.min_by_key(|(at, _)| *at).map_or(Ok(()), Err)
    }

    /// Starts games: at which table, of which day, and where. A table that
    /// had a game has the new one instead. If one cannot start, or a table
    /// is named twice, none does and the error says which table's it is.
    pub fn start(&mut self, starts: Vec<(usize, usize, Start)>) -> Result<(), (usize, GameError)> {
        let mut tables: Vec<usize> = starts.iter().map(|s| s.0).collect();
        tables.sort_unstable();
        if let Some(twice) = tables.windows(2).find(|w| w[0] == w[1]) {
            return Err((twice[0], GameError::Start));
        }
        let done = self.run(Work::Start(starts));
        for table in tables.iter().filter_map(|t| self.shared.tables.get(*t)) {
            let mut table = lock(table);
            let next = table.next.take();
            let (Ok(()), Some((day, game))) = (&done, next) else {
                continue;
            };
            table.sees.clear();
            game.see(&self.shared.days[day], &mut table.sees);
            table.game = Some((day, game));
        }
        done
    }

    /// Plays one step of every game. `moves` has [`ACTION`] numbers for
    /// each agent of each table, in sequence. If a table has no game, or
    /// one that is over, or a move is not one, no game moves and the error
    /// says which table's it is.
    pub fn step(&mut self, moves: Vec<i64>) -> Result<(), (usize, GameError)> {
        let agents = usize::try_from(self.shared.rules.agents).unwrap_or(usize::MAX);
        if moves.len() != self.games() * agents * ACTION {
            return Err((0, GameError::Move));
        }
        for (at, own) in moves.chunks(agents * ACTION).enumerate() {
            if !self.look(at, |game| !game.over()).unwrap_or(false) {
                return Err((at, GameError::Over));
            }
            if own.chunks(ACTION).any(|m| Move::read(m).is_none()) {
                return Err((at, GameError::Move));
            }
        }
        self.run(Work::Step(moves))
    }

    /// Writes what the agents at these tables see, one table after another.
    pub fn see(&self, tables: impl IntoIterator<Item = usize>, out: &mut Vec<i64>) {
        for table in tables {
            if let Some(table) = self.shared.tables.get(table) {
                out.extend_from_slice(&lock(table).sees);
            }
        }
    }

    /// The day the game at a table is of.
    #[must_use]
    pub fn day(&self, table: usize) -> Option<&Day> {
        let table = lock(self.shared.tables.get(table)?);
        self.shared.days.get(table.game.as_ref()?.0)
    }

    /// Looks at the game at a table.
    pub fn look<T>(&self, table: usize, look: impl FnOnce(&Game) -> T) -> Option<T> {
        let table = lock(self.shared.tables.get(table)?);
        table.game.as_ref().map(|(_, game)| look(game))
    }
}
