//! His corner: the cubes, the plant, the crate and the Sunday painting.

use super::*;
use crate::tasks;

/// Cubes, plant, things in the crate, painting, whether to show it.
type Stands = (Vec<bool>, u8, u32, Vec<u32>, bool);

fn corner(commands: &[BrainCommand]) -> Option<Stands> {
    commands.iter().rev().find_map(|c| match c {
        BrainCommand::Corner {
            cubes,
            plant,
            kept,
            painting,
            show,
        } => Some((cubes.clone(), *plant, *kept, painting.clone(), *show)),
        _ => None,
    })
}

fn acts(commands: &[BrainCommand], id: &str) -> bool {
    let is =
        |c: &BrainCommand| matches!(c, BrainCommand::Perform { activity, .. } if activity == id);
    commands.iter().any(is)
}

fn text(commands: &[BrainCommand]) -> String {
    lines(commands).join("\n")
}

impl Rig {
    /// A session of `minutes` that began `days` ago at noon, written straight down.
    fn focused_on(&mut self, days: i64, minutes: i64) {
        let noon = self.mind.start_of_day().as_second() + 12 * 3600 - days * DAY;
        let db = &self.mind.db;
        tasks::start_focus(db, None, noon, noon + minutes * 60).unwrap();
        tasks::close_focus(db, Timestamp::from_second(noon + minutes * 60).unwrap()).unwrap();
    }

    /// Let `days` and `hours` go by unseen, then someone sits down.
    fn later(&mut self, days: u64, hours: u64) -> Vec<BrainCommand> {
        let hours = days * 24 + hours;
        self.clock.advance(Duration::from_secs(hours * 3600));
        self.work(2)
    }
}

#[test]
fn a_new_body_is_told_what_stands_there_and_then_only_of_changes() {
    let mut r = rig(10, 0);
    let first = commands(r.mind.connected(BODY));
    assert_eq!(corner(&first), Some((vec![], 0, 0, vec![], false)));
    assert_eq!(corner(&r.work(3)), None);
    let kept = r.typed("keep https://example.com/a");
    assert_eq!(corner(&kept), Some((vec![], 0, 1, vec![], false)));
}

#[test]
fn each_finished_task_is_a_cube_until_the_next_morning() {
    let mut r = rig(16, 0);
    r.typed("plan report, gym, bank");
    let done = r.typed("done gym");
    assert!(acts(&done, "stack_cube"));
    assert_eq!(corner(&done), Some((vec![false], 0, 0, vec![], true)));
    r.work(1);
    let done = r.typed("done report");
    r.work(1);
    // The next on the list isn't the main one of the plan.
    assert_eq!(corner(&done).unwrap().0, [false, true]);
    assert_eq!(
        corner(&r.typed("done bank")).unwrap().0,
        [false, true, false]
    );

    // Past midnight they are still last night's, and one more joins them.
    let late = r.later(0, 9);
    assert_eq!((corner(&late), acts(&late, "clear_corner")), (None, false));
    r.typed("add tea");
    assert_eq!(corner(&r.typed("done tea")).unwrap().0.len(), 4);

    let morning = r.later(0, 9);
    assert!(acts(&morning, "clear_corner"));
    assert_eq!(corner(&morning).unwrap().0, [] as [bool; 0]);
    assert!(!acts(&r.work(5), "clear_corner"));
    r.typed("add coffee");
    assert_eq!(corner(&r.typed("done coffee")).unwrap().0, [false]);
}

#[test]
fn a_cube_goes_when_its_task_is_opened_again() {
    let mut r = rig(10, 0);
    r.typed("add gym");
    r.typed("done gym");
    let task = tasks::done_since(&r.mind.db, Timestamp::MIN).unwrap()[0].id;
    let back = commands(r.mind.panel_reopen(task).1);
    assert!(corner(&back).unwrap().0.is_empty());
}

#[test]
fn the_plant_grows_with_the_months_focus_and_starts_again_on_the_first() {
    // The 8th of December 2026.
    let mut r = rig(18, 0);
    let mut size = |minutes| {
        r.focused_on(3, minutes);
        r.mind.plant(jiff::civil::date(2026, 12, 1))
    };
    assert_eq!([size(59), size(1), size(119), size(1)], [0, 1, 1, 2]);
    assert_eq!([size(5 * 60), size(11 * 60), size(60)], [3, 3, 4]);
    // November's.
    r.focused_on(10, 200);
    let sizes = [
        ("December 2026".to_string(), 4),
        ("November 2026".into(), 2),
    ];
    assert_eq!(r.mind.plants(), sizes);
    assert_eq!(corner(&r.work(1)).unwrap().1, 4);
    let new_year = r.later(26, 0);
    assert_eq!(corner(&new_year).unwrap().1, 0);
    assert_eq!(r.mind.plants(), sizes);
}

#[test]
fn it_grows_while_the_session_runs() {
    let mut r = rig(10, 0);
    r.typed("focus 90m on report");
    assert_eq!(corner(&r.work(58)), None);
    let grown = corner(&r.work(3)).unwrap();
    assert_eq!((grown.1, grown.4), (1, false));
}

#[test]
fn the_crate_comes_up_with_a_task_that_shares_its_words() {
    let mut r = rig(10, 0);
    r.typed("keep https://example.com/quarterly-report?key=abc");
    r.typed("keep ask Sam about the lease");
    assert!(text(&r.typed("keep ask Sam about the lease")).contains("already"));
    let start = text(&r.typed("focus 30m on Q4 report"));
    assert!(start.contains("In the crate: https://example.com/quarterly-report?key=abc (crate 1"));
    assert!(!start.contains("lease"), "{start}");
    let list = text(&r.typed("crate"));
    assert!(
        list.starts_with("1. https") && list.contains("\n2. ask Sam"),
        "{list}"
    );

    let note = r.typed("crate 2");
    assert_eq!(text(&note), "From the crate: ask Sam about the lease");
    assert_eq!(corner(&note).unwrap().2, 1);
    let link = r.typed("crate 1");
    assert!(link.iter().any(|c| matches!(c, BrainCommand::RunAction {
        action: Action::OpenUrl { url }, ..
    } if url == "https://example.com/quarterly-report?key=abc")));
    assert!(text(&r.typed("crate 1")).contains("empty"));
}

#[test]
fn on_sunday_he_asks_about_what_was_never_needed() {
    let mut r = rig(12, 0);
    r.typed("keep a note about boats");
    r.typed("keep a note about the report");
    r.typed("focus 5m on report");
    r.typed("done");
    // Saturday, then Sunday the 13th.
    assert!(confirm(&r.later(4, 0)).is_none());
    r.later(0, 20);
    r.typed("keep a note from today");
    let asked = r.later(0, 4);
    let question = text(&asked);
    assert!(
        question.contains("boats") && !question.contains("report"),
        "{question}"
    );
    assert!(!question.contains("today"), "{question}");
    let request_id = confirm(&asked).unwrap();
    let gone = r.send(BodyEvent::ConfirmAnswer {
        request_id,
        yes: false,
    });
    assert_eq!(corner(&gone).unwrap().2, 2);
    assert!(confirm(&r.work(30)).is_none());
}

#[test]
fn sunday_evening_he_paints_the_week_and_it_comes_down_in_the_morning() {
    // Sunday the 13th, 21:00.
    let mut r = rig(12, 0);
    r.later(5, 9);
    r.focused_on(4, 90);
    r.focused_on(0, 30);
    r.focused_on(7, 500);
    let painted = r.work(1);
    assert!(acts(&painted, "paint"));
    let week = vec![0, 0, 90, 0, 0, 0, 30];
    let (_, _, _, painting, show) = corner(&painted).unwrap();
    assert_eq!((painting, show), (week.clone(), true));
    let said = text(&painted);
    assert!(
        said.contains("2h of focus, the most on Wednesday."),
        "{said}"
    );
    assert!(!acts(&r.work(5), "paint"));
    let sundays: Vec<String> = r.mind.paintings().into_iter().map(|p| p.0).collect();
    assert_eq!(sundays, ["2026-12-13", "2026-12-06"]);

    let monday = r.later(0, 12);
    assert!(acts(&monday, "clear_corner"));
    assert!(corner(&monday).unwrap().3.is_empty());
    assert_eq!(r.mind.paintings()[0], ("2026-12-13".to_string(), week));
}

#[test]
fn a_week_without_focus_is_not_painted() {
    let mut r = rig(12, 0);
    assert!(!acts(&r.later(5, 9), "paint"));
    assert!(r.mind.paintings().is_empty());
}
