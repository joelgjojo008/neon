use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SpikeState {
    #[default]
    Running,
    Done,
}

#[derive(Resource, Default)]
pub struct SimTicks(pub u32);

pub fn tick_sim(mut ticks: ResMut<SimTicks>) {
    ticks.0 += 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_minimal_fixed_update() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .init_state::<SpikeState>()
            .init_resource::<SimTicks>()
            .insert_resource(Time::<Fixed>::from_hz(60.0))
            .insert_resource(TimeUpdateStrategy::FixedTimesteps(1))
            .add_systems(FixedUpdate, tick_sim);

        // First update initializes time; subsequent 10 updates step 1 fixed tick each.
        app.update();
        let start = app.world().resource::<SimTicks>().0;
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(app.world().resource::<SimTicks>().0 - start, 10);
    }
}
