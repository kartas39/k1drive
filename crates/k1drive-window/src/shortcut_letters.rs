//! The window's shortcuts on a layout without Latin letters (#501). Slint compares the typed
//! letter with "c", "v", "x", "a", "z", so the V key of a Russian layout, "м", never pastes. With
//! Ctrl held, a letter outside the Latin script goes to Slint as the letter its key has on a US
//! keyboard. A Latin letter stays as typed, on whatever key it is: on QWERTZ and AZERTY the
//! shortcut follows the letter printed on the key.
//!
//! A way round slint-ui/slint#4498. This module goes once Slint does it itself.

use slint::platform::WindowEvent as SlintEvent;
use slint::winit_030::winit::event::{ElementState, KeyEvent, WindowEvent};
use slint::winit_030::winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use slint::winit_030::EventResult;
use unicode_script::{Script, UnicodeScript};

/// The modifiers held down. winit's own state does not tell AltGr.
#[derive(Clone, Copy, Default)]
struct HeldModifiers {
    state: ModifiersState,
    alt_graph: bool,
}

impl HeldModifiers {
    /// Whether they make a shortcut of a letter: Ctrl alone or with Shift. With Alt or AltGr the
    /// key may type a character of its own.
    fn make_shortcut(self) -> bool {
        self.state.difference(ModifiersState::SHIFT) == ModifiersState::CONTROL && !self.alt_graph
    }
}

/// The letter to give Slint in place of `typed`, or none when `typed` stays.
fn latin_letter(typed: &str, key: KeyCode, held: HeldModifiers) -> Option<char> {
    // One key can type two letters: Arabic's B key types "لا".
    let foreign = !typed.is_empty() && typed.chars().all(|c| c.is_alphabetic() && c.script() != Script::Latin);
    if held.make_shortcut() && foreign {
        us_letter(key)
    } else {
        None
    }
}

/// The letters' keys of a US keyboard, from A to Z.
const US_LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA, KeyCode::KeyB, KeyCode::KeyC, KeyCode::KeyD, KeyCode::KeyE, KeyCode::KeyF, KeyCode::KeyG,
    KeyCode::KeyH, KeyCode::KeyI, KeyCode::KeyJ, KeyCode::KeyK, KeyCode::KeyL, KeyCode::KeyM, KeyCode::KeyN,
    KeyCode::KeyO, KeyCode::KeyP, KeyCode::KeyQ, KeyCode::KeyR, KeyCode::KeyS, KeyCode::KeyT, KeyCode::KeyU,
    KeyCode::KeyV, KeyCode::KeyW, KeyCode::KeyX, KeyCode::KeyY, KeyCode::KeyZ,
];

/// The letter `key` has on a US keyboard, if it is a letter's key.
fn us_letter(key: KeyCode) -> Option<char> {
    ('a'..='z').zip(US_LETTERS).find_map(|(letter, on)| (on == key).then_some(letter))
}

/// What a key's event is.
#[derive(Clone, Copy)]
enum Stroke {
    Press,
    Repeat,
    Release,
}

/// The keys given to Slint as a Latin letter. A press decides for its key until the release: Ctrl
/// often goes up before the letter, and Slint must see the same letter released.
#[derive(Default)]
pub struct ShortcutLetters {
    held: HeldModifiers,
    given: Vec<(KeyCode, char)>,
}

impl ShortcutLetters {
    /// Takes an event of `window` before Slint does: whether Slint gets it as it came.
    pub fn window_event(&mut self, window: &slint::Window, event: &WindowEvent) -> EventResult {
        match event {
            WindowEvent::ModifiersChanged(modifiers) => self.held.state = modifiers.state(),
            // The releases that follow go to another window.
            WindowEvent::Focused(false) => *self = Self::default(),
            // Slint drops the synthetic ones itself.
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => return self.key_event(window, event),
            _ => {}
        }
        EventResult::Propagate
    }

    fn key_event(&mut self, window: &slint::Window, event: &KeyEvent) -> EventResult {
        let stroke = match event.state {
            ElementState::Pressed if event.repeat => Stroke::Repeat,
            ElementState::Pressed => Stroke::Press,
            ElementState::Released => Stroke::Release,
        };
        match (&event.logical_key, event.physical_key) {
            (Key::Named(NamedKey::AltGraph), _) => self.held.alt_graph = event.state.is_pressed(),
            (Key::Character(typed), PhysicalKey::Code(key)) => return self.letter(window, typed, key, stroke),
            _ => {}
        }
        EventResult::Propagate
    }

    fn letter(&mut self, window: &slint::Window, typed: &str, key: KeyCode, stroke: Stroke) -> EventResult {
        if let Stroke::Press = stroke {
            self.given.retain(|(given, _)| *given != key);
            self.given.extend(latin_letter(typed, key, self.held).map(|letter| (key, letter)));
        }
        let Some(index) = self.given.iter().position(|(given, _)| *given == key) else { return EventResult::Propagate };
        let text = self.given[index].1.into();
        let event = match stroke {
            Stroke::Press => SlintEvent::KeyPressed { text },
            // No shortcut any more: without Ctrl the letter would be typed into the field.
            Stroke::Repeat if !self.held.make_shortcut() => return EventResult::PreventDefault,
            Stroke::Repeat => SlintEvent::KeyPressRepeated { text },
            Stroke::Release => {
                self.given.remove(index);
                SlintEvent::KeyReleased { text }
            }
        };
        window.dispatch_event(event);
        EventResult::PreventDefault
    }
}

#[cfg(test)]
mod tests;
