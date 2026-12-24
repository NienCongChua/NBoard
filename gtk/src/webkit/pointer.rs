//! A WebKit click reaches the web process asynchronously. A key arriving in
//! the same frame can otherwise modify the old caret or even the old field.
//! Observe only this GTK 4 view. Never post events to the display queue.
use super::*;
use std::rc::Rc;

const SETTLE: Duration = Duration::from_millis(40);
const EXPIRE: Duration = Duration::from_millis(400);
const MAX_EVENTS: usize = 256;

extern "C" {
    fn g_signal_connect_object(obj: Ptr, name: Str, callback: Ptr, data: Ptr, flags: u32) -> usize;
}

pub(super) struct Pointer {
    controller: Cell<Ptr>,
    click: Cell<Option<Box<Click>>>,
}

impl Default for Pointer {
    fn default() -> Self {
        Self {
            controller: Cell::new(nil()),
            click: Cell::new(None),
        }
    }
}

struct Click {
    start: Instant,
    previous: Option<usize>,
    events: Vec<Saved>,
    reply: Option<Rc<Cell<Option<Instant>>>>,
}

impl Click {
    // The renderer may acknowledge the text before it reports the click.
    // Ignore a partial prefix and the old end position. A click can also
    // legitimately keep the caret in place or enter a shorter field.
    fn moved(&self, left: usize, right: usize, selected: bool) -> bool {
        selected
            || self
                .previous
                .is_some_and(|pos| left != pos && left + right >= pos)
    }

    unsafe fn ready(&self, ctx: Ptr, s: &State) -> bool {
        let Some(reply) = &self.reply else {
            return true;
        };
        let Some(at) = reply.get() else { return false };
        let age = at.elapsed();
        if age >= Duration::from_millis(200) {
            return true;
        }
        if age < Duration::from_millis(16) {
            return false;
        }
        if self.previous.is_none() || !ENABLED.load(Relaxed) || sensitive(ctx, s.widget.get()) {
            return age >= SETTLE;
        }
        let mut moved = false;
        surrounding(ctx, |left, right, selected| {
            moved = self.moved(left.len(), right.len(), selected);
        });
        moved
    }
}

// A busy web process may still be applying edits from *before* the click.
// Ask a read-only question on the same command channel. The answer doesn't
// matter, only that the process got this far. No document data is requested.
unsafe fn probe(view: Ptr) -> Option<Rc<Cell<Option<Instant>>>> {
    type Ready = unsafe extern "C" fn(Ptr, Ptr, Ptr);
    let query = symbol!(
        "webkit_web_view_can_execute_editing_command",
        unsafe extern "C" fn(Ptr, Str, Ptr, Ready, Ptr)
    )?;
    let reply = Rc::new(Cell::new(None));
    query(
        view,
        cstr!("SelectAll"),
        nil(),
        answered,
        Rc::into_raw(reply.clone()) as Ptr,
    );
    Some(reply)
}

unsafe extern "C" fn answered(view: Ptr, result: Ptr, data: Ptr) {
    // This callback owns only a timestamp. A late reply cannot access a
    // destroyed context or unblock a different click.
    let reply = Rc::from_raw(data.cast::<Cell<Option<Instant>>>());
    if let Some(finish) = symbol!(
        "webkit_web_view_can_execute_editing_command_finish",
        unsafe extern "C" fn(Ptr, Ptr, *mut Ptr) -> i32
    ) {
        finish(view, result, nil());
    }
    reply.set(Some(Instant::now()));
}

// GDK owns the original immutable key events, including modifiers and key
// releases. Hold a reference only until this click is resolved or cancelled.
struct Saved(Ptr, unsafe extern "C" fn(Ptr));

impl Drop for Saved {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}

impl Pointer {
    pub(super) fn cancel(&self) {
        self.click.set(None);
    }

    pub(super) unsafe fn attach(&self, ctx: Ptr, widget: Ptr) {
        let (Some(create), Some(phase), Some(add)) = (
            symbol!(
                "gtk_event_controller_legacy_new",
                unsafe extern "C" fn() -> Ptr
            ),
            symbol!(
                "gtk_event_controller_set_propagation_phase",
                unsafe extern "C" fn(Ptr, i32)
            ),
            symbol!("gtk_widget_add_controller", unsafe extern "C" fn(Ptr, Ptr)),
        ) else {
            return;
        };
        let controller = create();
        phase(controller, 1); // GTK_PHASE_CAPTURE, before WebKit consumes the click.
        g_signal_connect_object(controller, cstr!("event"), capture as Ptr, ctx, 0);
        State::track(&self.controller, controller);
        add(widget, controller);
    }

    pub(super) unsafe fn detach(&self, widget: Ptr) {
        let controller = self.controller.get();
        if controller.is_null() {
            return;
        }
        State::track(&self.controller, nil());
        if !widget.is_null() {
            if let Some(remove) = symbol!(
                "gtk_widget_remove_controller",
                unsafe extern "C" fn(Ptr, Ptr)
            ) {
                remove(widget, controller);
            }
        }
    }
}

impl Drop for Pointer {
    fn drop(&mut self) {
        // The view owns the controller. Its signal connection uses a weak
        // context reference, so a dying context has no callback to disconnect.
        unsafe { State::track(&self.controller, nil()) }
    }
}

unsafe fn focused(widget: Ptr) -> bool {
    !widget.is_null()
        && symbol!("gtk_widget_has_focus", unsafe extern "C" fn(Ptr) -> i32)
            .is_some_and(|f| f(widget) != 0)
}

unsafe extern "C" fn capture(controller: Ptr, event: Ptr, ctx: Ptr) -> i32 {
    let s = state(ctx);
    let pointer = &s.webkit.pointer;
    if controller != pointer.controller.get() {
        return 0;
    }
    let Some(kind) = symbol!("gdk_event_get_event_type", unsafe extern "C" fn(Ptr) -> i32) else {
        return 0;
    };
    match kind(event) {
        action @ (2 | 3) => {
            // GDK_BUTTON_PRESS / RELEASE
            let mut previous = s
                .web_edit
                .get()
                .filter(|t| t.elapsed() < BURST)
                .map(|_| s.input.borrow().prefix().len())
                .filter(|len| *len > 0);
            if action == 3 {
                if let Some(click) = pointer.click.take() {
                    if !click.events.is_empty() {
                        // A key pressed with the button still down belongs
                        // to this click. Its timer is already running.
                        pointer.click.set(Some(click));
                        return 0;
                    }
                    previous = click.previous;
                }
            }
            s.web_edit.set(None);
            s.webkit.clear();
            s.input.borrow_mut().clear();
            let Some(button) = symbol!(
                "gdk_button_event_get_button",
                unsafe extern "C" fn(Ptr) -> u32
            ) else {
                return 0;
            };
            if button(event) == 1 {
                pointer.click.set(Some(Box::new(Click {
                    start: Instant::now(),
                    previous,
                    events: Vec::new(),
                    reply: None,
                })));
            }
            0
        }
        4 | 5 => {
            // GDK_KEY_PRESS / RELEASE
            let Some(mut click) = pointer.click.take() else {
                return 0;
            };
            if !focused(s.widget.get()) {
                return 0;
            }
            let (Some(keep), Some(release)) = (
                symbol!("gdk_event_ref", unsafe extern "C" fn(Ptr) -> Ptr),
                symbol!("gdk_event_unref", unsafe extern "C" fn(Ptr)),
            ) else {
                return 0;
            };
            if click.events.is_empty() {
                if click.start.elapsed() >= SETTLE {
                    return 0;
                }

                g_timeout_add_full(0, 8, settled, g_object_ref(ctx), g_object_unref);
            }
            if click.events.len() == MAX_EVENTS {
                dispatch(s, &click.events);
                return 0;
            }
            click.events.push(Saved(keep(event), release));
            pointer.click.set(Some(click));
            1
        }
        _ => 0,
    }
}

unsafe extern "C" fn settled(ctx: Ptr) -> i32 {
    let s = state(ctx);
    let pointer = &s.webkit.pointer;
    let Some(mut click) = pointer.click.take() else {
        return 0;
    };
    let elapsed = click.start.elapsed();
    if click.events.is_empty() {
        pointer.click.set(Some(click));
    } else if elapsed < EXPIRE && focused(s.widget.get()) {
        // Wait for WebKit to send any coalesced mouse events before
        // asking the web process to confirm it has caught up.
        if elapsed >= SETTLE && click.reply.is_none() {
            click.reply = probe(s.widget.get());
        }
        if elapsed < SETTLE || s.busy.get() || !click.ready(ctx, s) {
            pointer.click.set(Some(click));
            return 1;
        }
        dispatch(s, &click.events);
    }
    0
}

unsafe fn dispatch(s: &State, events: &[Saved]) {
    let widget = s.widget.get();
    let (Some(surface), Some(native), Some(of_widget)) = (
        symbol!("gdk_event_get_surface", unsafe extern "C" fn(Ptr) -> Ptr),
        symbol!("gtk_widget_get_native", unsafe extern "C" fn(Ptr) -> Ptr),
        symbol!("gtk_native_get_surface", unsafe extern "C" fn(Ptr) -> Ptr),
    ) else {
        return;
    };
    for event in events {
        // Dispatch synchronously on the original surface. Each callback
        // can move focus, close the view or detach the input context.
        if widget != s.widget.get() || !focused(widget) {
            break;
        }
        let target = surface(event.0);
        let root = native(widget);
        if target.is_null() || root.is_null() || target != of_widget(root) {
            break;
        }
        let mut handled = 0i32;
        g_signal_emit_by_name(target, cstr!("event"), event.0, &mut handled);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_for_both_sides_of_the_click_after_a_burst() {
        let click = Click {
            start: Instant::now(),
            previous: Some("mua dầu an".len()),
            events: Vec::new(),
            reply: None,
        };
        assert!(!click.moved("mua dầu".len(), 0, false));
        assert!(!click.moved("mua dầu an".len(), 0, false));
        assert!(click.moved("mua dầu".len(), " an".len(), false));
        assert!(click.moved("mua dầu an".len(), 0, true));
    }
}
