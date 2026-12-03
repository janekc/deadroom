use sim::thing::{Class, Kind};
use sim::{GameResult, Settings, World, maps};

#[test]
fn idle_player_is_eaten() {
    let mut w = World::new(Settings::default(), &maps::load(0), 7);
    let mut max_z = 0;
    let mut min_life = f64::MAX;
    for _ in 0..30_000 {
        w.step([None, None]);
        max_z = max_z.max(w.count(Class::Zombie));
        if let Some(Kind::Player(p)) = w.player(0).map(|t| &t.kind) {
            min_life = min_life.min(p.c.life);
        }
        if w.result.is_some() {
            break;
        }
    }
    eprintln!("tick {} zombies max {} min life {} result {:?}", w.tick, max_z, min_life, w.result);
    assert!(max_z > 0, "zombies spawned");
    assert!(min_life < 200.0, "player got hurt");
    assert_eq!(w.result, Some(GameResult::GameOver));
}
