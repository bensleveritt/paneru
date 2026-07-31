use bevy::prelude::*;

use crate::ecs::BProcess;
use crate::events::Event;
use crate::manager::{Origin, Size, Window};
use crate::platform::ProcessSerialNumber;

use super::*;

const OTHER_PROCESS_ID: i32 = 7;
const OTHER_WINDOW_ID: i32 = 42;

fn untracked_app_harness() -> (TestHarness, ProcessSerialNumber) {
    let harness = TestHarness::new().with_windows(1);
    harness
        .mock_state
        .spawn_app(OTHER_PROCESS_ID, "other", "OtherApp");

    let origin = Origin::ZERO;
    let size = Size::new(TEST_WINDOW_WIDTH, TEST_WINDOW_HEIGHT);
    harness.mock_state.spawn_window(
        OTHER_PROCESS_ID,
        TEST_WORKSPACE_ID,
        OTHER_WINDOW_ID,
        IRect::from_corners(origin, origin + size),
    );

    let psn = ProcessSerialNumber {
        high: 0,
        low: OTHER_PROCESS_ID.cast_unsigned(),
    };
    (harness, psn)
}

fn processes_with_psn(world: &mut World, psn: ProcessSerialNumber) -> usize {
    let mut query = world.query::<&BProcess>();
    query
        .iter(world)
        .filter(|BProcess(process)| process.psn() == psn)
        .count()
}

#[test]
fn test_front_switch_adopts_untracked_process() {
    let (harness, psn) = untracked_app_harness();

    harness
        .on_iteration(0, move |world, _| {
            assert_eq!(
                processes_with_psn(world, psn),
                1,
                "front switch should adopt the untracked process"
            );

            let mut windows = world.query::<&Window>();
            assert!(
                windows
                    .iter(world)
                    .any(|window| window.id() == OTHER_WINDOW_ID),
                "the adopted application should contribute its windows"
            );
        })
        .run(vec![Event::ApplicationFrontSwitched { psn }]);
}

#[test]
fn test_front_switch_adopts_a_process_once() {
    let (mut harness, psn) = untracked_app_harness();

    let world = harness.world();
    world.write_message(Event::ApplicationFrontSwitched { psn });
    world.write_message(Event::ApplicationFrontSwitched { psn });
    for _ in 0..5 {
        harness.app.update();
    }

    assert_eq!(
        processes_with_psn(harness.world(), psn),
        1,
        "repeated front switches should not duplicate the process"
    );
}
