//! Input only delays background rendering. Each application owns its state.
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, HtmlInputElement};

pub(crate) fn document() -> web_sys::Document {
    web_sys::window().unwrap().document().unwrap()
}

pub(crate) fn element(id: &str) -> Element {
    document().get_element_by_id(id).unwrap()
}

pub(crate) fn input(id: &str) -> HtmlInputElement {
    element(id).dyn_into().unwrap()
}

pub(crate) fn editing_control() -> bool {
    let selector = "textarea,select,input:not([type=checkbox]):not([type=radio]):not([type=button]):not([type=submit]),[contenteditable=true]";
    document()
        .active_element()
        .is_some_and(|e| e.matches(selector).unwrap_or(true))
}

#[derive(Default)]
pub(crate) struct Interaction {
    revision: Cell<u64>,
    pointer: Cell<bool>,
    key: Cell<bool>,
}

impl Interaction {
    pub(crate) fn get(&self) -> u64 {
        self.revision.get()
    }
    pub(crate) fn held(&self) -> bool {
        self.pointer.get() || self.key.get()
    }

    fn record(&self, event: &str) {
        self.revision.set(self.get().wrapping_add(1));
        match event {
            "pointerdown" => self.pointer.set(true),
            "pointerup" | "pointercancel" => self.pointer.set(false),
            "keydown" => self.key.set(true),
            "keyup" => self.key.set(false),
            "visibilitychange" | "blur" => {
                self.pointer.set(false);
                self.key.set(false);
            }
            _ => {}
        }
    }

    pub(crate) fn install(self: &Rc<Self>) -> Result<(), JsValue> {
        let window = web_sys::window().unwrap();
        let doc = window.document().unwrap();
        for name in [
            "pointerdown",
            "pointermove",
            "pointerup",
            "pointercancel",
            "keyup",
            "visibilitychange",
            "wheel",
            "scroll",
            "keydown",
            "focusin",
            "input",
            "change",
            "selectionchange",
            "blur",
        ] {
            let state = self.clone();
            let callback = Closure::<dyn FnMut()>::new(move || state.record(name));
            let listener = callback.as_ref().unchecked_ref();
            if name == "blur" {
                window.add_event_listener_with_callback(name, listener)?;
            } else {
                doc.add_event_listener_with_callback_and_bool(name, listener, true)?;
            }
            callback.forget();
        }
        Ok(())
    }
}

/// For a single element whose handler lives for the whole application.
pub(crate) fn listen<T: 'static>(
    state: &Rc<T>,
    element: Element,
    event: &str,
    mut handle: impl FnMut(&Rc<T>, web_sys::Event) + 'static,
) -> Result<(), JsValue> {
    let state = state.clone();
    let callback = Closure::<dyn FnMut(web_sys::Event)>::new(move |e| handle(&state, e));
    element.add_event_listener_with_callback(event, callback.as_ref().unchecked_ref())?;
    callback.forget();
    Ok(())
}
