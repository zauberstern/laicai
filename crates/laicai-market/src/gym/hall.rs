//! Many games at once. A thread takes the next game nobody has, and what
//! comes out does not depend on how many threads there are.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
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
    /// Play a step at these tables, each with its share of the moves.
    Step(Vec<usize>, Vec<i64>),
    /// Copy the game at the first table of each pair to the second.
    Fork(Vec<(usize, usize)>),
}

/// What a thread says of its share of a job. Each job has a line of its own
/// for that, which ends when all its threads are done with it or gone.
type Done = Result<(), (usize, GameError)>;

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
    threads: Vec<Sender<(Arc<Job>, Sender<Done>)>>,
}

/// What a thread left behind when it panicked is still what it says it is:
/// a game that has not finished its step, which nobody asks for again.
fn lock(table: &Mutex<Table>) -> MutexGuard<'_, Table> {
    table.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The lowest table that is named twice.
fn twice(tables: &[usize]) -> Option<usize> {
    let mut tables = tables.to_vec();
    tables.sort_unstable();
    tables.windows(2).find(|w| w[0] == w[1]).map(|w| w[0])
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
                Work::Step(tables, moves) => {
                    let Some(table) = tables.get(at) else {
                        break;
                    };
                    self.step(*table, at, moves).map_err(|e| (*table, e))
                }
                Work::Fork(copies) => {
                    let Some((from, to)) = copies.get(at) else {
                        break;
                    };
                    self.fork(*from, *to);
                    Ok(())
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

    fn fork(&self, from: usize, to: usize) {
        // Let go of the one before taking the other: another thread may be
        // copying the other way.
        let game = lock(&self.tables[from]).game.clone();
        lock(&self.tables[to]).next = game;
    }

    /// Plays a step at a table, whose moves are the `at`th there are.
    fn step(&self, table: usize, at: usize, moves: &[i64]) -> Result<(), GameError> {
        let mut table = lock(&self.tables[table]);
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
        // The thread that asks works too.
        let threads = (1..threads.min(games))
            .map(|_| {
                let (send, jobs) = channel::<(Arc<Job>, Sender<Done>)>();
                let shared = Arc::clone(&shared);
                thread::spawn(move || {
                    for (job, tell) in jobs {
                        if tell.send(shared.work(&job)).is_err() {
                            break;
                        }
                    }
                });
                send
            })
            .collect();
        Ok(Hall { shared, threads })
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
        let (tell, done) = channel();
        let mut asked = 0;
        for thread in &self.threads {
            let job = (Arc::clone(&job), tell.clone());
            asked += usize::from(thread.send(job).is_ok());
        }
        drop(tell);
        let mut results = vec![self.shared.work(&job)];
        for _ in 0..asked {
            // A thread that is gone took its share of the job with it.
            results.push(done.recv().unwrap_or(Err((0, GameError::Book))));
        }
        let failed = results.into_iter().filter_map(Result::err);
        failed.min_by_key(|(at, _)| *at).map_or(Ok(()), Err)
    }

    /// Starts games: at which table, of which day, and where. A table that
    /// had a game has the new one instead. If one cannot start, or a table
    /// is named twice, none does and the error says which table's it is.
    pub fn start(&mut self, starts: Vec<(usize, usize, Start)>) -> Result<(), (usize, GameError)> {
        let tables: Vec<usize> = starts.iter().map(|s| s.0).collect();
        if let Some(table) = twice(&tables) {
            return Err((table, GameError::Start));
        }
        let done = self.run(Work::Start(starts));
        self.place(&tables, done.is_ok());
        done
    }

    /// Copies running games: from which table, to which. The copy is the
    /// same game to the byte and goes its own way from there; what was at
    /// its table is gone. A table that is copied from and to gives what it
    /// had before. If a table copied from has no running game, or one is
    /// copied to twice or is not there, nothing is copied and the error
    /// says which.
    pub fn fork(&mut self, copies: Vec<(usize, usize)>) -> Result<(), (usize, GameError)> {
        for (from, to) in &copies {
            if !self.look(*from, |game| !game.over()).unwrap_or(false) {
                return Err((*from, GameError::Over));
            }
            if *to >= self.games() {
                return Err((*to, GameError::Start));
            }
        }
        let tables: Vec<usize> = copies.iter().map(|c| c.1).collect();
        if let Some(table) = twice(&tables) {
            return Err((table, GameError::Start));
        }
        let done = self.run(Work::Fork(copies));
        self.place(&tables, done.is_ok());
        done
    }

    /// Puts the games that were made ready in their places, or drops them.
    fn place(&self, tables: &[usize], good: bool) {
        for table in tables.iter().filter_map(|t| self.shared.tables.get(*t)) {
            let mut table = lock(table);
            let next = table.next.take();
            let (true, Some((day, game))) = (good, next) else {
                continue;
            };
            table.sees.clear();
            game.see(&self.shared.days[day], &mut table.sees);
            table.game = Some((day, game));
        }
    }

    /// Plays one step of every game, with [`ACTION`] numbers in `moves` for
    /// each agent of each table. If a table has no running game or a move is
    /// not one, nothing moves and the error names the table.
    pub fn step(&mut self, moves: Vec<i64>) -> Result<(), (usize, GameError)> {
        self.step_at((0..self.games()).collect(), moves)
    }

    /// Plays one step at these tables and leaves the others as they are. The
    /// moves come in the order the tables are named in. As with
    /// [`Hall::step`], all of them move or none does.
    pub fn step_at(
        &mut self,
        tables: Vec<usize>,
        moves: Vec<i64>,
    ) -> Result<(), (usize, GameError)> {
        let agents = usize::try_from(self.shared.rules.agents).unwrap_or(usize::MAX);
        if moves.len() != tables.len() * agents * ACTION {
            return Err((0, GameError::Move));
        }
        if let Some(table) = twice(&tables) {
            return Err((table, GameError::Move));
        }
        for (table, own) in tables.iter().zip(moves.chunks(agents * ACTION)) {
            if !self.look(*table, |game| !game.over()).unwrap_or(false) {
                return Err((*table, GameError::Over));
            }
            if own.chunks(ACTION).any(|m| Move::read(m).is_none()) {
                return Err((*table, GameError::Move));
            }
        }
        self.run(Work::Step(tables, moves))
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
