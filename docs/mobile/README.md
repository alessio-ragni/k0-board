# k0 on a phone, a tablet and in a car

k0 Mobile (iPhone, Android phone and tablet) and k0 Car (CarPlay) are for unblocking the sessions
running on the Mac while away from it. They run no Claude of their own: they connect to k0, as any
other app does (`docs/contract.md` §4.6). Nothing of the two apps is written yet. The names are
provisional.

- [`mockup.html`](mockup.html): how they look and behave. Open it with a double click: it needs no
  network and no build. The phone, the tablet, the car and the Mac on that page share the same
  sample sessions, so an answer given on one shows on the others. `#tablet`, `#car` and `#all` open
  it on that view.
- [`carplay-request.md`](carplay-request.md): the text for asking Apple for the CarPlay
  entitlement, and where each of Apple's rules is met.

The mockup comes first: no line of the apps is written until it is approved.
