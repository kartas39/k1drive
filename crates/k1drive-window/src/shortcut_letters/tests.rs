//! Which letter Slint gets for a key, and a real text field that gets it.

use slint::platform::Key as SlintKey;
use slint::ComponentHandle;

use super::*;

const CTRL: ModifiersState = ModifiersState::CONTROL;

fn with(state: ModifiersState) -> HeldModifiers {
    HeldModifiers { state, alt_graph: false }
}

/// What the C, V, X, A and Z keys give with Ctrl, when they type `typed`.
fn on_cvxaz(typed: [&str; 5]) -> String {
    let keys = [KeyCode::KeyC, KeyCode::KeyV, KeyCode::KeyX, KeyCode::KeyA, KeyCode::KeyZ];
    typed.iter().zip(keys).filter_map(|(typed, key)| latin_letter(typed, key, with(CTRL))).collect()
}

#[test]
fn a_russian_letter_is_its_keys_letter() {
    assert_eq!(on_cvxaz(["с", "м", "ч", "ф", "я"]), "cvxaz");
}

#[test]
fn a_greek_letter_is_its_keys_letter() {
    assert_eq!(on_cvxaz(["ψ", "ω", "χ", "α", "ζ"]), "cvxaz");
}

#[test]
fn a_hebrew_letter_is_its_keys_letter() {
    assert_eq!(on_cvxaz(["ב", "ה", "ס", "ש", "ז"]), "cvxaz");
}

#[test]
fn an_arabic_letter_is_its_keys_letter() {
    assert_eq!(on_cvxaz(["ؤ", "ر", "ء", "ش", "ئ"]), "cvxaz");
    assert_eq!(latin_letter("لا", KeyCode::KeyB, with(CTRL)), Some('b'));
}

/// QWERTZ has "z" on the Y key, AZERTY "a" on the Q key: the typed letter holds.
#[test]
fn a_latin_letter_stays_on_whatever_key_it_is() {
    for (typed, key) in [("z", KeyCode::KeyY), ("y", KeyCode::KeyZ), ("a", KeyCode::KeyQ), ("q", KeyCode::KeyA), ("w", KeyCode::KeyZ)] {
        assert_eq!(latin_letter(typed, key, with(CTRL)), None, "{typed}");
    }
}

#[test]
fn a_latin_letter_outside_ascii_stays() {
    for (typed, key) in [("ğ", KeyCode::KeyC), ("ı", KeyCode::KeyA), ("ł", KeyCode::KeyV), ("č", KeyCode::KeyX), ("ǆ", KeyCode::KeyZ), ("ạ", KeyCode::KeyA)] {
        assert_eq!(latin_letter(typed, key, with(CTRL)), None, "{typed}");
    }
}

/// Russian "б" is on the comma's key; Greek and Hebrew type punctuation on the Q key.
#[test]
fn a_key_or_a_character_that_is_no_letter_stays() {
    for (typed, key) in [("б", KeyCode::Comma), (";", KeyCode::KeyQ), ("/", KeyCode::KeyQ), ("1", KeyCode::Digit1), ("", KeyCode::KeyV)] {
        assert_eq!(latin_letter(typed, key, with(CTRL)), None, "{typed}");
    }
}

#[test]
fn the_modifiers_that_make_a_shortcut() {
    let given = |held| latin_letter("я", KeyCode::KeyZ, held);
    assert_eq!(given(with(CTRL)), Some('z'));
    assert_eq!(latin_letter("Я", KeyCode::KeyZ, with(CTRL | ModifiersState::SHIFT)), Some('z'));
    assert_eq!(given(with(ModifiersState::empty())), None);
    assert_eq!(given(with(ModifiersState::SHIFT)), None);
    assert_eq!(given(with(CTRL | ModifiersState::ALT)), None);
    assert_eq!(given(with(CTRL | ModifiersState::SUPER)), None);
    assert_eq!(given(HeldModifiers { state: CTRL, alt_graph: true }), None);
}

slint::slint! {
    #[edition = "1.19"]
    export component Field inherits Window {
        in-out property <string> text <=> input.text;
        out property <string> released;
        forward-focus: input;
        input := TextInput {
            key-released(event) => { root.released += event.text; reject }
        }
    }
}

/// A window with a text field, and the keyboard of a person before it.
struct Typist {
    field: Field,
    letters: ShortcutLetters,
}

impl Typist {
    fn new(text: &str) -> Self {
        i_slint_backend_testing::init_no_event_loop();
        let field = Field::new().unwrap();
        field.show().unwrap();
        field.window().dispatch_event(SlintEvent::WindowActiveChanged(true));
        field.set_text(text.into());
        Self { field, letters: ShortcutLetters::default() }
    }

    fn ctrl(&mut self, down: bool) {
        self.letters.held.state.set(CTRL, down);
        let text = SlintKey::Control.into();
        self.dispatch(if down { SlintEvent::KeyPressed { text } } else { SlintEvent::KeyReleased { text } });
    }

    /// The key's event, which Slint gets as it came unless it is held back.
    fn key(&mut self, typed: &str, key: KeyCode, stroke: Stroke) {
        if self.letters.letter(self.field.window(), typed, key, stroke) == EventResult::Propagate {
            let text = typed.into();
            self.dispatch(match stroke {
                Stroke::Press => SlintEvent::KeyPressed { text },
                Stroke::Repeat => SlintEvent::KeyPressRepeated { text },
                Stroke::Release => SlintEvent::KeyReleased { text },
            });
        }
    }

    fn strike(&mut self, typed: &str, key: KeyCode) {
        self.key(typed, key, Stroke::Press);
        self.key(typed, key, Stroke::Release);
    }

    fn dispatch(&self, event: SlintEvent) {
        self.field.window().dispatch_event(event);
    }

    fn text(&self) -> String {
        self.field.get_text().into()
    }
}

#[test]
fn russian_letters_select_copy_cut_paste_and_undo_in_a_field() {
    let mut typist = Typist::new("one");
    typist.ctrl(true);
    typist.strike("ф", KeyCode::KeyA);
    typist.strike("с", KeyCode::KeyC);
    assert_eq!(typist.text(), "one");
    typist.strike("ч", KeyCode::KeyX);
    assert_eq!(typist.text(), "");
    typist.strike("м", KeyCode::KeyV);
    typist.strike("м", KeyCode::KeyV);
    assert_eq!(typist.text(), "oneone");
    // Slint undoes what was put in side by side as one.
    typist.strike("я", KeyCode::KeyZ);
    assert_eq!(typist.text(), "");
}

#[test]
fn a_held_key_pastes_again_only_while_the_modifiers_make_a_shortcut() {
    let mut typist = Typist::new("ab");
    typist.ctrl(true);
    typist.strike("ф", KeyCode::KeyA);
    typist.strike("ч", KeyCode::KeyX);
    typist.key("м", KeyCode::KeyV, Stroke::Press);
    typist.key("м", KeyCode::KeyV, Stroke::Repeat);
    for held in [with(CTRL | ModifiersState::ALT), with(CTRL | ModifiersState::SUPER), HeldModifiers { state: CTRL, alt_graph: true }] {
        typist.letters.held = held;
        typist.key("м", KeyCode::KeyV, Stroke::Repeat);
    }
    assert_eq!(typist.text(), "abab");
    typist.letters.held = with(CTRL);
    typist.ctrl(false);
    typist.key("м", KeyCode::KeyV, Stroke::Repeat);
    typist.key("м", KeyCode::KeyV, Stroke::Release);
    assert_eq!(typist.text(), "abab");
    let ctrl: String = slint::SharedString::from(SlintKey::Control).into();
    assert_eq!(typist.field.get_released(), format!("ax{ctrl}v").as_str(), "each letter pressed is released");
    // The next press is judged anew.
    typist.strike("м", KeyCode::KeyV);
    assert_eq!(typist.text(), "ababм");
}

/// "м" went down as typed: with Ctrl pressed later it stays "м" until it is up.
#[test]
fn a_letter_pressed_before_ctrl_is_released_as_typed() {
    let mut typist = Typist::new("");
    typist.key("м", KeyCode::KeyV, Stroke::Press);
    typist.ctrl(true);
    typist.key("м", KeyCode::KeyV, Stroke::Repeat);
    typist.key("м", KeyCode::KeyV, Stroke::Release);
    assert_eq!(typist.text(), "м");
    assert_eq!(typist.field.get_released(), "м");
}
