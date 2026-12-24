//! Draws the tail in Emacs's own window, right after Emacs has drawn itself there. GTK tells
//! us when the screen wants the next picture; nothing runs while nothing moves.
//!
//! GTK's functions are already in Emacs, so nothing is linked here. In an Emacs without them,
//! loading fails, and says which one is missing.

use crate::message::Move;
use crate::motion::{Cursor, Point, Rect};
use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void, CStr};
use std::ptr::{null, null_mut};

type Widget = *mut c_void;

/// GtkAllocation.
#[repr(C)]
#[derive(Default)]
struct Area {
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
}

#[repr(C)]
struct List {
    data: *mut c_void,
    next: *mut List,
}

type Tick = unsafe extern "C" fn(Widget, *mut c_void, *mut c_void) -> c_int;

extern "C" {
    fn gtk_window_list_toplevels() -> *mut List;
    fn gtk_window_is_active(window: Widget) -> c_int;
    fn gtk_container_forall(container: Widget, f: unsafe extern "C" fn(Widget, *mut c_void), data: *mut c_void);
    fn gtk_container_get_type() -> usize;
    fn gtk_widget_get_allocation(widget: Widget, area: *mut Area);
    fn gtk_widget_queue_draw_area(widget: Widget, x: c_int, y: c_int, w: c_int, h: c_int);
    fn gtk_widget_add_tick_callback(widget: Widget, f: Tick, data: *mut c_void, destroy: *const c_void) -> c_uint;
    fn gdk_frame_clock_get_frame_time(clock: *mut c_void) -> i64;
    fn g_list_free(list: *mut List);
    fn g_type_check_instance_is_a(instance: *mut c_void, kind: usize) -> c_int;
    fn g_type_name_from_instance(instance: *mut c_void) -> *const c_char;
    #[rustfmt::skip]
    fn g_signal_connect_data(instance: Widget, signal: *const c_char, f: *const c_void,
        data: *mut c_void, destroy: *const c_void, flags: c_int) -> c_ulong;
    fn cairo_save(cr: *mut c_void);
    fn cairo_restore(cr: *mut c_void);
    fn cairo_new_path(cr: *mut c_void);
    fn cairo_rectangle(cr: *mut c_void, x: f64, y: f64, w: f64, h: f64);
    fn cairo_set_fill_rule(cr: *mut c_void, rule: c_int);
    fn cairo_clip(cr: *mut c_void);
    fn cairo_move_to(cr: *mut c_void, x: f64, y: f64);
    fn cairo_line_to(cr: *mut c_void, x: f64, y: f64);
    fn cairo_close_path(cr: *mut c_void);
    fn cairo_set_source_rgb(cr: *mut c_void, r: f64, g: f64, b: f64);
    fn cairo_fill(cr: *mut c_void);
}

struct State {
    /// The Emacs text area the cursor was last in, and all that we already listen to.
    widget: Widget,
    known: Vec<Widget>,
    cursor: Cursor,
    rgb: u32,
    moving: bool,
    /// When it last moved, in GTK's microseconds. 0: it hasn't yet.
    last: i64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        widget: null_mut(), known: Vec::new(), cursor: Cursor::default(), rgb: 0, moving: false, last: 0,
    });
}

/// Look for Emacs's text area in `widget`, and put it in `found`, a `Widget`.
unsafe extern "C" fn look(widget: Widget, found: *mut c_void) {
    let found = found.cast::<Widget>();
    if !(*found).is_null() {
        return;
    }
    let name = g_type_name_from_instance(widget);
    if !name.is_null() && CStr::from_ptr(name) == c"EmacsFixed" {
        *found = widget;
    } else if g_type_check_instance_is_a(widget, gtk_container_get_type()) != 0 {
        gtk_container_forall(widget, look, found.cast());
    }
}

/// The text area of the Emacs window you type in.
fn active() -> Widget {
    let mut found: Widget = null_mut();
    unsafe {
        let all = gtk_window_list_toplevels();
        let mut item = all;
        while !item.is_null() {
            if gtk_window_is_active((*item).data) != 0 {
                look((*item).data, (&raw mut found).cast());
            }
            item = (*item).next;
        }
        g_list_free(all);
    }
    found
}

/// Ask GTK to draw this part again. A little more, for the soft edges.
unsafe fn redraw(widget: Widget, shape: &[Point; 4], rect: Rect) {
    let (mut l, mut t, mut r, mut b) = (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h);
    for p in shape {
        (l, t, r, b) = (l.min(p.0), t.min(p.1), r.max(p.0), b.max(p.1));
    }
    let (l, t) = (l.floor() as c_int - 1, t.floor() as c_int - 1);
    let (r, b) = (r.ceil() as c_int + 1, b.ceil() as c_int + 1);
    gtk_widget_queue_draw_area(widget, l, t, r - l, b - t);
}

/// The cursor is somewhere else now. False if Emacs isn't the window you type in.
pub fn go(m: Move) -> bool {
    let widget = active();
    if widget.is_null() {
        return false;
    }
    STATE.with_borrow_mut(|s| unsafe {
        if !s.known.contains(&widget) {
            s.known.push(widget);
            let nothing = null_mut();
            // 1: after Emacs's own drawing.
            g_signal_connect_data(widget, c"draw".as_ptr(), draw as *const c_void, nothing, null(), 1);
            g_signal_connect_data(widget, c"destroy".as_ptr(), gone as *const c_void, nothing, null(), 0);
        }
        if s.widget == widget {
            s.cursor.go(m.rect, &m.settings);
        } else {
            // Another frame, or the first time: nowhere to come from.
            s.widget = widget;
            s.cursor.place(m.rect);
        }
        s.rgb = m.rgb;
        if !s.moving {
            s.moving = true;
            s.last = 0;
            gtk_widget_add_tick_callback(widget, tick, null_mut(), null());
        }
    });
    true
}

/// The screen wants a new picture. Returns whether to call us again for the next one.
unsafe extern "C" fn tick(widget: Widget, clock: *mut c_void, _: *mut c_void) -> c_int {
    STATE.with_borrow_mut(|s| {
        if s.widget != widget {
            s.moving = false;
            return 0;
        }
        let now = gdk_frame_clock_get_frame_time(clock);
        let dt = if s.last == 0 { 1.0 / 120.0 } else { (now - s.last) as f32 / 1e6 };
        s.last = now;
        redraw(widget, &s.cursor.shape(), s.cursor.rect); // where it was
        s.moving = s.cursor.update(dt.clamp(0.0, 0.1));
        redraw(widget, &s.cursor.shape(), s.cursor.rect); // where it is
        s.moving as c_int
    })
}

unsafe extern "C" fn draw(widget: Widget, cr: *mut c_void, _: *mut c_void) -> c_int {
    STATE.with_borrow(|s| {
        if !s.moving || s.widget != widget {
            return;
        }
        let mut all = Area::default();
        gtk_widget_get_allocation(widget, &mut all);
        cairo_save(cr);
        cairo_new_path(cr);
        // Everywhere but at the cursor itself: Emacs draws that one, with the letter in it.
        let r = s.cursor.rect;
        cairo_rectangle(cr, 0.0, 0.0, all.width as f64, all.height as f64);
        cairo_rectangle(cr, r.x as f64, r.y as f64, r.w as f64, r.h as f64);
        cairo_set_fill_rule(cr, 1); // what's in both is left out
        cairo_clip(cr);
        let shape = s.cursor.shape();
        cairo_move_to(cr, shape[0].0 as f64, shape[0].1 as f64);
        for p in &shape[1..] {
            cairo_line_to(cr, p.0 as f64, p.1 as f64);
        }
        cairo_close_path(cr);
        cairo_set_fill_rule(cr, 0); // the shape can cross itself: fill all of it
        let part = |shift: u32| (s.rgb >> shift & 0xff) as f64 / 255.0;
        cairo_set_source_rgb(cr, part(16), part(8), part(0));
        cairo_fill(cr);
        cairo_restore(cr);
    });
    0
}

/// This Emacs frame was closed.
unsafe extern "C" fn gone(widget: Widget, _: *mut c_void) {
    STATE.with_borrow_mut(|s| {
        s.known.retain(|w| *w != widget);
        if s.widget == widget {
            s.widget = null_mut();
            s.moving = false;
        }
    });
}
