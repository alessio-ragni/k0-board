//! The zoom. The web board scales one element with a CSS transform; GPUI has no such thing, so
//! the board is written in rems and this element lays it out, and paints it, under a rem of its
//! own: 17px at 100%, 5.1px at 30%. Text, gaps and notes all scale together, and what is under
//! the pointer is what is drawn there.

use gpui_kit::*;

pub struct Scaled {
    rem: Pixels,
    child: AnyElement,
}

pub fn scaled(rem: Pixels, child: impl IntoElement) -> Scaled {
    Scaled { rem, child: child.into_any_element() }
}

impl Element for Scaled {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = &mut self.child;
        (window.with_rem_size(Some(self.rem), |w| child.request_layout(w, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        window.with_rem_size(Some(self.rem), |w| {
            child.prepaint(w, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        window.with_rem_size(Some(self.rem), |w| child.paint(w, cx));
    }
}
