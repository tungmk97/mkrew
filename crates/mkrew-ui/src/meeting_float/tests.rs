use super::*;

fn screen(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

#[test]
fn a_row_without_a_translation_shows_its_original() {
    for language in [Language::Both, Language::Original, Language::Translation] {
        assert_eq!(
            cells(language, false),
            (Cell::Original, None),
            "{language:?}"
        );
    }
    let both = (Cell::Original, Some(Cell::Translation));
    assert_eq!(cells(Language::Both, true), both);
    assert_eq!(cells(Language::Original, true), (Cell::Original, None));
    assert_eq!(
        cells(Language::Translation, true),
        (Cell::Translation, None)
    );
}

#[test]
fn the_language_button_comes_back_to_where_it_began() {
    let labels = [
        Language::Both,
        Language::Both.next(),
        Language::Both.next().next(),
    ]
    .map(Language::label);
    assert_eq!(labels, ["EN + VI", "EN", "VI"]);
    assert_eq!(Language::Translation.next(), Language::Both);
}

#[test]
fn the_first_place_is_the_bottom_right_of_mkrews_display() {
    let screens = [screen(0., 0., 1920., 1040.), screen(1920., 0., 1280., 984.)];
    let near = screen(2000., 100., 800., 600.);
    let place = opening_bounds(None, near, &screens, Some(screens[0]));
    assert_eq!(
        place,
        screen(3200. - 24. - 420., 984. - 24. - 320., 420., 320.)
    );
}

#[test]
fn a_place_on_a_lost_display_moves_to_the_primary_one() {
    let main = screen(0., 0., 1366., 728.);
    let saved = SavedBounds {
        x: 3000.,
        y: 200.,
        width: 500.,
        height: 2000.,
    };
    let place = opening_bounds(Some(&saved), main, &[main], Some(main));
    assert!(place.origin.x >= px(0.) && place.right() <= main.right());
    assert!(place.origin.y >= px(0.) && place.bottom() <= main.bottom());
    assert_eq!(place.size.width, px(500.), "its width fits and stays");
}

#[test]
fn a_problem_never_hides_that_others_can_see_the_window() {
    let problem = Some("Client: no sound".to_owned());
    assert_eq!(
        notices(true, true, true, None, problem.clone()),
        [Notice::Exposed, Notice::Problem("Client: no sound".into())]
    );
    assert!(notices(true, true, false, None, None).is_empty());
    assert_eq!(
        notices(false, true, false, None, problem.clone()),
        [Notice::NotConnected],
        "without the daemon the last known problem is a guess"
    );
    assert_eq!(notices(true, false, false, None, problem), [Notice::Ended]);
}

#[test]
fn words_that_could_not_be_read_are_not_missing_in_silence() {
    let unread = Some("timed out".to_owned());
    assert_eq!(
        notices(true, false, false, unread.clone(), None),
        [Notice::Unread("timed out".into()), Notice::Ended]
    );
    assert_eq!(
        notices(false, true, false, unread, None),
        [Notice::NotConnected],
        "the reconnect reads them again"
    );
}
